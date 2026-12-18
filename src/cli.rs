//! Argumentos de línea de comandos.
//!
//! * `ColibriIMG.exe [imagen]`: abre la aplicación (Windows pasa `"%1"` al abrir una imagen).
//! * `--safe`: abre con el motor por software (WARP), para equipos con drivers problemáticos.
//! * `--diagnostico` (o `--diagnose`): guarda un informe de arranque y lo muestra, y sale.
//! * `--install`: instala para el usuario actual (sin diálogo, sin administrador) y sale.
//! * `--uninstall`: quita lo que instaló Colibri IMG y sale.
//! * `--check-updates`: comprueba si hay actualizaciones y muestra el resultado, y sale.
//! * `--update`: comprueba, descarga y aplica la actualización disponible, y sale.

use std::ffi::OsString;
use std::path::PathBuf;

/// Lo que se pidió al arrancar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Abrir la aplicación, opcionalmente con una imagen.
    Open(Option<PathBuf>),
    /// Abrir con el motor por software (WARP), opcionalmente con una imagen.
    Safe(Option<PathBuf>),
    /// Instalar para el usuario y, si se indicó una imagen, abrirla con la copia instalada.
    Install(Option<PathBuf>),
    Uninstall,
    /// Escribir y mostrar un informe de diagnóstico, y salir.
    Diagnose,
    /// Comprobar actualizaciones y mostrar el resultado, y salir.
    CheckUpdates,
    /// Comprobar, descargar y aplicar la actualización disponible, y salir.
    Update,
}

/// Modo solicitado; el primero que aparece gana si se piden varios a la vez.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Install,
    Uninstall,
}

/// Interpreta los argumentos (sin el nombre del programa). Las opciones desconocidas que
/// empiezan por `--` se ignoran; el primer argumento restante es la imagen. La imagen se conserva
/// también con `--install`, para abrirla con la copia instalada al terminar.
pub fn parse<I>(args: I) -> Command
where
    I: IntoIterator<Item = OsString>,
{
    let mut image: Option<PathBuf> = None;
    let mut mode: Option<Mode> = None;
    let mut safe = false;
    let mut diagnose = false;
    let mut check_updates = false;
    let mut update = false;
    for arg in args {
        match arg.to_str() {
            Some(flag) if flag.eq_ignore_ascii_case("--install") => {
                mode.get_or_insert(Mode::Install);
            }
            Some(flag) if flag.eq_ignore_ascii_case("--uninstall") => {
                mode.get_or_insert(Mode::Uninstall);
            }
            Some(flag)
                if flag.eq_ignore_ascii_case("--safe") || flag.eq_ignore_ascii_case("--seguro") =>
            {
                safe = true;
            }
            Some(flag)
                if flag.eq_ignore_ascii_case("--diagnostico")
                    || flag.eq_ignore_ascii_case("--diagnose") =>
            {
                diagnose = true;
            }
            Some(flag)
                if flag.eq_ignore_ascii_case("--check-updates")
                    || flag.eq_ignore_ascii_case("--comprobar-actualizaciones") =>
            {
                check_updates = true;
            }
            Some(flag) if flag.eq_ignore_ascii_case("--update") => {
                update = true;
            }
            Some(flag) if flag.starts_with("--") => {}
            _ => {
                if image.is_none() {
                    image = Some(PathBuf::from(arg));
                }
            }
        }
    }
    if diagnose {
        return Command::Diagnose;
    }
    if check_updates {
        return Command::CheckUpdates;
    }
    if update {
        return Command::Update;
    }
    match mode {
        Some(Mode::Install) => Command::Install(image),
        Some(Mode::Uninstall) => Command::Uninstall,
        None if safe => Command::Safe(image),
        None => Command::Open(image),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Command {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn no_arguments_opens_empty_viewer() {
        assert_eq!(parse_strs(&[]), Command::Open(None));
    }

    #[test]
    fn single_argument_is_the_image_even_with_spaces_and_accents() {
        let path = r"C:\Users\José Pérez\Imágenes\foto de verano.jpg";
        assert_eq!(
            parse_strs(&[path]),
            Command::Open(Some(PathBuf::from(path)))
        );
    }

    #[test]
    fn install_and_uninstall_flags_are_recognised_case_insensitively() {
        assert_eq!(parse_strs(&["--install"]), Command::Install(None));
        assert_eq!(parse_strs(&["--UNINSTALL"]), Command::Uninstall);
    }

    #[test]
    fn install_keeps_the_image_to_open_afterwards() {
        let path = r"C:\Imágenes\foto de verano.jpg";
        assert_eq!(
            parse_strs(&["--install", path]),
            Command::Install(Some(PathBuf::from(path)))
        );
        assert_eq!(
            parse_strs(&[path, "--install"]),
            Command::Install(Some(PathBuf::from(path)))
        );
    }

    #[test]
    fn first_mode_flag_wins_when_both_are_given() {
        assert_eq!(
            parse_strs(&["--uninstall", "--install"]),
            Command::Uninstall
        );
        assert_eq!(
            parse_strs(&["--install", "--uninstall", "a.png"]),
            Command::Install(Some(PathBuf::from("a.png")))
        );
    }

    #[test]
    fn unknown_double_dash_options_are_ignored() {
        assert_eq!(
            parse_strs(&["--raro", "a.png"]),
            Command::Open(Some(PathBuf::from("a.png")))
        );
    }

    #[test]
    fn safe_flag_opens_with_software_renderer_and_keeps_image() {
        let path = r"C:\Imágenes\foto.jpg";
        assert_eq!(
            parse_strs(&["--safe", path]),
            Command::Safe(Some(PathBuf::from(path)))
        );
        assert_eq!(parse_strs(&["--SEGURO"]), Command::Safe(None));
    }

    #[test]
    fn diagnose_flag_wins_over_other_options() {
        assert_eq!(parse_strs(&["--diagnostico"]), Command::Diagnose);
        assert_eq!(parse_strs(&["--DIAGNOSE", "a.png"]), Command::Diagnose);
        assert_eq!(
            parse_strs(&["--install", "--diagnostico"]),
            Command::Diagnose
        );
    }

    #[test]
    fn install_and_uninstall_still_win_over_safe() {
        assert_eq!(parse_strs(&["--safe", "--install"]), Command::Install(None));
        assert_eq!(parse_strs(&["--safe", "--uninstall"]), Command::Uninstall);
    }

    #[test]
    fn only_the_first_image_is_used() {
        assert_eq!(
            parse_strs(&["a.png", "b.png"]),
            Command::Open(Some(PathBuf::from("a.png")))
        );
    }

    #[test]
    fn check_updates_flag_is_recognised() {
        assert_eq!(parse_strs(&["--check-updates"]), Command::CheckUpdates);
        assert_eq!(
            parse_strs(&["--CHECK-UPDATES", "a.png"]),
            Command::CheckUpdates
        );
        assert_eq!(
            parse_strs(&["--comprobar-actualizaciones"]),
            Command::CheckUpdates
        );
    }

    #[test]
    fn update_flag_is_recognised() {
        assert_eq!(parse_strs(&["--update"]), Command::Update);
        assert_eq!(parse_strs(&["--UPDATE"]), Command::Update);
    }
}
