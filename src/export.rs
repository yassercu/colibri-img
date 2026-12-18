//! Codificación y guardado en los formatos de exportación.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use image::codecs::bmp::BmpEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::qoi::QoiEncoder;
use image::codecs::tga::TgaEncoder;
use image::codecs::tiff::TiffEncoder;
use image::codecs::webp::WebPEncoder;
use image::{ExtendedColorType, ImageEncoder, ImageError, RgbImage, RgbaImage};

use crate::error::{AppError, AppResult};

pub const DEFAULT_JPEG_QUALITY: u8 = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportFormat {
    #[default]
    Png,
    Jpeg,
    WebP,
    Bmp,
    Tiff,
    Qoi,
    Tga,
    Pnm,
}

impl ExportFormat {
    pub const ALL: [Self; 8] = [
        Self::Png,
        Self::Jpeg,
        Self::WebP,
        Self::Bmp,
        Self::Tiff,
        Self::Qoi,
        Self::Tga,
        Self::Pnm,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPG",
            Self::WebP => "WebP",
            Self::Bmp => "BMP",
            Self::Tiff => "TIFF",
            Self::Qoi => "QOI",
            Self::Tga => "TGA",
            Self::Pnm => "PPM",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::WebP => "webp",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Qoi => "qoi",
            Self::Tga => "tga",
            Self::Pnm => "ppm",
        }
    }

    /// Extensiones que se reconocen como este formato.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Png => &["png"],
            Self::Jpeg => &["jpg", "jpeg"],
            Self::WebP => &["webp"],
            Self::Bmp => &["bmp"],
            Self::Tiff => &["tiff", "tif"],
            Self::Qoi => &["qoi"],
            Self::Tga => &["tga"],
            Self::Pnm => &["ppm", "pnm"],
        }
    }

    pub fn from_extension(extension: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|format| {
            format
                .extensions()
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
        })
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        path.extension()
            .and_then(|ext| ext.to_str())
            .and_then(Self::from_extension)
    }

    pub fn supports_quality(self) -> bool {
        self == Self::Jpeg
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportOptions {
    pub format: ExportFormat,
    pub jpeg_quality: u8,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: ExportFormat::Png,
            jpeg_quality: DEFAULT_JPEG_QUALITY,
        }
    }
}

/// Ruta con la extensión del formato dado (mismo nombre y carpeta).
pub fn with_format_extension(path: &Path, format: ExportFormat) -> PathBuf {
    path.with_extension(format.extension())
}

/// Compone la imagen sobre fondo blanco (JPEG no admite transparencia).
pub fn flatten_on_white(image: &RgbaImage) -> RgbImage {
    let mut out = RgbImage::new(image.width(), image.height());
    for (dst, src) in out.pixels_mut().zip(image.pixels()) {
        let alpha = u32::from(src[3]);
        let mix = |channel: u8| -> u8 {
            ((u32::from(channel) * alpha + 255 * (255 - alpha) + 127) / 255) as u8
        };
        *dst = image::Rgb([mix(src[0]), mix(src[1]), mix(src[2])]);
    }
    out
}

fn encode_into<W: Write + std::io::Seek>(
    writer: &mut W,
    image: &RgbaImage,
    options: &ExportOptions,
) -> Result<(), ImageError> {
    let (width, height) = image.dimensions();
    match options.format {
        ExportFormat::Png => PngEncoder::new(writer).write_image(
            image.as_raw(),
            width,
            height,
            ExtendedColorType::Rgba8,
        ),
        ExportFormat::Jpeg => {
            let rgb = flatten_on_white(image);
            JpegEncoder::new_with_quality(writer, options.jpeg_quality.clamp(1, 100)).write_image(
                rgb.as_raw(),
                width,
                height,
                ExtendedColorType::Rgb8,
            )
        }
        ExportFormat::WebP => WebPEncoder::new_lossless(writer).write_image(
            image.as_raw(),
            width,
            height,
            ExtendedColorType::Rgba8,
        ),
        ExportFormat::Bmp => BmpEncoder::new(writer).write_image(
            image.as_raw(),
            width,
            height,
            ExtendedColorType::Rgba8,
        ),
        ExportFormat::Tiff => TiffEncoder::new(writer).write_image(
            image.as_raw(),
            width,
            height,
            ExtendedColorType::Rgba8,
        ),
        ExportFormat::Qoi => QoiEncoder::new(writer).write_image(
            image.as_raw(),
            width,
            height,
            ExtendedColorType::Rgba8,
        ),
        ExportFormat::Tga => TgaEncoder::new(writer).write_image(
            image.as_raw(),
            width,
            height,
            ExtendedColorType::Rgba8,
        ),
        ExportFormat::Pnm => {
            // PPM binario (P6) sin canal alfa: se compone sobre blanco igual que el JPEG.
            let rgb = flatten_on_white(image);
            let header = format!("P6\n{width} {height}\n255\n");
            writer
                .write_all(header.as_bytes())
                .map_err(ImageError::IoError)?;
            writer.write_all(rgb.as_raw()).map_err(ImageError::IoError)
        }
    }
}

/// Guarda la imagen en `path` de forma atómica (archivo temporal + renombrado).
/// Devuelve el tamaño del archivo resultante en bytes.
pub fn save_image(image: &RgbaImage, path: &Path, options: &ExportOptions) -> AppResult<u64> {
    let encode_err = |source: ImageError| AppError::Encode {
        path: path.to_path_buf(),
        source,
    };
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp_path = path.with_file_name(format!(".{file_name}.colibri-tmp"));

    let write = || -> Result<(), ImageError> {
        let file = File::create(&temp_path).map_err(ImageError::IoError)?;
        let mut writer = BufWriter::new(file);
        encode_into(&mut writer, image, options)?;
        writer.flush().map_err(ImageError::IoError)?;
        Ok(())
    };
    if let Err(source) = write() {
        // El borrado del temporal es solo limpieza; el error útil es el de escritura.
        let _ = fs::remove_file(&temp_path);
        return Err(encode_err(source));
    }
    if let Err(source) = fs::rename(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(encode_err(ImageError::IoError(source)));
    }
    fs::metadata(path)
        .map(|meta| meta.len())
        .map_err(|source| AppError::Io {
            path: path.to_path_buf(),
            source,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("colibri-img-tests-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("crear carpeta temporal de pruebas");
        dir.join(name)
    }

    fn sample() -> RgbaImage {
        RgbaImage::from_fn(8, 6, |x, y| {
            Rgba([(x * 30) as u8, (y * 40) as u8, 100, 255])
        })
    }

    #[test]
    fn format_is_detected_from_extension_case_insensitively() {
        assert_eq!(
            ExportFormat::from_extension("JPEG"),
            Some(ExportFormat::Jpeg)
        );
    }

    #[test]
    fn unknown_extension_has_no_format() {
        assert_eq!(ExportFormat::from_extension("gif"), None);
    }

    #[test]
    fn with_format_extension_replaces_extension() {
        assert_eq!(
            with_format_extension(Path::new("a/b/foto.png"), ExportFormat::Jpeg),
            PathBuf::from("a/b/foto.jpg")
        );
    }

    #[test]
    fn only_jpeg_supports_quality() {
        let with_quality: Vec<_> = ExportFormat::ALL
            .iter()
            .filter(|f| f.supports_quality())
            .collect();
        assert_eq!(with_quality, vec![&ExportFormat::Jpeg]);
    }

    #[test]
    fn png_round_trip_is_lossless() {
        let path = temp_file("roundtrip.png");
        let options = ExportOptions::default();
        save_image(&sample(), &path, &options).expect("guardar png");
        let loaded = image::open(&path).expect("leer png").to_rgba8();
        let _ = fs::remove_file(&path);
        assert_eq!(loaded, sample());
    }

    #[test]
    fn every_format_writes_a_readable_file() {
        for format in ExportFormat::ALL {
            let path = temp_file(&format!("all.{}", format.extension()));
            let options = ExportOptions {
                format,
                jpeg_quality: 80,
            };
            save_image(&sample(), &path, &options).expect("guardar");
            let loaded = image::open(&path);
            let _ = fs::remove_file(&path);
            assert!(loaded.is_ok(), "formato {format:?} ilegible");
        }
    }

    #[test]
    fn save_returns_file_size() {
        let path = temp_file("size.bmp");
        let options = ExportOptions {
            format: ExportFormat::Bmp,
            jpeg_quality: 90,
        };
        let size = save_image(&sample(), &path, &options).expect("guardar bmp");
        let on_disk = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let _ = fs::remove_file(&path);
        assert_eq!(size, on_disk);
    }

    #[test]
    fn save_leaves_no_temporary_file_behind() {
        let path = temp_file("clean.png");
        save_image(&sample(), &path, &ExportOptions::default()).expect("guardar");
        let temp = path.with_file_name(".clean.png.colibri-tmp");
        let _ = fs::remove_file(&path);
        assert!(!temp.exists());
    }

    #[test]
    fn save_into_missing_folder_reports_error() {
        let path = std::env::temp_dir()
            .join("colibri-no-existe-xyz")
            .join("a.png");
        assert!(save_image(&sample(), &path, &ExportOptions::default()).is_err());
    }

    #[test]
    fn transparent_pixels_become_white_for_jpeg() {
        let transparent = RgbaImage::from_pixel(2, 2, Rgba([0, 0, 0, 0]));
        assert_eq!(
            flatten_on_white(&transparent).get_pixel(0, 0),
            &image::Rgb([255, 255, 255])
        );
    }
}
