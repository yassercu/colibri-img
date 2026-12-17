//! Decodificación JPEG directa con `zune-jpeg`: RGBA sin pasos intermedios y con IDCT reducida.
//!
//! La IDCT reducida (`n/8`) produce una imagen más pequeña sin decodificar los píxeles completos,
//! lo que hace que una vista previa de 24 MP salga en una fracción del tiempo de la decodificación
//! entera. Cualquier error (CMYK, escala de grises, archivo raro) lo resuelve el llamante con la
//! ruta general de `image`.

use image::RgbaImage;
use image::metadata::Orientation;
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::{DecoderOptions, JpegScale};
use zune_jpeg::JpegDecoder;

/// ¿Empieza el archivo con la firma de un JPEG (`FF D8 FF`)?
pub fn is_jpeg(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xD8, 0xFF])
}

/// Datos de la cabecera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JpegHeader {
    pub width: u32,
    pub height: u32,
    pub orientation: Orientation,
}

/// Lee dimensiones y orientación sin decodificar píxeles. Solo acepta YCbCr/RGB de 3 componentes.
pub fn read_header(bytes: &[u8]) -> Result<JpegHeader, String> {
    let mut decoder = JpegDecoder::new(ZCursor::new(bytes));
    decoder
        .decode_headers()
        .map_err(|error| format!("cabecera JPEG no válida: {error:?}"))?;
    let info = decoder
        .info()
        .ok_or_else(|| "cabecera JPEG sin información".to_owned())?;
    if info.components != 3 {
        return Err(format!(
            "JPEG de {} componentes: se usa la ruta general",
            info.components
        ));
    }
    let orientation = decoder
        .exif()
        .and_then(|exif| Orientation::from_exif_chunk(exif))
        .unwrap_or(Orientation::NoTransforms);
    Ok(JpegHeader {
        width: u32::from(info.width),
        height: u32::from(info.height),
        orientation,
    })
}

/// Decodifica a RGBA8, opcionalmente con IDCT reducida. No aplica la orientación.
pub fn decode_rgba(bytes: &[u8], scale: Option<JpegScale>) -> Result<RgbaImage, String> {
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .jpeg_set_scale(scale);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let pixels = decoder
        .decode()
        .map_err(|error| format!("error al decodificar el JPEG: {error:?}"))?;
    let (width, height) = decoder
        .output_dimensions()
        .ok_or_else(|| "JPEG sin dimensiones de salida".to_owned())?;
    let (width, height) = (
        u32::try_from(width).map_err(|error| error.to_string())?,
        u32::try_from(height).map_err(|error| error.to_string())?,
    );
    RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| "el búfer del JPEG no coincide con sus dimensiones".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::jpeg::JpegEncoder;
    use image::{ExtendedColorType, RgbImage};

    fn sample_jpeg(width: u32, height: u32) -> Vec<u8> {
        let image = RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8])
        });
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, 90)
            .encode(image.as_raw(), width, height, ExtendedColorType::Rgb8)
            .expect("codificar JPEG de prueba");
        bytes
    }

    #[test]
    fn recognizes_the_jpeg_signature() {
        assert!(is_jpeg(&sample_jpeg(8, 8)));
        assert!(!is_jpeg(b"\x89PNG\r\n"));
    }

    #[test]
    fn header_reports_size_without_orientation() {
        let header = read_header(&sample_jpeg(64, 48)).expect("cabecera");
        assert_eq!((header.width, header.height), (64, 48));
        assert_eq!(header.orientation, Orientation::NoTransforms);
    }

    #[test]
    fn full_decode_matches_the_header_size() {
        let image = decode_rgba(&sample_jpeg(64, 48), None).expect("decodificar");
        assert_eq!(image.dimensions(), (64, 48));
        assert_eq!(image.get_pixel(3, 3)[3], 255);
    }

    #[test]
    fn reduced_decode_returns_the_scaled_size() {
        let image =
            decode_rgba(&sample_jpeg(256, 128), Some(JpegScale::Quarter)).expect("reducida");
        assert_eq!(image.dimensions(), (64, 32));
    }

    #[test]
    fn garbage_is_an_error_not_a_panic() {
        assert!(read_header(b"\xFF\xD8\xFF\x00basura").is_err());
        assert!(decode_rgba(b"no es un jpeg", None).is_err());
    }
}
