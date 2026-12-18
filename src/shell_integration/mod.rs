//! Integración con el Shell de Windows: menú contextual "Abrir con Colibri IMG", entrada en
//! "Abrir con" y registro como aplicación para imágenes.
//!
//! Todo se escribe SOLO en `HKCU\Software\...` (sin administrador). La parte de este archivo es
//! pura (genera el *plan* de claves y valores) y se prueba sin tocar el registro; la escritura real
//! vive en [`registry`] y solo se compila en Windows.
//!
//! Windows 10/11 no permite fijar la aplicación predeterminada por registro (la elección del
//! usuario, `UserChoice`, está protegida por un hash). Lo que sí se puede es registrar las
//! *capabilities* de la app y abrir la página de Configuración para que el usuario confirme.

use std::path::Path;
use std::sync::LazyLock;

use thiserror::Error;

#[cfg(windows)]
mod registry;

#[cfg(all(windows, test))]
pub use registry::detect_in;
#[cfg(windows)]
pub use registry::{
    Layout, detect_state, install, install_in, notify_association_change,
    open_default_apps_settings, uninstall, uninstall_in,
};

/// ProgID propio de las imágenes abiertas con Colibri IMG.
pub const PROG_ID: &str = "ColibriIMG.Image";
/// Nombre del ejecutable bajo `Classes\Applications`.
pub const APP_EXE_NAME: &str = "ColibriIMG.exe";
/// Clave de la app bajo `Software`, nombre del verbo del menú y valor en `RegisteredApplications`.
pub const APP_KEY: &str = "ColibriIMG";
/// Texto visible en el menú contextual del Explorador.
pub const MENU_LABEL: &str = "Abrir con Colibri IMG";
const PROG_ID_DESCRIPTION: &str = "Imagen de Colibri IMG";
const APP_DISPLAY_NAME: &str = "Colibri IMG";
const APP_DESCRIPTION: &str = "Visor y editor de imágenes rápido";

/// Extensiones (con punto y en minúsculas) que se asocian a la aplicación, derivadas del catálogo
/// único de [`crate::formats`]. Todas reciben su propia entrada de menú contextual además de la
/// genérica de `SystemFileAssociations\image`.
pub static EXTENSIONS: LazyLock<Vec<String>> = LazyLock::new(|| {
    crate::formats::SUPPORTED_EXTENSIONS
        .iter()
        .map(|extension| format!(".{extension}"))
        .collect()
});

/// Subárbol de HKCU donde va cada entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    /// `HKCU\Software\Classes`.
    Classes,
    /// `HKCU\Software`.
    Software,
}

/// Datos de un valor del registro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegData {
    Str(String),
    /// `REG_NONE` vacío (así se registran los ProgID de `OpenWithProgids`).
    Empty,
}

/// Valor a escribir; `name` vacío es el valor predeterminado de la clave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegEntry {
    pub root: Root,
    pub key: String,
    pub name: String,
    pub data: RegData,
}

impl RegEntry {
    fn text(root: Root, key: impl Into<String>, name: &str, value: impl Into<String>) -> Self {
        Self {
            root,
            key: key.into(),
            name: name.to_owned(),
            data: RegData::Str(value.into()),
        }
    }
}

/// Elemento a borrar al desinstalar: siempre algo creado por esta aplicación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removal {
    /// Una clave con todo su contenido.
    Key { root: Root, key: String },
    /// Un único valor dentro de una clave ajena (nunca se borra la clave).
    Value {
        root: Root,
        key: String,
        name: String,
    },
}

/// Estado de la integración respecto al ejecutable actual.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntegrationState {
    NotInstalled,
    Installed,
    /// Hay entradas, pero apuntan a otro ejecutable (se movió o se actualizó).
    OutdatedPath {
        registered: String,
    },
}

impl IntegrationState {
    pub fn is_present(&self) -> bool {
        !matches!(self, Self::NotInstalled)
    }
}

/// Por qué la ruta actual no es buena para asociar archivos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocationWarning {
    Temporary,
    BuildOutput,
}

impl LocationWarning {
    pub fn message(self) -> &'static str {
        match self {
            Self::Temporary => {
                "Colibri IMG se está ejecutando desde una carpeta temporal. Si la mueves o se limpia, las entradas dejarán de funcionar."
            }
            Self::BuildOutput => {
                "Colibri IMG se está ejecutando desde la carpeta de compilación (target). Si recompilas o la borras, las entradas dejarán de funcionar."
            }
        }
    }
}

#[derive(Debug, Error)]
pub enum ShellError {
    #[error("No se pudo localizar el ejecutable de Colibri IMG: {0}")]
    ExePath(#[source] std::io::Error),
    #[error(
        "La ruta del ejecutable contiene caracteres no válidos y no se puede registrar en Windows."
    )]
    NonUnicodePath,
    #[error("No se pudo {action} «{key}» en el registro de Windows: {source}")]
    Registry {
        action: &'static str,
        key: String,
        #[source]
        source: std::io::Error,
    },
    #[error(
        "No se pudo abrir la Configuración de Windows. Ábrela a mano (Aplicaciones > Aplicaciones predeterminadas) y busca «Colibri IMG»."
    )]
    OpenSettings,
    #[cfg(not(windows))]
    #[error("La integración con Windows solo está disponible en Windows.")]
    Unsupported,
}

/// Orden con la que se abrió Configuración y qué debe decirle la interfaz al usuario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTarget {
    /// Página propia de Colibri IMG.
    ThisApp,
    /// Lista general de aplicaciones predeterminadas (hay que buscar la app por su nombre).
    GeneralList,
}

impl SettingsTarget {
    pub fn instruction(self) -> &'static str {
        match self {
            Self::ThisApp => {
                "Se abrió la Configuración de Windows. Elige Colibri IMG para los tipos de imagen que quieras y confirma."
            }
            Self::GeneralList => {
                "Se abrió la lista de aplicaciones predeterminadas. Busca «Colibri IMG» en la lista y elígela para cada tipo de imagen."
            }
        }
    }
}

/// Quita el prefijo `\\?\` que añade `canonicalize` y que el Shell no siempre entiende.
pub fn display_exe(path: &Path) -> Result<String, ShellError> {
    let text = path.to_str().ok_or(ShellError::NonUnicodePath)?;
    Ok(text.strip_prefix(r"\\?\").unwrap_or(text).to_owned())
}

/// Comando de apertura: `"<exe>" "%1"`.
pub fn open_command(exe: &str) -> String {
    format!("\"{exe}\" \"%1\"")
}

/// Referencia de icono: el primer icono incrustado en el ejecutable.
pub fn icon_ref(exe: &str) -> String {
    format!("{exe},0")
}

fn verb_key(base: &str) -> String {
    format!("{base}\\shell\\{APP_KEY}")
}

/// Clave del verbo del menú contextual para todas las imágenes.
pub fn image_verb_key() -> String {
    verb_key("SystemFileAssociations\\image")
}

fn extension_verb_key(extension: &str) -> String {
    verb_key(&format!("SystemFileAssociations\\{extension}"))
}

fn app_key() -> String {
    format!("Applications\\{APP_EXE_NAME}")
}

fn capabilities_key() -> String {
    format!("{APP_KEY}\\Capabilities")
}

/// Ruta (bajo HKCU) que se anota en `RegisteredApplications`.
pub const CAPABILITIES_PATH: &str = "Software\\ColibriIMG\\Capabilities";

/// Todos los valores que forman la integración para el ejecutable `exe`.
pub fn install_plan(exe: &str) -> Vec<RegEntry> {
    use Root::{Classes, Software};
    let command = open_command(exe);
    let icon = icon_ref(exe);
    let mut plan = vec![
        // ProgID propio.
        RegEntry::text(Classes, PROG_ID, "", PROG_ID_DESCRIPTION),
        RegEntry::text(Classes, format!("{PROG_ID}\\DefaultIcon"), "", &icon),
        RegEntry::text(
            Classes,
            format!("{PROG_ID}\\shell\\open\\command"),
            "",
            &command,
        ),
        // Menú contextual para todas las imágenes.
        RegEntry::text(Classes, image_verb_key(), "", MENU_LABEL),
        RegEntry::text(Classes, image_verb_key(), "Icon", &icon),
        RegEntry::text(
            Classes,
            format!("{}\\command", image_verb_key()),
            "",
            &command,
        ),
        // "Abrir con" y Aplicaciones predeterminadas (clave Applications).
        RegEntry::text(Classes, app_key(), "FriendlyAppName", APP_DISPLAY_NAME),
        RegEntry::text(Classes, format!("{}\\DefaultIcon", app_key()), "", &icon),
        RegEntry::text(
            Classes,
            format!("{}\\shell\\open\\command", app_key()),
            "",
            &command,
        ),
        // Capabilities y registro de la aplicación.
        RegEntry::text(
            Software,
            capabilities_key(),
            "ApplicationName",
            APP_DISPLAY_NAME,
        ),
        RegEntry::text(
            Software,
            capabilities_key(),
            "ApplicationDescription",
            APP_DESCRIPTION,
        ),
        RegEntry::text(Software, capabilities_key(), "ApplicationIcon", &icon),
        RegEntry::text(
            Software,
            "RegisteredApplications",
            APP_KEY,
            CAPABILITIES_PATH,
        ),
    ];
    for extension in EXTENSIONS.iter() {
        plan.push(RegEntry {
            root: Classes,
            key: format!("{extension}\\OpenWithProgids"),
            name: PROG_ID.to_owned(),
            data: RegData::Empty,
        });
        plan.push(RegEntry::text(
            Classes,
            format!("{}\\SupportedTypes", app_key()),
            extension.as_str(),
            "",
        ));
        plan.push(RegEntry::text(
            Software,
            format!("{}\\FileAssociations", capabilities_key()),
            extension.as_str(),
            PROG_ID,
        ));
        // Menú contextual propio de la extensión (Windows no siempre la clasifica como `image`).
        let key = extension_verb_key(extension);
        plan.push(RegEntry::text(Classes, &key, "", MENU_LABEL));
        plan.push(RegEntry::text(Classes, &key, "Icon", &icon));
        plan.push(RegEntry::text(
            Classes,
            format!("{key}\\command"),
            "",
            &command,
        ));
    }
    plan
}

/// Todo lo que se borra al desinstalar. Nunca incluye claves ajenas ni `UserChoice`.
pub fn uninstall_plan() -> Vec<Removal> {
    use Root::{Classes, Software};
    let mut plan = vec![
        Removal::Key {
            root: Classes,
            key: PROG_ID.to_owned(),
        },
        Removal::Key {
            root: Classes,
            key: app_key(),
        },
        Removal::Key {
            root: Classes,
            key: image_verb_key(),
        },
        Removal::Key {
            root: Software,
            key: APP_KEY.to_owned(),
        },
        Removal::Value {
            root: Software,
            key: "RegisteredApplications".to_owned(),
            name: APP_KEY.to_owned(),
        },
    ];
    for extension in EXTENSIONS.iter() {
        plan.push(Removal::Key {
            root: Classes,
            key: extension_verb_key(extension),
        });
        plan.push(Removal::Value {
            root: Classes,
            key: format!("{extension}\\OpenWithProgids"),
            name: PROG_ID.to_owned(),
        });
    }
    plan
}

/// Compara el comando registrado con el esperado (las rutas de Windows no distinguen mayúsculas).
pub fn classify_state(
    registered_command: Option<&str>,
    expected_command: &str,
) -> IntegrationState {
    match registered_command {
        None => IntegrationState::NotInstalled,
        Some(found) if found.eq_ignore_ascii_case(expected_command) => IntegrationState::Installed,
        Some(found) => IntegrationState::OutdatedPath {
            registered: found.to_owned(),
        },
    }
}

fn lowered_components(path: &Path) -> Vec<String> {
    path.components()
        .map(|part| part.as_os_str().to_string_lossy().to_lowercase())
        .collect()
}

/// Detecta si el ejecutable está en una ubicación poco duradera para asociar archivos.
pub fn location_warning(exe: &Path, temp_dir: &Path) -> Option<LocationWarning> {
    let parts = lowered_components(exe);
    let temp = lowered_components(temp_dir);
    let in_temp_dir = !temp.is_empty() && parts.starts_with(&temp);
    let in_appdata_temp = parts
        .windows(3)
        .any(|w| w[0] == "appdata" && w[1] == "local" && w[2] == "temp");
    if in_temp_dir || in_appdata_temp {
        return Some(LocationWarning::Temporary);
    }
    let in_target = parts
        .windows(2)
        .any(|w| w[0] == "target" && matches!(w[1].as_str(), "debug" | "release"));
    in_target.then_some(LocationWarning::BuildOutput)
}

// ----------------------------------------------------------------------------
// Stubs para plataformas sin registro de Windows.
// ----------------------------------------------------------------------------

#[cfg(not(windows))]
pub fn detect_state(_exe: &Path) -> Result<IntegrationState, ShellError> {
    Err(ShellError::Unsupported)
}

#[cfg(not(windows))]
pub fn install(_exe: &Path) -> Result<(), ShellError> {
    Err(ShellError::Unsupported)
}

#[cfg(not(windows))]
pub fn uninstall() -> Result<(), ShellError> {
    Err(ShellError::Unsupported)
}

#[cfg(not(windows))]
pub fn open_default_apps_settings() -> Result<SettingsTarget, ShellError> {
    Err(ShellError::Unsupported)
}

/// Ruta del ejecutable en ejecución.
pub fn current_exe() -> Result<std::path::PathBuf, ShellError> {
    std::env::current_exe().map_err(ShellError::ExePath)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const EXE: &str = r"C:\Program Files\Colibri\ColibriIMG.exe";

    #[test]
    fn open_command_quotes_exe_and_argument() {
        assert_eq!(
            open_command(EXE),
            r#""C:\Program Files\Colibri\ColibriIMG.exe" "%1""#
        );
    }

    #[test]
    fn icon_reference_points_at_first_icon_of_exe() {
        assert_eq!(icon_ref(EXE), format!("{EXE},0"));
    }

    #[test]
    fn display_exe_strips_verbatim_prefix() {
        let path = PathBuf::from(r"\\?\C:\apps\ColibriIMG.exe");
        assert_eq!(display_exe(&path).unwrap(), r"C:\apps\ColibriIMG.exe");
        let plain = PathBuf::from(r"C:\apps\ColibriIMG.exe");
        assert_eq!(display_exe(&plain).unwrap(), r"C:\apps\ColibriIMG.exe");
    }

    fn find<'a>(plan: &'a [RegEntry], root: Root, key: &str, name: &str) -> Option<&'a RegEntry> {
        plan.iter()
            .find(|e| e.root == root && e.key == key && e.name == name)
    }

    #[test]
    fn plan_registers_prog_id_with_open_command() {
        let plan = install_plan(EXE);
        let entry = find(
            &plan,
            Root::Classes,
            r"ColibriIMG.Image\shell\open\command",
            "",
        )
        .expect("falta el comando del ProgID");
        assert_eq!(entry.data, RegData::Str(open_command(EXE)));
        let description = find(&plan, Root::Classes, PROG_ID, "").expect("falta la descripción");
        assert_eq!(
            description.data,
            RegData::Str("Imagen de Colibri IMG".into())
        );
    }

    #[test]
    fn plan_adds_context_menu_for_all_images() {
        let plan = install_plan(EXE);
        let key = r"SystemFileAssociations\image\shell\ColibriIMG";
        let label = find(&plan, Root::Classes, key, "").expect("falta el texto del menú");
        assert_eq!(label.data, RegData::Str("Abrir con Colibri IMG".into()));
        let icon = find(&plan, Root::Classes, key, "Icon").expect("falta el icono");
        assert_eq!(icon.data, RegData::Str(icon_ref(EXE)));
        let command =
            find(&plan, Root::Classes, &format!(r"{key}\command"), "").expect("falta el comando");
        assert_eq!(command.data, RegData::Str(open_command(EXE)));
    }

    #[test]
    fn plan_adds_menu_entry_for_every_extension() {
        let plan = install_plan(EXE);
        for extension in EXTENSIONS.iter() {
            let key = format!(r"SystemFileAssociations\{extension}\shell\ColibriIMG\command");
            assert!(
                find(&plan, Root::Classes, &key, "").is_some(),
                "{extension}"
            );
        }
    }

    #[test]
    fn plan_adds_open_with_progid_for_every_extension() {
        let plan = install_plan(EXE);
        for extension in EXTENSIONS.iter() {
            let key = format!(r"{extension}\OpenWithProgids");
            let entry = find(&plan, Root::Classes, &key, PROG_ID)
                .unwrap_or_else(|| panic!("falta OpenWithProgids en {extension}"));
            assert_eq!(entry.data, RegData::Empty);
        }
    }

    #[test]
    fn plan_registers_capabilities_and_registered_application() {
        let plan = install_plan(EXE);
        let registered = find(
            &plan,
            Root::Software,
            "RegisteredApplications",
            "ColibriIMG",
        )
        .expect("falta RegisteredApplications");
        assert_eq!(
            registered.data,
            RegData::Str(r"Software\ColibriIMG\Capabilities".into())
        );
        let caps = r"ColibriIMG\Capabilities";
        assert!(find(&plan, Root::Software, caps, "ApplicationName").is_some());
        assert!(find(&plan, Root::Software, caps, "ApplicationDescription").is_some());
        for extension in EXTENSIONS.iter() {
            let entry = find(
                &plan,
                Root::Software,
                r"ColibriIMG\Capabilities\FileAssociations",
                extension.as_str(),
            )
            .unwrap_or_else(|| panic!("falta FileAssociations de {extension}"));
            assert_eq!(entry.data, RegData::Str(PROG_ID.into()));
        }
    }

    #[test]
    fn plan_registers_application_key_for_open_with() {
        let plan = install_plan(EXE);
        let name = find(
            &plan,
            Root::Classes,
            r"Applications\ColibriIMG.exe",
            "FriendlyAppName",
        )
        .expect("falta FriendlyAppName");
        assert_eq!(name.data, RegData::Str("Colibri IMG".into()));
        assert!(
            find(
                &plan,
                Root::Classes,
                r"Applications\ColibriIMG.exe\shell\open\command",
                ""
            )
            .is_some()
        );
    }

    #[test]
    fn plan_never_touches_user_choice() {
        for entry in install_plan(EXE) {
            assert!(!entry.key.to_lowercase().contains("userchoice"));
        }
    }

    #[test]
    fn uninstall_only_removes_own_keys_and_values() {
        for removal in uninstall_plan() {
            match removal {
                Removal::Key { key, .. } => assert!(
                    key.contains("ColibriIMG"),
                    "se borraría una clave ajena: {key}"
                ),
                Removal::Value { key, name, .. } => assert!(
                    name == PROG_ID || name == APP_KEY,
                    "se borraría un valor ajeno {name} en {key}"
                ),
            }
        }
    }

    #[test]
    fn uninstall_covers_everything_the_install_creates() {
        let removals = uninstall_plan();
        for entry in install_plan(EXE) {
            let covered = removals.iter().any(|removal| match removal {
                Removal::Key { root, key } => {
                    *root == entry.root
                        && (entry.key == *key || entry.key.starts_with(&format!("{key}\\")))
                }
                Removal::Value { root, key, name } => {
                    *root == entry.root && entry.key == *key && entry.name == *name
                }
            });
            assert!(covered, "no se desinstala {}\\{}", entry.key, entry.name);
        }
    }

    #[test]
    fn state_detection_compares_commands_ignoring_case() {
        let expected = open_command(EXE);
        assert_eq!(
            classify_state(None, &expected),
            IntegrationState::NotInstalled
        );
        assert_eq!(
            classify_state(Some(&expected.to_uppercase()), &expected),
            IntegrationState::Installed
        );
        let old = open_command(r"D:\old\ColibriIMG.exe");
        assert_eq!(
            classify_state(Some(&old), &expected),
            IntegrationState::OutdatedPath { registered: old }
        );
        assert!(!IntegrationState::NotInstalled.is_present());
    }

    #[test]
    fn warns_about_temp_and_target_locations() {
        let temp = PathBuf::from(r"C:\Users\ana\AppData\Local\Temp");
        let in_temp = PathBuf::from(r"C:\Users\ana\AppData\Local\Temp\x\ColibriIMG.exe");
        assert_eq!(
            location_warning(&in_temp, &temp),
            Some(LocationWarning::Temporary)
        );
        let appdata = PathBuf::from(r"c:\users\ana\appdata\local\temp\ColibriIMG.exe");
        assert_eq!(
            location_warning(&appdata, Path::new(r"D:\otra")),
            Some(LocationWarning::Temporary)
        );
        let build = PathBuf::from(r"C:\dev\colibri-img\target\release\colibri-img.exe");
        assert_eq!(
            location_warning(&build, &temp),
            Some(LocationWarning::BuildOutput)
        );
    }

    #[test]
    fn no_warning_for_normal_locations() {
        let temp = PathBuf::from(r"C:\Users\ana\AppData\Local\Temp");
        let good = PathBuf::from(r"C:\Program Files\Colibri\ColibriIMG.exe");
        assert_eq!(location_warning(&good, &temp), None);
        let target_like = PathBuf::from(r"C:\target\ColibriIMG.exe");
        assert_eq!(location_warning(&target_like, &temp), None);
    }
}
