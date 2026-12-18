//! Escritura real en `HKCU`. Todo el árbol se puede desviar con [`Layout`] para probarlo sin
//! tocar las claves reales del usuario.

use std::borrow::Cow;
use std::io;
use std::path::Path;

use winreg::RegKey;
use winreg::RegValue;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_NONE};

use super::{
    IntegrationState, RegData, RegEntry, Removal, Root, SettingsTarget, ShellError, classify_state,
    display_exe, image_verb_key, install_plan, open_command, uninstall_plan,
};

/// Raíces (bajo HKCU) donde se escriben `Classes` y `Software`.
#[derive(Debug, Clone)]
pub struct Layout {
    classes: String,
    software: String,
}

impl Layout {
    /// Las claves reales: `HKCU\Software\Classes` y `HKCU\Software`.
    pub fn live() -> Self {
        Self {
            classes: r"Software\Classes".to_owned(),
            software: "Software".to_owned(),
        }
    }

    /// Un árbol aislado bajo `HKCU\Software\ColibriIMG-test\<name>`, solo para pruebas.
    #[cfg(test)]
    pub fn sandbox(name: &str) -> Self {
        let base = format!(r"Software\ColibriIMG-test\{name}");
        Self {
            classes: format!(r"{base}\Classes"),
            software: format!(r"{base}\Software"),
        }
    }

    fn path(&self, root: Root, key: &str) -> String {
        let base = match root {
            Root::Classes => &self.classes,
            Root::Software => &self.software,
        };
        format!(r"{base}\{key}")
    }
}

fn registry_error(action: &'static str, key: &str, source: io::Error) -> ShellError {
    ShellError::Registry {
        action,
        key: format!(r"HKCU\{key}"),
        source,
    }
}

fn write_entry(hkcu: &RegKey, layout: &Layout, entry: &RegEntry) -> Result<(), ShellError> {
    let path = layout.path(entry.root, &entry.key);
    let (key, _) = hkcu
        .create_subkey(&path)
        .map_err(|e| registry_error("crear la clave", &path, e))?;
    let result = match &entry.data {
        RegData::Str(text) => key.set_value(&entry.name, text),
        RegData::Empty => key.set_raw_value(
            &entry.name,
            &RegValue {
                bytes: Cow::Borrowed(&[]),
                vtype: REG_NONE,
            },
        ),
    };
    result.map_err(|e| registry_error("escribir el valor en", &path, e))
}

fn ignore_not_found(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn apply_removal(hkcu: &RegKey, layout: &Layout, removal: &Removal) -> Result<(), ShellError> {
    match removal {
        Removal::Key { root, key } => {
            let path = layout.path(*root, key);
            ignore_not_found(hkcu.delete_subkey_all(&path))
                .map_err(|e| registry_error("borrar la clave", &path, e))
        }
        Removal::Value { root, key, name } => {
            let path = layout.path(*root, key);
            let opened = match hkcu.open_subkey_with_flags(&path, KEY_SET_VALUE) {
                Ok(opened) => opened,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(registry_error("abrir la clave", &path, error)),
            };
            ignore_not_found(opened.delete_value(name))
                .map_err(|e| registry_error("borrar el valor de", &path, e))
        }
    }
}

/// Escribe toda la integración para `exe`. Es idempotente: volver a llamarla actualiza las rutas.
pub fn install_in(layout: &Layout, exe: &Path) -> Result<(), ShellError> {
    let exe = display_exe(exe)?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    for entry in install_plan(&exe) {
        write_entry(&hkcu, layout, &entry)?;
    }
    Ok(())
}

/// Borra solo lo que creó `install_in`.
pub fn uninstall_in(layout: &Layout) -> Result<(), ShellError> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    uninstall_plan()
        .iter()
        .try_for_each(|removal| apply_removal(&hkcu, layout, removal))
}

/// Lee el comando del menú contextual y lo compara con el del ejecutable actual.
pub fn detect_in(layout: &Layout, exe: &Path) -> Result<IntegrationState, ShellError> {
    let expected = open_command(&display_exe(exe)?);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let path = layout.path(Root::Classes, &format!(r"{}\command", image_verb_key()));
    let registered = match hkcu.open_subkey_with_flags(&path, KEY_READ) {
        Ok(key) => Some(
            key.get_value::<String, _>("")
                .map_err(|e| registry_error("leer", &path, e))?,
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(registry_error("abrir la clave", &path, error)),
    };
    Ok(classify_state(registered.as_deref(), &expected))
}

/// Avisa al Explorador de que cambiaron las asociaciones para que refresque menús e iconos.
pub fn notify_association_change() {
    use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    // SAFETY: con SHCNF_IDLIST y SHCNE_ASSOCCHANGED ambos punteros se ignoran y pueden ser nulos.
    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        );
    }
}

/// Instala la integración real en `HKCU\Software` y notifica al Shell.
pub fn install(exe: &Path) -> Result<(), ShellError> {
    install_in(&Layout::live(), exe)?;
    notify_association_change();
    Ok(())
}

/// Desinstala la integración real y notifica al Shell.
pub fn uninstall() -> Result<(), ShellError> {
    uninstall_in(&Layout::live())?;
    notify_association_change();
    Ok(())
}

/// Estado real de la integración respecto a `exe`.
pub fn detect_state(exe: &Path) -> Result<IntegrationState, ShellError> {
    detect_in(&Layout::live(), exe)
}

fn launch_uri(uri: &str) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let operation: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = uri.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: los búferes terminan en nulo y viven durante la llamada; el resto son opcionales.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1, // SW_SHOWNORMAL
        )
    };
    // ShellExecuteW devuelve un valor > 32 si tuvo éxito.
    result as usize > 32
}

/// Abre la Configuración de Windows en la página de Colibri IMG (o, si falla, en la lista general).
pub fn open_default_apps_settings() -> Result<SettingsTarget, ShellError> {
    if launch_uri("ms-settings:defaultapps?registeredAppUser=ColibriIMG") {
        Ok(SettingsTarget::ThisApp)
    } else if launch_uri("ms-settings:defaultapps") {
        Ok(SettingsTarget::GeneralList)
    } else {
        Err(ShellError::OpenSettings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_integration::{EXTENSIONS, PROG_ID};
    use std::path::PathBuf;

    /// Borra el árbol de pruebas al terminar, incluso si el test falla.
    struct Sandbox {
        layout: Layout,
        root: String,
    }

    impl Sandbox {
        fn new(name: &str) -> Self {
            let root = format!(r"Software\ColibriIMG-test\{name}");
            let sandbox = Self {
                layout: Layout::sandbox(name),
                root,
            };
            sandbox.wipe();
            sandbox
        }

        fn wipe(&self) {
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let _ = ignore_not_found(hkcu.delete_subkey_all(&self.root));
        }

        fn key(&self, root: Root, path: &str) -> Option<RegKey> {
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(self.layout.path(root, path))
                .ok()
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            self.wipe();
            // Quita el padre `ColibriIMG-test` si quedó vacío (falla sin ruido si no lo está).
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let _ = hkcu.delete_subkey(r"Software\ColibriIMG-test");
        }
    }

    fn exe() -> PathBuf {
        PathBuf::from(r"C:\Colibri Test\ColibriIMG.exe")
    }

    #[test]
    fn install_writes_expected_values() {
        let sb = Sandbox::new("install");
        install_in(&sb.layout, &exe()).expect("la instalación debe funcionar");

        let command = sb
            .key(
                Root::Classes,
                r"SystemFileAssociations\image\shell\ColibriIMG\command",
            )
            .expect("falta el comando del menú");
        let text: String = command.get_value("").expect("valor predeterminado");
        assert_eq!(text, r#""C:\Colibri Test\ColibriIMG.exe" "%1""#);

        let verb = sb
            .key(
                Root::Classes,
                r"SystemFileAssociations\image\shell\ColibriIMG",
            )
            .expect("falta el verbo");
        let label: String = verb.get_value("").expect("texto del menú");
        assert_eq!(label, "Abrir con Colibri IMG");

        for extension in EXTENSIONS.iter() {
            let key = sb
                .key(Root::Classes, &format!(r"{extension}\OpenWithProgids"))
                .unwrap_or_else(|| panic!("falta OpenWithProgids de {extension}"));
            let value = key.get_raw_value(PROG_ID).expect("falta el ProgID");
            assert_eq!(value.vtype, REG_NONE);
        }

        let registered = sb
            .key(Root::Software, "RegisteredApplications")
            .expect("falta RegisteredApplications");
        let path: String = registered.get_value("ColibriIMG").expect("valor");
        assert_eq!(path, r"Software\ColibriIMG\Capabilities");
    }

    #[test]
    fn detect_follows_install_move_and_uninstall() {
        let sb = Sandbox::new("detect");
        assert_eq!(
            detect_in(&sb.layout, &exe()).expect("detectar"),
            IntegrationState::NotInstalled
        );
        install_in(&sb.layout, &exe()).expect("instalar");
        assert_eq!(
            detect_in(&sb.layout, &exe()).expect("detectar"),
            IntegrationState::Installed
        );

        let moved = PathBuf::from(r"D:\Otra\ColibriIMG.exe");
        assert!(matches!(
            detect_in(&sb.layout, &moved).expect("detectar"),
            IntegrationState::OutdatedPath { .. }
        ));
        // Volver a instalar con la nueva ruta actualiza las entradas.
        install_in(&sb.layout, &moved).expect("reinstalar");
        assert_eq!(
            detect_in(&sb.layout, &moved).expect("detectar"),
            IntegrationState::Installed
        );

        uninstall_in(&sb.layout).expect("desinstalar");
        assert_eq!(
            detect_in(&sb.layout, &moved).expect("detectar"),
            IntegrationState::NotInstalled
        );
    }

    #[test]
    fn uninstall_removes_ours_and_keeps_foreign_entries() {
        let sb = Sandbox::new("uninstall");
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        // Entradas ajenas que deben sobrevivir.
        let foreign_progids = sb.layout.path(Root::Classes, r".png\OpenWithProgids");
        let (progids, _) = hkcu.create_subkey(&foreign_progids).expect("clave ajena");
        progids
            .set_raw_value(
                "OtraApp.Image",
                &RegValue {
                    bytes: Cow::Borrowed(&[]),
                    vtype: REG_NONE,
                },
            )
            .expect("valor ajeno");
        let foreign_verb = sb
            .layout
            .path(Root::Classes, r"SystemFileAssociations\image\shell\OtraApp");
        hkcu.create_subkey(&foreign_verb).expect("verbo ajeno");
        let (registered, _) = hkcu
            .create_subkey(sb.layout.path(Root::Software, "RegisteredApplications"))
            .expect("RegisteredApplications");
        registered
            .set_value("OtraApp", &r"Software\OtraApp\Capabilities")
            .expect("valor ajeno");

        install_in(&sb.layout, &exe()).expect("instalar");
        uninstall_in(&sb.layout).expect("desinstalar");

        // Lo nuestro desapareció...
        assert!(sb.key(Root::Classes, PROG_ID).is_none());
        assert!(
            sb.key(Root::Classes, r"Applications\ColibriIMG.exe")
                .is_none()
        );
        assert!(sb.key(Root::Software, "ColibriIMG").is_none());
        assert!(
            sb.key(
                Root::Classes,
                r"SystemFileAssociations\image\shell\ColibriIMG"
            )
            .is_none()
        );
        let progids = sb
            .key(Root::Classes, r".png\OpenWithProgids")
            .expect("la clave ajena debe seguir");
        assert!(progids.get_raw_value(PROG_ID).is_err());
        let registered = sb
            .key(Root::Software, "RegisteredApplications")
            .expect("RegisteredApplications debe seguir");
        assert!(registered.get_raw_value("ColibriIMG").is_err());

        // ...y lo ajeno sigue intacto.
        assert!(progids.get_raw_value("OtraApp.Image").is_ok());
        assert!(
            sb.key(Root::Classes, r"SystemFileAssociations\image\shell\OtraApp")
                .is_some()
        );
        let other: String = registered.get_value("OtraApp").expect("valor ajeno");
        assert_eq!(other, r"Software\OtraApp\Capabilities");
    }

    #[test]
    fn uninstall_without_install_is_not_an_error() {
        let sb = Sandbox::new("empty");
        uninstall_in(&sb.layout).expect("desinstalar sin nada instalado");
    }
}
