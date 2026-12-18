//! Instalación para el usuario actual, sin administrador.
//!
//! Todo vive bajo el perfil del usuario: el programa en `%LOCALAPPDATA%\Programs\ColibriIMG`, el
//! acceso directo en el menú Inicio (`%APPDATA%`) y las asociaciones en `HKCU`. Nunca se toca
//! `Program Files`, `HKLM` ni `UserChoice`.
//!
//! Este archivo contiene la parte pura (rutas, marcadores, detección del primer arranque y los
//! *planes* de instalación y desinstalación), que se prueba sin tocar el disco real. La ejecución
//! de los planes está en [`exec`].

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::shell_integration::{self, LocationWarning, Removal, ShellError};

mod exec;
#[cfg(windows)]
mod shortcut;

pub mod command;

pub use exec::{InstallContext, InstallReport, install, launch, uninstall};

/// Carpeta de la aplicación dentro de `Programs` y de los datos de estado.
const APP_DIR: &str = "ColibriIMG";
const PROGRAMS_DIR: &str = "Programs";
/// Acceso directo del menú Inicio.
pub const SHORTCUT_FILE: &str = "Colibri IMG.lnk";
const MARKER_FILE: &str = "installed.json";
const PORTABLE_FILE: &str = "portable.json";
/// Si vale algo distinto de vacío o `0`, no se ofrece instalar en el primer arranque.
pub const DISABLE_ENV: &str = "COLIBRI_NO_INSTALL";

#[derive(Debug, Error)]
pub enum InstallError {
    #[error("Windows no define {0}, así que no se sabe dónde instalar para tu usuario.")]
    MissingEnv(&'static str),
    #[error("No se pudo {action} «{}»: {source}", .path.display())]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("No se pudieron guardar los datos de instalación: {0}")]
    Marker(String),
    #[error(transparent)]
    Shell(#[from] ShellError),
    #[cfg(not(windows))]
    #[error("La instalación solo está disponible en Windows.")]
    Unsupported,
}

impl InstallError {
    fn io(action: &'static str, path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            action,
            path: path.to_path_buf(),
            source,
        }
    }
}

/// Carpetas del perfil del usuario donde se instala.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallPaths {
    local_app_data: PathBuf,
    app_data: PathBuf,
}

impl InstallPaths {
    pub fn new(local_app_data: impl Into<PathBuf>, app_data: impl Into<PathBuf>) -> Self {
        Self {
            local_app_data: local_app_data.into(),
            app_data: app_data.into(),
        }
    }

    /// Lee `%LOCALAPPDATA%` y `%APPDATA%` del entorno.
    pub fn from_env() -> Result<Self, InstallError> {
        let read = |name: &'static str| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .ok_or(InstallError::MissingEnv(name))
        };
        Ok(Self::new(read("LOCALAPPDATA")?, read("APPDATA")?))
    }

    /// `%LOCALAPPDATA%\ColibriIMG`: marcadores, informes y cachés.
    pub fn state_dir(&self) -> PathBuf {
        self.local_app_data.join(APP_DIR)
    }

    pub fn marker_file(&self) -> PathBuf {
        self.state_dir().join(MARKER_FILE)
    }

    pub fn portable_file(&self) -> PathBuf {
        self.state_dir().join(PORTABLE_FILE)
    }

    /// `%LOCALAPPDATA%\Programs\ColibriIMG`.
    pub fn install_dir(&self) -> PathBuf {
        self.local_app_data.join(PROGRAMS_DIR).join(APP_DIR)
    }

    /// Ejecutable instalado.
    pub fn installed_exe(&self) -> PathBuf {
        self.install_dir().join(shell_integration::APP_EXE_NAME)
    }

    /// Acceso directo en el menú Inicio del usuario.
    pub fn shortcut_path(&self) -> PathBuf {
        self.app_data
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join(SHORTCUT_FILE)
    }
}

/// Datos de una instalación hecha por Colibri IMG (`installed.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallMarker {
    pub version: String,
    pub exe: String,
}

/// Preferencia «solo portable» (`portable.json`): no se vuelve a ofrecer instalar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PortableChoice {
    version: String,
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), InstallError> {
    let json = serde_json::to_string_pretty(value)
        .map_err(|error| InstallError::Marker(error.to_string()))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|source| InstallError::io("crear la carpeta", parent, source))?;
    }
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, json).map_err(|source| InstallError::io("escribir", &temp, source))?;
    std::fs::rename(&temp, path).map_err(|source| InstallError::io("guardar", path, source))
}

/// Marcador de instalación; `None` si no existe o no se puede leer.
pub fn read_marker(paths: &InstallPaths) -> Option<InstallMarker> {
    let text = std::fs::read_to_string(paths.marker_file()).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn write_marker(paths: &InstallPaths, marker: &InstallMarker) -> Result<(), InstallError> {
    write_json_atomic(&paths.marker_file(), marker)
}

/// Borra el marcador; que no exista no es un error.
pub fn remove_marker(paths: &InstallPaths) -> Result<(), InstallError> {
    remove_file_if_exists(&paths.marker_file())
}

/// ¿El usuario eligió usar solo la versión portable?
pub fn portable_chosen(paths: &InstallPaths) -> bool {
    paths.portable_file().is_file()
}

/// Guarda la preferencia «solo portable».
pub fn mark_portable(paths: &InstallPaths) -> Result<(), InstallError> {
    let choice = PortableChoice {
        version: env!("CARGO_PKG_VERSION").to_owned(),
    };
    write_json_atomic(&paths.portable_file(), &choice)
}

/// Quita la preferencia «solo portable» (al instalar de verdad deja de tener sentido).
pub fn clear_portable(paths: &InstallPaths) -> Result<(), InstallError> {
    remove_file_if_exists(&paths.portable_file())
}

fn remove_file_if_exists(path: &Path) -> Result<(), InstallError> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(InstallError::io("borrar", path, error))
        }
        _ => Ok(()),
    }
}

/// Forma comparable de una ruta de Windows: sin `\\?\`, con `\`, sin barra final y en minúsculas.
fn comparable(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', "\\");
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    text.trim_end_matches('\\').to_lowercase()
}

/// ¿Ambas rutas apuntan al mismo archivo? Compara también las rutas resueltas (enlaces, `..`).
pub fn same_path(a: &Path, b: &Path) -> bool {
    if comparable(a) == comparable(b) {
        return true;
    }
    matches!(
        (a.canonicalize(), b.canonicalize()),
        (Ok(a), Ok(b)) if comparable(&a) == comparable(&b)
    )
}

/// Datos para decidir si toca ofrecer la instalación.
#[derive(Debug, Clone, Copy)]
pub struct FirstRunContext<'a> {
    pub current_exe: &'a Path,
    pub paths: &'a InstallPaths,
    pub marker: Option<&'a InstallMarker>,
    pub installed_exe_exists: bool,
    pub portable_chosen: bool,
    /// Desactivado por `COLIBRI_NO_INSTALL`.
    pub disabled: bool,
    /// Se ejecuta desde la carpeta de compilación (`target\debug|release`).
    pub dev_build: bool,
}

/// ¿Es el primer arranque y hay que ofrecer la instalación?
///
/// No se repite si: ya se ejecuta la copia instalada (evita el bucle al relanzarla), el usuario
/// eligió «solo portable», ya hay una instalación válida (marcador y ejecutable presentes), o es
/// una compilación de desarrollo. Si el marcador existe pero alguien borró el ejecutable
/// instalado, se vuelve a ofrecer.
pub fn needs_first_run(context: &FirstRunContext<'_>) -> bool {
    if context.disabled || context.dev_build || context.portable_chosen {
        return false;
    }
    if same_path(context.current_exe, &context.paths.installed_exe()) {
        return false;
    }
    !(context.marker.is_some() && context.installed_exe_exists)
}

/// Evalúa [`needs_first_run`] con el estado real del equipo.
pub fn first_run_pending() -> bool {
    if !cfg!(windows) {
        return false;
    }
    let (Ok(current_exe), Ok(paths)) = (std::env::current_exe(), InstallPaths::from_env()) else {
        return false;
    };
    let marker = read_marker(&paths);
    let installed_exe_exists = paths.installed_exe().is_file();
    let dev_build = shell_integration::location_warning(&current_exe, &std::env::temp_dir())
        == Some(LocationWarning::BuildOutput);
    needs_first_run(&FirstRunContext {
        current_exe: &current_exe,
        paths: &paths,
        marker: marker.as_ref(),
        installed_exe_exists,
        portable_chosen: portable_chosen(&paths),
        disabled: std::env::var(DISABLE_ENV).is_ok_and(|v| !v.is_empty() && v != "0"),
        dev_build,
    })
}

/// Qué hacer con la copia instalada cuando se ejecuta un ejecutable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallSync {
    /// No hay nada que sincronizar.
    None,
    /// Se ejecuta la copia instalada: solo actualizar la versión del marcador.
    RefreshMarker,
    /// Se ejecuta otro ejecutable más nuevo: reemplazar la copia instalada y el marcador.
    UpdateInstalled,
}

/// Decide si hay que actualizar la copia instalada comparando la versión del ejecutable actual
/// con la del marcador de instalación.
pub fn plan_install_sync(
    current_exe: &Path,
    paths: &InstallPaths,
    marker: Option<&InstallMarker>,
    installed_exe_exists: bool,
    current_version: &str,
) -> InstallSync {
    let Some(marker) = marker else {
        return InstallSync::None;
    };
    let target_exe = paths.installed_exe();
    if same_path(current_exe, &target_exe) {
        return if crate::update::version_greater(current_version, &marker.version) {
            InstallSync::RefreshMarker
        } else {
            InstallSync::None
        };
    }
    if installed_exe_exists && crate::update::version_greater(current_version, &marker.version) {
        InstallSync::UpdateInstalled
    } else {
        InstallSync::None
    }
}

/// Si hay una copia instalada de una versión anterior y se ejecuta una más nueva, actualiza la
/// copia instalada y el marcador. Devuelve un aviso si reemplazó la instalación.
///
/// Si se ejecuta la propia copia instalada (por ejemplo tras una autoactualización), solo
/// refresca la versión del marcador.
pub fn sync_installed_copy() -> Result<Option<String>, InstallError> {
    if !cfg!(windows) {
        return Ok(None);
    }
    let (Ok(current_exe), Ok(paths)) = (std::env::current_exe(), InstallPaths::from_env()) else {
        return Ok(None);
    };
    let dev_build = shell_integration::location_warning(&current_exe, &std::env::temp_dir())
        == Some(LocationWarning::BuildOutput);
    if dev_build {
        return Ok(None);
    }
    let marker = read_marker(&paths);
    let target_exe = paths.installed_exe();
    let installed_exe_exists = target_exe.is_file();
    let current_version = env!("CARGO_PKG_VERSION");
    match plan_install_sync(
        &current_exe,
        &paths,
        marker.as_ref(),
        installed_exe_exists,
        current_version,
    ) {
        InstallSync::None => Ok(None),
        InstallSync::RefreshMarker => {
            let exe_text = shell_integration::display_exe(&target_exe)?;
            write_marker(
                &paths,
                &InstallMarker {
                    version: current_version.to_owned(),
                    exe: exe_text,
                },
            )?;
            Ok(None)
        }
        InstallSync::UpdateInstalled => {
            std::fs::create_dir_all(paths.install_dir()).map_err(|source| {
                InstallError::io("crear la carpeta", &paths.install_dir(), source)
            })?;
            let temp = target_exe.with_extension("exe.new");
            std::fs::copy(&current_exe, &temp)
                .map_err(|source| InstallError::io("copiar a", &temp, source))?;
            std::fs::rename(&temp, &target_exe).map_err(|error| {
                let _ = std::fs::remove_file(&temp);
                InstallError::io("reemplazar", &target_exe, error)
            })?;
            let exe_text = shell_integration::display_exe(&target_exe)?;
            write_marker(
                &paths,
                &InstallMarker {
                    version: current_version.to_owned(),
                    exe: exe_text,
                },
            )?;
            Ok(Some(format!(
                "Copia instalada actualizada a la versión v{current_version}."
            )))
        }
    }
}

/// Qué hará la instalación con `source_exe`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallPlan {
    pub source_exe: PathBuf,
    pub target_exe: PathBuf,
    pub install_dir: PathBuf,
    /// Falso si el ejecutable actual ya es el instalado.
    pub copy_exe: bool,
    pub shortcut: PathBuf,
    pub marker: PathBuf,
}

pub fn plan_install(paths: &InstallPaths, current_exe: &Path) -> InstallPlan {
    let target_exe = paths.installed_exe();
    InstallPlan {
        source_exe: current_exe.to_path_buf(),
        copy_exe: !same_path(current_exe, &target_exe),
        target_exe,
        install_dir: paths.install_dir(),
        shortcut: paths.shortcut_path(),
        marker: paths.marker_file(),
    }
}

/// Qué quitará la desinstalación. Nunca incluye imágenes del usuario ni `UserChoice`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallPlan {
    pub shortcut: PathBuf,
    pub marker: PathBuf,
    pub target_exe: PathBuf,
    pub install_dir: PathBuf,
    /// El proceso en marcha es la copia instalada: no puede borrarse a sí misma al instante.
    pub running_from_install: bool,
    pub registry: Vec<Removal>,
}

pub fn plan_uninstall(paths: &InstallPaths, current_exe: &Path) -> UninstallPlan {
    let target_exe = paths.installed_exe();
    UninstallPlan {
        shortcut: paths.shortcut_path(),
        marker: paths.marker_file(),
        running_from_install: same_path(current_exe, &target_exe),
        target_exe,
        install_dir: paths.install_dir(),
        registry: shell_integration::uninstall_plan(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths() -> InstallPaths {
        InstallPaths::new(
            r"C:\Users\José Pérez\AppData\Local",
            r"C:\Users\José Pérez\AppData\Roaming",
        )
    }

    fn context<'a>(
        paths: &'a InstallPaths,
        current_exe: &'a Path,
        marker: Option<&'a InstallMarker>,
    ) -> FirstRunContext<'a> {
        FirstRunContext {
            current_exe,
            paths,
            marker,
            installed_exe_exists: marker.is_some(),
            portable_chosen: false,
            disabled: false,
            dev_build: false,
        }
    }

    fn marker() -> InstallMarker {
        InstallMarker {
            version: "0.5.0".into(),
            exe: paths().installed_exe().to_string_lossy().into_owned(),
        }
    }

    const DOWNLOADS_EXE: &str = r"C:\Users\José Pérez\Descargas\ColibriIMG.exe";

    #[test]
    fn install_paths_follow_the_user_profile_layout() {
        let paths = paths();
        assert_eq!(
            paths.installed_exe(),
            PathBuf::from(r"C:\Users\José Pérez\AppData\Local\Programs\ColibriIMG\ColibriIMG.exe")
        );
        assert_eq!(
            paths.marker_file(),
            PathBuf::from(r"C:\Users\José Pérez\AppData\Local\ColibriIMG\installed.json")
        );
        assert_eq!(
            paths.shortcut_path(),
            PathBuf::from(
                r"C:\Users\José Pérez\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Colibri IMG.lnk"
            )
        );
    }

    #[test]
    fn install_paths_never_use_program_files() {
        let paths = paths();
        for path in [
            paths.installed_exe(),
            paths.shortcut_path(),
            paths.marker_file(),
        ] {
            assert!(
                !path
                    .to_string_lossy()
                    .to_lowercase()
                    .contains("program files")
            );
        }
    }

    #[test]
    fn first_run_is_needed_for_a_fresh_exe_in_downloads() {
        let paths = paths();
        assert!(needs_first_run(&context(
            &paths,
            Path::new(DOWNLOADS_EXE),
            None
        )));
    }

    #[test]
    fn first_run_is_not_repeated_after_install() {
        let paths = paths();
        let marker = marker();
        let ctx = context(&paths, Path::new(DOWNLOADS_EXE), Some(&marker));
        assert!(!needs_first_run(&ctx));
    }

    #[test]
    fn running_the_installed_copy_never_asks_again_even_without_marker() {
        let paths = paths();
        let installed = paths.installed_exe();
        assert!(!needs_first_run(&context(&paths, &installed, None)));
    }

    #[test]
    fn installed_path_comparison_ignores_case_and_verbatim_prefix() {
        let paths = paths();
        let shouty = PathBuf::from(
            r"\\?\c:\users\josé pérez\appdata\local\programs\colibriimg\COLIBRIIMG.EXE",
        );
        assert!(!needs_first_run(&context(&paths, &shouty, None)));
    }

    #[test]
    fn first_run_returns_when_installed_exe_was_deleted() {
        let paths = paths();
        let marker = marker();
        let mut ctx = context(&paths, Path::new(DOWNLOADS_EXE), Some(&marker));
        ctx.installed_exe_exists = false;
        assert!(needs_first_run(&ctx));
    }

    #[test]
    fn portable_choice_disabled_flag_and_dev_builds_skip_first_run() {
        let paths = paths();
        let exe = Path::new(DOWNLOADS_EXE);
        for tweak in [
            |c: &mut FirstRunContext<'_>| c.portable_chosen = true,
            |c: &mut FirstRunContext<'_>| c.disabled = true,
            |c: &mut FirstRunContext<'_>| c.dev_build = true,
        ] {
            let mut ctx = context(&paths, exe, None);
            tweak(&mut ctx);
            assert!(!needs_first_run(&ctx));
        }
    }

    #[test]
    fn install_plan_copies_when_running_from_elsewhere() {
        let paths = paths();
        let plan = plan_install(&paths, Path::new(DOWNLOADS_EXE));
        assert!(plan.copy_exe);
        assert_eq!(plan.target_exe, paths.installed_exe());
        assert_eq!(plan.shortcut, paths.shortcut_path());
        assert_eq!(plan.marker, paths.marker_file());
    }

    #[test]
    fn install_plan_does_not_copy_onto_itself() {
        let paths = paths();
        let plan = plan_install(&paths, &paths.installed_exe());
        assert!(!plan.copy_exe);
    }

    #[test]
    fn uninstall_plan_removes_only_our_files_and_registry_entries() {
        let paths = paths();
        let plan = plan_uninstall(&paths, Path::new(DOWNLOADS_EXE));
        assert!(!plan.running_from_install);
        assert_eq!(plan.registry, shell_integration::uninstall_plan());
        assert!(plan.target_exe.starts_with(&plan.install_dir));
        assert!(plan.shortcut.to_string_lossy().ends_with("Colibri IMG.lnk"));
        assert!(plan.registry.iter().all(|removal| match removal {
            Removal::Key { key, .. } => key.contains("ColibriIMG"),
            Removal::Value { name, .. } => name == "ColibriIMG" || name == "ColibriIMG.Image",
        }));
    }

    #[test]
    fn uninstall_plan_detects_running_from_install() {
        let paths = paths();
        let plan = plan_uninstall(&paths, &paths.installed_exe());
        assert!(plan.running_from_install);
    }

    #[test]
    fn marker_and_portable_choice_round_trip_on_disk() {
        let root = std::env::temp_dir().join(format!("colibri-marker-{}", std::process::id()));
        let paths = InstallPaths::new(root.join("Local"), root.join("Roaming"));
        assert!(read_marker(&paths).is_none());
        assert!(!portable_chosen(&paths));

        let written = marker();
        write_marker(&paths, &written).expect("guardar marcador");
        assert_eq!(read_marker(&paths), Some(written));
        remove_marker(&paths).expect("borrar marcador");
        remove_marker(&paths).expect("borrar dos veces no falla");
        assert!(read_marker(&paths).is_none());

        mark_portable(&paths).expect("guardar preferencia");
        assert!(portable_chosen(&paths));
        clear_portable(&paths).expect("quitar preferencia");
        let still_chosen = portable_chosen(&paths);
        let _ = std::fs::remove_dir_all(&root);
        assert!(!still_chosen);
    }

    #[test]
    fn corrupt_marker_is_treated_as_missing() {
        let root = std::env::temp_dir().join(format!("colibri-badmarker-{}", std::process::id()));
        let paths = InstallPaths::new(root.join("Local"), root.join("Roaming"));
        std::fs::create_dir_all(paths.state_dir()).expect("crear carpeta");
        std::fs::write(paths.marker_file(), "{ no es json").expect("escribir");
        let found = read_marker(&paths);
        let _ = std::fs::remove_dir_all(&root);
        assert!(found.is_none());
    }

    #[test]
    fn newer_exe_from_downloads_updates_older_install() {
        let paths = paths();
        let marker = marker(); // version 0.5.0
        let plan = plan_install_sync(
            Path::new(DOWNLOADS_EXE),
            &paths,
            Some(&marker),
            true,
            "0.7.1",
        );
        assert_eq!(plan, InstallSync::UpdateInstalled);
    }

    #[test]
    fn same_or_older_exe_from_downloads_does_not_touch_install() {
        let paths = paths();
        let marker = marker(); // version 0.5.0
        for version in ["0.5.0", "0.4.9"] {
            let plan = plan_install_sync(
                Path::new(DOWNLOADS_EXE),
                &paths,
                Some(&marker),
                true,
                version,
            );
            assert_eq!(plan, InstallSync::None);
        }
    }

    #[test]
    fn running_newer_installed_copy_only_refreshes_marker() {
        let paths = paths();
        let marker = marker(); // version 0.5.0
        let installed = paths.installed_exe();
        let plan = plan_install_sync(&installed, &paths, Some(&marker), true, "0.7.1");
        assert_eq!(plan, InstallSync::RefreshMarker);
    }

    #[test]
    fn no_marker_or_missing_installed_exe_means_no_sync() {
        let paths = paths();
        let marker = marker();
        assert_eq!(
            plan_install_sync(Path::new(DOWNLOADS_EXE), &paths, None, true, "0.7.1"),
            InstallSync::None
        );
        assert_eq!(
            plan_install_sync(
                Path::new(DOWNLOADS_EXE),
                &paths,
                Some(&marker),
                false,
                "0.7.1"
            ),
            InstallSync::None
        );
    }
}
