//! Errores de la aplicación, con mensajes en español orientados a la acción.

use std::path::{Path, PathBuf};

use thiserror::Error;

/// Error mostrado al usuario (normalmente en un toast).
#[derive(Debug, Error)]
pub enum AppError {
    #[error("No se pudo leer «{}»: {source}. Comprueba que el archivo existe y que tienes permiso.", file_label(.path))]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("No se pudo abrir «{}»: {source}. El archivo puede estar dañado o tener un formato no admitido.", file_label(.path))]
    Decode {
        path: PathBuf,
        #[source]
        source: image::ImageError,
    },
    #[error("No se pudo abrir «{}»: {message}", file_label(.path))]
    DecodeFormat { path: PathBuf, message: String },
    #[error("No se pudo guardar «{}»: {source}. Prueba con otra carpeta o formato.", file_label(.path))]
    Encode {
        path: PathBuf,
        #[source]
        source: image::ImageError,
    },
    #[error(
        "No se pudo acceder al portapapeles: {0}. Cierra otras aplicaciones que lo usen e inténtalo de nuevo."
    )]
    Clipboard(String),
    #[error("{0}")]
    Message(String),
}

/// Nombre corto del archivo para los mensajes.
pub fn file_label(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

pub type AppResult<T> = Result<T, AppError>;
