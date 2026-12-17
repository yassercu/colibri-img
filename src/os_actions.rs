//! Acciones con el sistema operativo: «Abrir con…» y «Mostrar en el Explorador».

use std::path::Path;

use crate::error::{AppError, AppResult, file_label};

/// Argumento de `explorer.exe` que selecciona el archivo en su carpeta.
pub fn explorer_select_arg(path: &Path) -> String {
    format!("/select,\"{}\"", path.display())
}

fn ensure_exists(path: &Path) -> AppResult<()> {
    if path.exists() {
        Ok(())
    } else {
        Err(AppError::Message(format!(
            "«{}» ya no existe en el disco. Comprueba que no se haya movido o borrado.",
            file_label(path)
        )))
    }
}

/// Abre el Explorador de Windows con el archivo seleccionado.
#[cfg(windows)]
pub fn show_in_explorer(path: &Path) -> AppResult<()> {
    use std::os::windows::process::CommandExt;
    ensure_exists(path)?;
    std::process::Command::new("explorer.exe")
        .raw_arg(explorer_select_arg(path))
        .spawn()
        .map(drop)
        .map_err(|error| {
            AppError::Message(format!(
                "No se pudo abrir el Explorador de Windows: {error}."
            ))
        })
}

/// Muestra el selector «Abrir con…» de Windows para el archivo.
#[cfg(windows)]
pub fn open_with_dialog(path: &Path) -> AppResult<()> {
    ensure_exists(path)?;
    std::process::Command::new("rundll32.exe")
        .arg("shell32.dll,OpenAs_RunDLL")
        .arg(path)
        .spawn()
        .map(drop)
        .map_err(|error| {
            AppError::Message(format!(
                "No se pudo abrir el selector «Abrir con…»: {error}."
            ))
        })
}

#[cfg(not(windows))]
pub fn show_in_explorer(path: &Path) -> AppResult<()> {
    ensure_exists(path)?;
    Err(AppError::Message(
        "Mostrar en el Explorador solo está disponible en Windows.".to_owned(),
    ))
}

#[cfg(not(windows))]
pub fn open_with_dialog(path: &Path) -> AppResult<()> {
    ensure_exists(path)?;
    Err(AppError::Message(
        "«Abrir con…» solo está disponible en Windows.".to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn explorer_argument_quotes_the_path() {
        let path = PathBuf::from(r"C:\Mis fotos\a b.png");
        assert_eq!(
            explorer_select_arg(&path),
            r#"/select,"C:\Mis fotos\a b.png""#
        );
    }

    #[test]
    fn missing_file_reports_an_actionable_error() {
        let error = ensure_exists(Path::new(r"Z:\no\existe.png")).unwrap_err();
        assert!(error.to_string().contains("existe.png"));
    }
}
