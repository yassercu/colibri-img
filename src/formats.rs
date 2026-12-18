//! Catálogo único de formatos de imagen: extensión, etiqueta visible, decodificador y si se puede
//! exportar. El resto de módulos (navegación, diálogos, integración con Windows, carga y
//! exportación) derivan sus listas de aquí para no duplicar extensiones.

use std::path::Path;
use std::sync::LazyLock;

use image::ImageFormat;

/// Motor que decodifica un formato.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoder {
    /// Decodificador de la crate `image` (con ruta rápida propia para JPEG).
    Image,
    /// JPEG XL con `jxl-oxide`.
    Jxl,
    /// SVG/SVGZ rasterizado con `resvg`/`usvg`.
    Svg,
    /// Documento de Photoshop con la crate `psd`.
    Psd,
    /// RAW de cámara con `rawloader` (u otra estrategia de respaldo).
    Raw,
    /// AVIF con el decodificador puro de Rust `oxideav-avif`.
    Avif,
    /// Metarchivo WMF/EMF: se convierte a SVG con `metafile` y se rasteriza con `resvg`.
    Metafile,
    /// Solo Windows Imaging Component (códec del sistema).
    Wic,
}

/// Descripción de un formato admitido.
#[derive(Debug, Clone, Copy)]
pub struct FormatSpec {
    /// Nombre legible que se muestra en la interfaz y en Propiedades.
    pub label: &'static str,
    /// Extensiones en minúsculas y sin punto.
    pub extensions: &'static [&'static str],
    /// Cómo se decodifica.
    pub decoder: Decoder,
    /// ¿Se puede guardar/exportar realmente en este formato?
    pub writable: bool,
}

/// Fuente única de verdad de los formatos que Colibri IMG puede abrir.
pub const FORMATS: &[FormatSpec] = &[
    FormatSpec {
        label: "PNG",
        extensions: &["png"],
        decoder: Decoder::Image,
        writable: true,
    },
    FormatSpec {
        label: "JPEG",
        extensions: &["jpg", "jpeg", "jfif"],
        decoder: Decoder::Image,
        writable: true,
    },
    FormatSpec {
        label: "WebP",
        extensions: &["webp"],
        decoder: Decoder::Image,
        writable: true,
    },
    FormatSpec {
        label: "BMP",
        extensions: &["bmp"],
        decoder: Decoder::Image,
        writable: true,
    },
    FormatSpec {
        label: "GIF",
        extensions: &["gif"],
        decoder: Decoder::Image,
        writable: false,
    },
    FormatSpec {
        label: "TIFF",
        extensions: &["tif", "tiff"],
        decoder: Decoder::Image,
        writable: true,
    },
    FormatSpec {
        label: "ICO",
        extensions: &["ico"],
        decoder: Decoder::Image,
        writable: false,
    },
    FormatSpec {
        label: "TGA",
        extensions: &["tga"],
        decoder: Decoder::Image,
        writable: true,
    },
    FormatSpec {
        label: "PNM",
        extensions: &["pnm", "pbm", "pgm", "ppm", "pam"],
        decoder: Decoder::Image,
        writable: true,
    },
    FormatSpec {
        label: "QOI",
        extensions: &["qoi"],
        decoder: Decoder::Image,
        writable: true,
    },
    FormatSpec {
        label: "Farbfeld",
        extensions: &["ff", "farbfeld"],
        decoder: Decoder::Image,
        writable: false,
    },
    FormatSpec {
        label: "HDR",
        extensions: &["hdr"],
        decoder: Decoder::Image,
        writable: false,
    },
    FormatSpec {
        label: "OpenEXR",
        extensions: &["exr"],
        decoder: Decoder::Image,
        writable: false,
    },
    FormatSpec {
        label: "DDS",
        extensions: &["dds"],
        decoder: Decoder::Image,
        writable: false,
    },
    FormatSpec {
        label: "JPEG XL",
        extensions: &["jxl"],
        decoder: Decoder::Jxl,
        writable: false,
    },
    FormatSpec {
        label: "SVG",
        extensions: &["svg", "svgz"],
        decoder: Decoder::Svg,
        writable: false,
    },
    FormatSpec {
        label: "PSD",
        extensions: &["psd"],
        decoder: Decoder::Psd,
        writable: false,
    },
    FormatSpec {
        label: "RAW",
        extensions: &[
            "dng", "cr2", "cr3", "nef", "arw", "orf", "rw2", "raf", "pef", "srw",
        ],
        decoder: Decoder::Raw,
        writable: false,
    },
    FormatSpec {
        label: "AVIF",
        extensions: &["avif"],
        decoder: Decoder::Avif,
        writable: false,
    },
    FormatSpec {
        label: "HEIC",
        extensions: &["heic", "heif"],
        decoder: Decoder::Wic,
        writable: false,
    },
    FormatSpec {
        label: "JPEG XR",
        extensions: &["jxr", "wdp", "hdp"],
        decoder: Decoder::Wic,
        writable: false,
    },
    FormatSpec {
        label: "WMF",
        extensions: &["wmf"],
        decoder: Decoder::Metafile,
        writable: false,
    },
    FormatSpec {
        label: "EMF",
        extensions: &["emf"],
        decoder: Decoder::Metafile,
        writable: false,
    },
    FormatSpec {
        label: "CUR",
        extensions: &["cur"],
        decoder: Decoder::Wic,
        writable: false,
    },
];

/// Todas las extensiones admitidas (minúsculas, sin punto), en el orden de [`FORMATS`].
pub static SUPPORTED_EXTENSIONS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    FORMATS
        .iter()
        .flat_map(|format| format.extensions.iter().copied())
        .collect()
});

/// Extension normalizada (minúsculas, sin punto) de una extensión o nombre de archivo.
pub fn normalize_extension(extension: &str) -> String {
    extension
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase()
}

/// Extensión normalizada de una ruta, si la tiene.
pub fn extension_of(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(normalize_extension)
        .filter(|ext| !ext.is_empty())
}

/// Formato correspondiente a una extensión (con o sin punto, sin distinguir mayúsculas).
pub fn spec_for_extension(extension: &str) -> Option<&'static FormatSpec> {
    let wanted = normalize_extension(extension);
    FORMATS
        .iter()
        .find(|format| format.extensions.contains(&wanted.as_str()))
}

/// Formato correspondiente a la extensión de una ruta.
pub fn spec_for_path(path: &Path) -> Option<&'static FormatSpec> {
    extension_of(path).and_then(|ext| spec_for_extension(&ext))
}

/// ¿La extensión (con o sin punto) está admitida?
pub fn is_supported_extension(extension: &str) -> bool {
    spec_for_extension(extension).is_some()
}

/// ¿La ruta tiene una extensión de imagen admitida?
pub fn is_supported_path(path: &Path) -> bool {
    spec_for_path(path).is_some()
}

/// Etiqueta visible de una extensión; «Desconocido» si no está en el catálogo.
pub fn label_for_extension(extension: &str) -> String {
    spec_for_extension(extension)
        .map_or_else(|| "Desconocido".to_owned(), |spec| spec.label.to_owned())
}

/// Etiqueta visible según la extensión de la ruta; «Desconocido» si no está en el catálogo.
pub fn label_for_path(path: &Path) -> String {
    spec_for_path(path).map_or_else(|| "Desconocido".to_owned(), |spec| spec.label.to_owned())
}

/// Etiqueta visible de un formato detectado por contenido.
pub fn label_for_image_format(format: ImageFormat) -> &'static str {
    FORMATS
        .iter()
        .find(|spec| image_format_matches(spec, format))
        .map_or("Desconocido", |spec| spec.label)
}

fn image_format_matches(spec: &FormatSpec, format: ImageFormat) -> bool {
    spec.decoder == Decoder::Image
        && spec
            .extensions
            .iter()
            .any(|ext| image_format_hint(ext) == Some(format))
}

/// Formato de `image` que corresponde a una extensión, incluidas las que `image` no reconoce por
/// nombre (p. ej. `farbfeld`).
pub fn image_format_hint(extension: &str) -> Option<ImageFormat> {
    match normalize_extension(extension).as_str() {
        "farbfeld" => Some(ImageFormat::Farbfeld),
        "jfif" => Some(ImageFormat::Jpeg),
        other => ImageFormat::from_extension(other),
    }
}

/// Resumen corto de formatos para pistas de la interfaz.
pub fn short_hint() -> &'static str {
    "PNG, JPG, WebP, GIF, TIFF, SVG, PSD, RAW, AVIF, HEIC, JXL y muchos más"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_are_unique_lowercase_and_without_dot() {
        let mut seen = std::collections::HashSet::new();
        for format in FORMATS {
            assert!(
                !format.extensions.is_empty(),
                "{} sin extensiones",
                format.label
            );
            for extension in format.extensions {
                assert_eq!(*extension, extension.to_ascii_lowercase(), "{extension}");
                assert!(!extension.starts_with('.'), "{extension}");
                assert!(seen.insert(*extension), "extensión duplicada: {extension}");
            }
        }
    }

    #[test]
    fn every_format_is_resolvable_by_its_extensions() {
        for format in FORMATS {
            for extension in format.extensions {
                let spec = spec_for_extension(extension).expect("formato resoluble");
                assert_eq!(spec.label, format.label);
                assert!(is_supported_extension(&format!(
                    ".{}",
                    extension.to_ascii_uppercase()
                )));
                assert!(is_supported_path(Path::new(&format!(
                    "foto.{}",
                    extension.to_ascii_uppercase()
                ))));
                assert_eq!(label_for_extension(extension), format.label);
            }
        }
    }

    #[test]
    fn unknown_extension_is_not_supported() {
        assert!(!is_supported_extension("txt"));
        assert!(!is_supported_path(Path::new("notas.txt")));
        assert_eq!(label_for_path(Path::new("notas.txt")), "Desconocido");
        assert_eq!(label_for_path(Path::new("README")), "Desconocido");
    }

    #[test]
    fn extension_lists_have_the_expected_aliases() {
        assert_eq!(label_for_path(Path::new("a.JPG")), "JPEG");
        assert_eq!(label_for_path(Path::new("a.tif")), "TIFF");
        assert_eq!(label_for_path(Path::new("a.farbfeld")), "Farbfeld");
        assert_eq!(label_for_path(Path::new("a.svgz")), "SVG");
        assert!(SUPPORTED_EXTENSIONS.contains(&"cr3"));
        assert!(SUPPORTED_EXTENSIONS.contains(&"heic"));
    }
}
