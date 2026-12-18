//! Ejecución de los planes de instalación y desinstalación.

#[cfg(windows)]
pub use self::windows::*;

#[cfg(not(windows))]
pub use self::other::*;

/// Resultado de una instalación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReport {
    /// Ejecutable al que apuntan los accesos y las asociaciones.
    pub exe: std::path::PathBuf,
    /// Se copió una versión nueva a la carpeta de instalación.
    pub copied: bool,
    /// Avisos no fatales que se muestran al usuario.
    pub warnings: Vec<String>,
}

/// Resultado de una desinstalación.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UninstallReport {
    pub warnings: Vec<String>,
}

#[cfg(windows)]
mod windows {
    use std::path::Path;

    use super::{InstallReport, UninstallReport};
    use crate::install::{
        InstallError, InstallMarker, InstallPaths, InstallPlan, UninstallPlan, clear_portable,
        mark_portable, plan_install, plan_uninstall, remove_marker, shortcut, write_marker,
    };
    use crate::shell_integration;

    pub use crate::shell_integration::Layout;

    const SHORTCUT_DESCRIPTION: &str = "Visor y editor de imágenes rápido";

    /// Dónde y cómo se escribe: el perfil real o un árbol aislado (pruebas).
    #[derive(Debug, Clone)]
    pub struct InstallContext {
        pub paths: InstallPaths,
        pub layout: Layout,
        /// Avisar al Explorador de que cambiaron las asociaciones.
        pub notify_shell: bool,
    }

    impl InstallContext {
        /// El perfil real del usuario actual.
        pub fn live() -> Result<Self, InstallError> {
            Ok(Self {
                paths: InstallPaths::from_env()?,
                layout: Layout::live(),
                notify_shell: true,
            })
        }
    }

    /// Copia el ejecutable a un archivo temporal y lo renombra sobre el destino. Si el destino
    /// está en uso, el renombrado falla y no queda un archivo a medias.
    fn copy_exe(plan: &InstallPlan) -> Result<(), InstallError> {
        std::fs::create_dir_all(&plan.install_dir)
            .map_err(|e| InstallError::io("crear la carpeta", &plan.install_dir, e))?;
        let temp = plan.target_exe.with_extension("exe.new");
        std::fs::copy(&plan.source_exe, &temp)
            .map_err(|e| InstallError::io("copiar a", &temp, e))?;
        std::fs::rename(&temp, &plan.target_exe).map_err(|error| {
            // Limpieza de mejor esfuerzo: el error que se informa es el del renombrado.
            let _ = std::fs::remove_file(&temp);
            InstallError::io("reemplazar", &plan.target_exe, error)
        })
    }

    /// Instala para el usuario actual: copia el programa, crea el acceso directo del menú
    /// Inicio, registra las asociaciones y guarda `installed.json`. Es idempotente.
    pub fn install(
        context: &InstallContext,
        current_exe: &Path,
    ) -> Result<InstallReport, InstallError> {
        let plan = plan_install(&context.paths, current_exe);
        let mut warnings = Vec::new();

        let (exe, copied) = if plan.copy_exe {
            match copy_exe(&plan) {
                Ok(()) => (plan.target_exe.clone(), true),
                Err(error) if plan.target_exe.is_file() => {
                    warnings.push(format!(
                        "No se pudo actualizar la copia instalada ({error}); se sigue usando la anterior."
                    ));
                    (plan.target_exe.clone(), false)
                }
                Err(error) => {
                    warnings.push(format!(
                        "No se pudo copiar el programa a tu carpeta de usuario ({error}). Se registrará desde donde está ahora; no lo muevas."
                    ));
                    (plan.source_exe.clone(), false)
                }
            }
        } else {
            (plan.target_exe.clone(), false)
        };

        shell_integration::install_in(&context.layout, &exe)?;
        if context.notify_shell {
            shell_integration::notify_association_change();
        }

        if let Err(error) = create_shortcut(&plan.shortcut, &exe) {
            warnings.push(format!(
                "No se pudo crear el acceso directo del menú Inicio: {error}"
            ));
        }

        let marker = InstallMarker {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            exe: shell_integration::display_exe(&exe)?,
        };
        write_marker(&context.paths, &marker)?;
        if let Err(error) = clear_portable(&context.paths) {
            warnings.push(error.to_string());
        }
        Ok(InstallReport {
            exe,
            copied,
            warnings,
        })
    }

    fn create_shortcut(shortcut_path: &Path, exe: &Path) -> Result<(), String> {
        if let Some(parent) = shortcut_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        shortcut::create(shortcut_path, exe, SHORTCUT_DESCRIPTION)
    }

    fn remove_if_exists(path: &Path, warnings: &mut Vec<String>) {
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => warnings.push(format!("No se pudo borrar «{}»: {error}", path.display())),
        }
    }

    /// Caracteres que `cmd.exe` interpretaría dentro de la orden de borrado diferido.
    fn is_cmd_safe(path: &Path) -> bool {
        path.to_str()
            .is_some_and(|text| !text.contains(['%', '"', '^', '!']))
    }

    /// Borra el ejecutable (que sigue en ejecución) cuando el proceso termine, y la carpeta si
    /// queda vacía. Windows no deja borrar un .exe en uso, así que lo hace un `cmd` oculto que
    /// reintenta durante un minuto. Nunca borra recursivamente.
    fn schedule_delete(plan: &UninstallPlan) -> Result<(), String> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if !is_cmd_safe(&plan.target_exe) || !is_cmd_safe(&plan.install_dir) {
            return Err("la ruta contiene caracteres especiales".to_owned());
        }
        let exe = plan.target_exe.display();
        let dir = plan.install_dir.display();
        let script = format!(
            "\"for /L %n in (1,1,60) do (del /f /q \"{exe}\" >nul 2>&1 & if not exist \"{exe}\" (rmdir \"{dir}\" >nul 2>&1 & exit) else (ping -n 2 127.0.0.1 >nul))\""
        );
        std::process::Command::new("cmd.exe")
            .raw_arg("/D /S /C")
            .raw_arg(script)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map(drop)
            .map_err(|error| error.to_string())
    }

    /// Quita lo que instaló Colibri IMG: acceso directo, entradas del registro, marcador y la
    /// copia instalada. No toca imágenes del usuario, sus ajustes ni su elección de `UserChoice`.
    /// Deja la preferencia «solo portable» para no volver a ofrecer la instalación.
    pub fn uninstall(
        context: &InstallContext,
        current_exe: &Path,
    ) -> Result<UninstallReport, InstallError> {
        let plan = plan_uninstall(&context.paths, current_exe);
        let mut warnings = Vec::new();

        shell_integration::uninstall_in(&context.layout)?;
        if context.notify_shell {
            shell_integration::notify_association_change();
        }
        remove_if_exists(&plan.shortcut, &mut warnings);
        if let Err(error) = remove_marker(&context.paths) {
            warnings.push(error.to_string());
        }
        if let Err(error) = mark_portable(&context.paths) {
            warnings.push(error.to_string());
        }

        if plan.running_from_install {
            if let Err(error) = schedule_delete(&plan) {
                warnings.push(format!(
                    "No se pudo programar el borrado de «{}»: {error}",
                    plan.target_exe.display()
                ));
            }
        } else {
            remove_if_exists(&plan.target_exe, &mut warnings);
            // Solo se quita si queda vacía: nunca se borra contenido que no creamos.
            let _ = std::fs::remove_dir(&plan.install_dir);
        }
        Ok(UninstallReport { warnings })
    }

    /// Inicia `exe` (opcionalmente con una imagen) como proceso independiente.
    pub fn launch(exe: &Path, image: Option<&Path>) -> std::io::Result<()> {
        let mut command = std::process::Command::new(exe);
        if let Some(image) = image {
            command.arg(image);
        }
        command.spawn().map(drop)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::install::{portable_chosen, read_marker};
        use std::path::PathBuf;

        /// Perfil de mentira en `%TEMP%` y claves bajo `HKCU\Software\ColibriIMG-test`.
        struct Fixture {
            root: PathBuf,
            context: InstallContext,
            hkcu_root: String,
        }

        impl Fixture {
            fn new(name: &str) -> Self {
                let root = std::env::temp_dir()
                    .join(format!("colibri-exec-{}-{name}", std::process::id()))
                    .join("José Pérez");
                let _ = std::fs::remove_dir_all(&root);
                std::fs::create_dir_all(&root).expect("crear perfil de prueba");
                let paths = InstallPaths::new(root.join("Local"), root.join("Roaming"));
                let layout = Layout::sandbox(&format!("exec-{name}"));
                Self {
                    root,
                    context: InstallContext {
                        paths,
                        layout,
                        notify_shell: false,
                    },
                    hkcu_root: format!(r"Software\ColibriIMG-test\exec-{name}"),
                }
            }

            fn fake_exe(&self) -> PathBuf {
                let dir = self.root.join("Descargas con espacios");
                std::fs::create_dir_all(&dir).expect("crear Descargas");
                let exe = dir.join("ColibriIMG.exe");
                std::fs::write(&exe, b"MZ-falso").expect("crear exe falso");
                exe
            }
        }

        impl Drop for Fixture {
            fn drop(&mut self) {
                use winreg::RegKey;
                use winreg::enums::HKEY_CURRENT_USER;
                let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.hkcu_root);
                let _ =
                    RegKey::predef(HKEY_CURRENT_USER).delete_subkey(r"Software\ColibriIMG-test");
                if let Some(parent) = self.root.parent() {
                    let _ = std::fs::remove_dir_all(parent);
                }
            }
        }

        #[test]
        fn install_copies_exe_registers_shortcut_and_marker() {
            let fx = Fixture::new("install");
            let source = fx.fake_exe();
            let report = install(&fx.context, &source).expect("instalar");

            let target = fx.context.paths.installed_exe();
            assert_eq!(report.exe, target);
            assert!(report.copied);
            assert_eq!(std::fs::read(&target).expect("leer copia"), b"MZ-falso");
            assert!(fx.context.paths.shortcut_path().is_file());
            let marker = read_marker(&fx.context.paths).expect("marcador");
            assert_eq!(marker.version, env!("CARGO_PKG_VERSION"));
            assert_eq!(PathBuf::from(marker.exe), target);
            assert!(
                shell_integration::detect_in(&fx.context.layout, &target).expect("detectar")
                    == shell_integration::IntegrationState::Installed
            );
        }

        #[test]
        fn install_is_idempotent_and_does_not_copy_onto_itself() {
            let fx = Fixture::new("idem");
            let source = fx.fake_exe();
            install(&fx.context, &source).expect("primera vez");
            let again = install(&fx.context, &fx.context.paths.installed_exe()).expect("de nuevo");
            assert!(!again.copied);
            assert!(again.warnings.is_empty());
        }

        #[test]
        fn failed_copy_falls_back_to_source_with_warning() {
            let fx = Fixture::new("nocopy");
            let missing = fx.root.join("no-existe").join("ColibriIMG.exe");
            let report = install(&fx.context, &missing).expect("el registro debe seguir");
            assert!(!report.copied);
            assert_eq!(report.exe, missing);
            assert!(
                report
                    .warnings
                    .iter()
                    .any(|w| w.contains("No se pudo copiar"))
            );
        }

        #[test]
        fn install_clears_portable_choice() {
            let fx = Fixture::new("portable");
            mark_portable(&fx.context.paths).expect("marcar portable");
            install(&fx.context, &fx.fake_exe()).expect("instalar");
            assert!(!portable_chosen(&fx.context.paths));
        }

        #[test]
        fn uninstall_removes_ours_and_keeps_user_files() {
            let fx = Fixture::new("uninstall");
            let source = fx.fake_exe();
            let picture = fx.root.join("Mis imágenes").join("foto.png");
            std::fs::create_dir_all(picture.parent().expect("padre")).expect("crear carpeta");
            std::fs::write(&picture, b"png").expect("crear imagen");
            install(&fx.context, &source).expect("instalar");

            let report = uninstall(&fx.context, &source).expect("desinstalar");
            assert!(report.warnings.is_empty(), "{:?}", report.warnings);
            assert!(!fx.context.paths.installed_exe().exists());
            assert!(!fx.context.paths.install_dir().exists());
            assert!(!fx.context.paths.shortcut_path().exists());
            assert!(read_marker(&fx.context.paths).is_none());
            assert!(
                portable_chosen(&fx.context.paths),
                "no debe volver a molestar"
            );
            assert!(picture.is_file(), "las imágenes del usuario no se tocan");
            assert!(source.is_file(), "el ejecutable portable no se toca");
        }

        #[test]
        fn uninstall_keeps_foreign_files_in_install_dir() {
            let fx = Fixture::new("foreign");
            install(&fx.context, &fx.fake_exe()).expect("instalar");
            let foreign = fx.context.paths.install_dir().join("notas.txt");
            std::fs::write(&foreign, b"mio").expect("archivo ajeno");
            uninstall(&fx.context, &fx.fake_exe()).expect("desinstalar");
            assert!(foreign.is_file(), "nunca se borra contenido ajeno");
        }

        #[test]
        fn uninstall_without_install_is_not_an_error() {
            let fx = Fixture::new("nothing");
            let report = uninstall(&fx.context, &fx.fake_exe()).expect("desinstalar");
            assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        }

        #[test]
        fn cmd_safety_rejects_metacharacters() {
            assert!(is_cmd_safe(Path::new(r"C:\Users\José Pérez\a b\x.exe")));
            assert!(!is_cmd_safe(Path::new(r"C:\Users\100%\x.exe")));
            assert!(!is_cmd_safe(Path::new(r#"C:\a"b\x.exe"#)));
        }
    }
}

#[cfg(not(windows))]
mod other {
    use std::path::Path;

    use super::{InstallReport, UninstallReport};
    use crate::install::{InstallError, InstallPaths};

    /// Solo Windows: el contexto existe para que el resto compile.
    #[derive(Debug, Clone)]
    pub struct InstallContext {
        pub paths: InstallPaths,
    }

    impl InstallContext {
        pub fn live() -> Result<Self, InstallError> {
            Err(InstallError::Unsupported)
        }
    }

    pub fn install(_: &InstallContext, _: &Path) -> Result<InstallReport, InstallError> {
        Err(InstallError::Unsupported)
    }

    pub fn uninstall(_: &InstallContext, _: &Path) -> Result<UninstallReport, InstallError> {
        Err(InstallError::Unsupported)
    }

    pub fn launch(_: &Path, _: Option<&Path>) -> std::io::Result<()> {
        Err(std::io::Error::other("solo disponible en Windows"))
    }
}
