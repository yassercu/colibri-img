//! Datos de un archivo de imagen para el diálogo de Propiedades.

use std::path::{Path, PathBuf};

use crate::error::file_label;
use crate::strings;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInfo {
    pub path: PathBuf,
    pub format: String,
    pub dimensions: Option<(u32, u32)>,
    pub bytes: Option<u64>,
}

/// Nombre legible del formato según la extensión.
pub fn format_from_extension(path: &Path) -> String {
    let extension = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "jpg" | "jpeg" => "JPEG".to_owned(),
        "tif" | "tiff" => "TIFF".to_owned(),
        "" => "Desconocido".to_owned(),
        other => other.to_uppercase(),
    }
}

impl FileInfo {
    /// Lee tamaño y dimensiones del disco (solo la cabecera de la imagen).
    pub fn from_path(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            format: format_from_extension(path),
            dimensions: image::image_dimensions(path).ok(),
            bytes: std::fs::metadata(path).ok().map(|meta| meta.len()),
        }
    }

    /// Datos de la imagen abierta, sin volver a leer el disco.
    pub fn for_document(path: &Path, dimensions: (u32, u32), bytes: u64, format: &str) -> Self {
        Self {
            path: path.to_path_buf(),
            format: format.to_owned(),
            dimensions: Some(dimensions),
            bytes: Some(bytes),
        }
    }

    pub fn name(&self) -> String {
        file_label(&self.path)
    }

    /// Filas «etiqueta, valor» del diálogo.
    pub fn rows(&self) -> Vec<(&'static str, String)> {
        let unknown = || "No disponible".to_owned();
        vec![
            ("Nombre", self.name()),
            ("Formato", self.format.clone()),
            (
                "Dimensiones",
                self.dimensions
                    .map_or_else(unknown, |(w, h)| strings::dimensions(w, h)),
            ),
            (
                "Tamaño",
                self.bytes.map_or_else(unknown, strings::format_bytes),
            ),
            ("Ruta", self.path.display().to_string()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_maps_to_readable_format() {
        assert_eq!(format_from_extension(Path::new("a.JPG")), "JPEG");
        assert_eq!(format_from_extension(Path::new("a.tif")), "TIFF");
        assert_eq!(format_from_extension(Path::new("a.webp")), "WEBP");
        assert_eq!(format_from_extension(Path::new("a")), "Desconocido");
    }

    #[test]
    fn rows_describe_the_document() {
        let info = FileInfo::for_document(Path::new(r"C:\x\foto.png"), (800, 600), 2048, "PNG");
        let rows = info.rows();
        assert_eq!(rows[0], ("Nombre", "foto.png".to_owned()));
        assert!(rows.contains(&("Dimensiones", "800 × 600 px".to_owned())));
        assert!(rows.contains(&("Tamaño", "2 KB".to_owned())));
    }

    #[test]
    fn missing_file_shows_placeholders_instead_of_failing() {
        let info = FileInfo::from_path(Path::new(r"Z:\no\existe.png"));
        assert_eq!(info.dimensions, None);
        assert!(
            info.rows()
                .iter()
                .any(|(_, value)| value == "No disponible")
        );
    }
}
