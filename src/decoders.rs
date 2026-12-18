//! Decodificadores de formatos que no cubre la crate `image`: JPEG XL, SVG, PSD, AVIF puro en
//! Rust y RAW de cámara. Todos devuelven RGBA8 con alfa recto (sin premultiplicar) y errores en
//! español listos para mostrar al usuario.

use std::io::Cursor;
use std::sync::LazyLock;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, RgbaImage};
use resvg::usvg;

/// Límite de píxeles para decodificadores que reservan la imagen completa (150 Mpx ≈ 600 MB RGBA).
const MAX_EXTRA_PIXELS: u64 = 150_000_000;
/// Lado máximo al rasterizar un SVG.
const SVG_MAX_SIDE: f64 = 8192.0;
/// Presupuesto de píxeles al rasterizar un SVG (64 Mpx ≈ 256 MB RGBA).
const SVG_MAX_PIXELS: f64 = 64_000_000.0;
/// Tamaño por defecto cuando el SVG no declara dimensiones intrínsecas.
const SVG_DEFAULT_SIDE: f32 = 1024.0;

fn check_pixels(format: &str, width: u64, height: u64, limit: u64) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err(format!(
            "el archivo {format} no declara dimensiones válidas."
        ));
    }
    let pixels = width
        .checked_mul(height)
        .ok_or_else(|| format!("las dimensiones del {format} desbordan el cálculo de memoria."))?;
    if pixels > limit {
        return Err(format!(
            "la imagen {format} es demasiado grande ({width}×{height} px); se supera el límite de memoria permitido."
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// JPEG XL
// ---------------------------------------------------------------------------

/// Decodifica un JPEG XL (codestream directo o contenedor) con `jxl-oxide`.
pub fn decode_jxl(bytes: &[u8]) -> Result<RgbaImage, String> {
    let decoder = jxl_oxide::integration::JxlDecoder::new(Cursor::new(bytes))
        .map_err(|error| format!("JPEG XL no válido o dañado ({error})."))?;
    let (width, height) = decoder.dimensions();
    check_pixels(
        "JPEG XL",
        u64::from(width),
        u64::from(height),
        MAX_EXTRA_PIXELS,
    )?;
    let dynamic = DynamicImage::from_decoder(decoder)
        .map_err(|error| format!("no se pudo decodificar el JPEG XL ({error})."))?;
    Ok(dynamic.into_rgba8())
}

// ---------------------------------------------------------------------------
// SVG / SVGZ
// ---------------------------------------------------------------------------

static SVG_FONTS: LazyLock<usvg::FontdbResolver> = LazyLock::new(usvg::FontdbResolver::system);

/// Rasteriza un SVG (o SVGZ) conservando la transparencia. Usa el tamaño intrínseco y, si no lo
/// tiene, 1024 px de lado; limita el tamaño de salida para no agotar la memoria.
pub fn decode_svg(bytes: &[u8]) -> Result<RgbaImage, String> {
    let default_size = usvg::Size::from_wh(SVG_DEFAULT_SIDE, SVG_DEFAULT_SIDE)
        .ok_or_else(|| "no se pudo fijar el tamaño por defecto del SVG.".to_owned())?;
    let options = usvg::Options {
        default_size,
        ..usvg::Options::default()
    };
    let resolvers = usvg::Resolvers {
        font: &*SVG_FONTS,
        ..usvg::Resolvers::default()
    };
    let tree = usvg::Tree::from_data(bytes, &options, &resolvers)
        .map_err(|error| format!("SVG no válido o dañado ({error})."))?;
    let size = tree.size();
    let (width, height) = (f64::from(size.width()), f64::from(size.height()));
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err("el SVG no tiene unas dimensiones válidas.".to_owned());
    }
    let mut scale = 1.0_f64;
    let longest = width.max(height);
    if longest > SVG_MAX_SIDE {
        scale = SVG_MAX_SIDE / longest;
    }
    let pixels = (width * scale).ceil() * (height * scale).ceil();
    if pixels > SVG_MAX_PIXELS {
        scale *= (SVG_MAX_PIXELS / pixels).sqrt();
    }
    let out_w = ((width * scale).round() as u32).max(1);
    let out_h = ((height * scale).round() as u32).max(1);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(out_w, out_h)
        .ok_or_else(|| "no se pudo reservar la superficie del SVG.".to_owned())?;
    let transform = resvg::tiny_skia::Transform::from_scale(
        out_w as f32 / size.width(),
        out_h as f32 / size.height(),
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let mut data = pixmap.take();
    unpremultiply_rgba(&mut data);
    RgbaImage::from_raw(out_w, out_h, data)
        .ok_or_else(|| "los píxeles del SVG no coinciden con sus dimensiones.".to_owned())
}

/// Convierte un metarchivo WMF/EMF/EMF+ a SVG con `metafile` y lo rasteriza con el mismo motor
/// que los SVG (sin depender de GDI ni de codecs del sistema).
pub fn decode_metafile(bytes: &[u8]) -> Result<RgbaImage, String> {
    let rendered = metafile::to_svg(bytes, metafile::RenderOptions::default())
        .map_err(|error| format!("metarchivo WMF/EMF no válido o no soportado ({error})."))?;
    decode_svg(rendered.svg.as_bytes())
}

/// tiny-skia entrega alfa premultiplicado; Colibri IMG trabaja con alfa recto.
fn unpremultiply_rgba(data: &mut [u8]) {
    for pixel in data.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        if alpha == 0 {
            pixel[..3].fill(0);
        } else if alpha < 255 {
            for channel in &mut pixel[..3] {
                let value = (u16::from(*channel) * 255 + alpha / 2) / alpha;
                *channel = value.min(255) as u8;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// PSD
// ---------------------------------------------------------------------------

/// Decodifica un PSD 8/16 bits combinando sus capas visibles (o el compuesto si no hay capas).
pub fn decode_psd(bytes: &[u8]) -> Result<RgbaImage, String> {
    let psd = psd::Psd::from_bytes(bytes).map_err(|error| format!("PSD no válido ({error})."))?;
    let (width, height) = (psd.width(), psd.height());
    check_pixels("PSD", u64::from(width), u64::from(height), MAX_EXTRA_PIXELS)?;
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "las dimensiones del PSD desbordan el cálculo de memoria.".to_owned())?;
    let data = if psd.layers().is_empty() {
        psd.rgba()
    } else {
        psd.flatten_layers_rgba(&|_| true)
            .map_err(|error| format!("no se pudieron combinar las capas del PSD ({error})."))?
    };
    if data.len() != expected {
        return Err(format!(
            "el PSD declara {width}×{height} px pero devolvió {} bytes de píxeles.",
            data.len()
        ));
    }
    RgbaImage::from_raw(width, height, data)
        .ok_or_else(|| "los píxeles del PSD no coinciden con sus dimensiones.".to_owned())
}

// ---------------------------------------------------------------------------
// AVIF (puro Rust)
// ---------------------------------------------------------------------------

/// Decodifica un AVIF con `oxideav-avif` (AV1 puro en Rust, sin dav1d nativo).
pub fn decode_avif(bytes: &[u8]) -> Result<RgbaImage, String> {
    let info =
        oxideav_avif::info(bytes).map_err(|error| format!("AVIF no válido o dañado ({error})."))?;
    let (width, height) = (u64::from(info.width), u64::from(info.height));
    check_pixels("AVIF", width, height, MAX_EXTRA_PIXELS)?;
    let decoded = oxideav_avif::decode(bytes)
        .map_err(|error| format!("no se pudo decodificar el AVIF ({error})."))?;
    let (width, height) = (decoded.width(), decoded.height());
    let mut data = decoded
        .try_to_rgba8()
        .map_err(|error| format!("no se pudo convertir el AVIF a RGBA ({error})."))?;
    // oxideav-avif entrega alfa premultiplicado; Colibri IMG trabaja con alfa recto.
    unpremultiply_rgba(&mut data);
    RgbaImage::from_raw(width, height, data)
        .ok_or_else(|| "los píxeles del AVIF no coinciden con sus dimensiones.".to_owned())
}

// ---------------------------------------------------------------------------
// RAW de cámara
// ---------------------------------------------------------------------------

/// LUT lineal → sRGB (8 bits) para no llamar a `powf` por píxel.
static SRGB_LUT: LazyLock<[u8; 4096]> = LazyLock::new(|| {
    std::array::from_fn(|index| {
        let linear = index as f32 / 4095.0;
        let srgb = if linear <= 0.003_130_8 {
            12.92 * linear
        } else {
            1.055 * linear.powf(1.0 / 2.4) - 0.055
        };
        (srgb.clamp(0.0, 1.0) * 255.0).round() as u8
    })
});

fn to_srgb8(linear: f32) -> u8 {
    if !linear.is_finite() || linear <= 0.0 {
        return 0;
    }
    let index = (linear.min(1.0) * 4095.0) as usize;
    SRGB_LUT[index.min(4095)]
}

enum RawSamples<'a> {
    Integer(&'a [u16]),
    Float(&'a [f32]),
}

struct RawTone {
    black: [f32; 4],
    white: [f32; 4],
    gain: [f32; 4],
}

impl RawTone {
    fn new(raw: &rawloader::RawImage, samples: &RawSamples<'_>) -> Self {
        let mut gain = [1.0_f32; 4];
        let green = raw.wb_coeffs[1];
        if green.is_finite() && green > 0.0 {
            for channel in 0..3 {
                let value = raw.wb_coeffs[channel];
                if value.is_finite() && value > 0.0 {
                    gain[channel] = (value / green).clamp(0.1, 8.0);
                }
            }
        }
        let mut black = [0.0_f32; 4];
        let mut white = [65535.0_f32; 4];
        for channel in 0..4 {
            black[channel] = f32::from(raw.blacklevels[channel]);
            if raw.whitelevels[channel] > raw.blacklevels[channel] {
                white[channel] = f32::from(raw.whitelevels[channel]);
            }
        }
        if matches!(samples, RawSamples::Float(_)) {
            // Algunos DNG en coma flotante ya vienen normalizados (0..1).
            let max = samples
                .max_abs()
                .filter(|value| value.is_finite())
                .unwrap_or(0.0);
            if max <= 2.0 {
                black = [0.0; 4];
                white = [1.0; 4];
            }
        }
        for channel in 0..4 {
            if !(white[channel] - black[channel]).is_finite()
                || white[channel] - black[channel] <= 0.0
            {
                white[channel] = black[channel] + 1.0;
            }
        }
        Self { black, white, gain }
    }

    fn normalized(&self, raw_value: f32, channel: usize) -> f32 {
        let channel = channel.min(3);
        let range = self.white[channel] - self.black[channel];
        let value = (raw_value - self.black[channel]) / range;
        let value = if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        value * self.gain[channel]
    }
}

impl RawSamples<'_> {
    fn get(&self, index: usize) -> f32 {
        match self {
            Self::Integer(data) => data.get(index).map_or(0.0, |value| f32::from(*value)),
            Self::Float(data) => data.get(index).copied().unwrap_or(0.0),
        }
    }

    fn max_abs(&self) -> Option<f32> {
        match self {
            Self::Integer(data) => data.iter().map(|value| f32::from(*value)).reduce(f32::max),
            Self::Float(data) => data
                .iter()
                .filter(|value| value.is_finite())
                .map(|value| value.abs())
                .reduce(f32::max),
        }
    }
}

fn raw_orientation(orientation: rawloader::Orientation) -> Orientation {
    match orientation {
        rawloader::Orientation::Normal | rawloader::Orientation::Unknown => {
            Orientation::NoTransforms
        }
        rawloader::Orientation::HorizontalFlip => Orientation::FlipHorizontal,
        rawloader::Orientation::Rotate180 => Orientation::Rotate180,
        rawloader::Orientation::VerticalFlip => Orientation::FlipVertical,
        rawloader::Orientation::Transpose => Orientation::Rotate90FlipH,
        rawloader::Orientation::Rotate90 => Orientation::Rotate90,
        rawloader::Orientation::Transverse => Orientation::Rotate270FlipH,
        rawloader::Orientation::Rotate270 => Orientation::Rotate270,
    }
}

/// Decodifica un RAW con `rawloader`, aplica niveles negro/blanco, balance de blancos, una
/// demosaificación bilineal sencilla y la orientación EXIF. Devuelve error si el RAW usa una
/// cámara/formato no soportado o es demasiado grande.
pub fn decode_raw(bytes: &[u8]) -> Result<RgbaImage, String> {
    let mut cursor = Cursor::new(bytes);
    let raw = rawloader::decode(&mut cursor)
        .map_err(|error| format!("RAW no reconocido o de cámara no soportada ({error})."))?;
    let [top, right, bottom, left] = raw.crops;
    let full_w = raw.width;
    let full_h = raw.height;
    if raw.cpp == 0 || raw.cpp > 4 {
        return Err(format!("el RAW declara {} componentes por píxel.", raw.cpp));
    }
    let full_pixels = full_w
        .checked_mul(full_h)
        .ok_or_else(|| "las dimensiones del RAW desbordan el cálculo de memoria.".to_owned())?;
    check_pixels("RAW", full_w as u64, full_h as u64, MAX_EXTRA_PIXELS)?;
    let expected = full_pixels
        .checked_mul(raw.cpp)
        .ok_or_else(|| "las dimensiones del RAW desbordan el cálculo de memoria.".to_owned())?;
    let actual = match &raw.data {
        rawloader::RawImageData::Integer(data) => data.len(),
        rawloader::RawImageData::Float(data) => data.len(),
    };
    if actual < expected {
        return Err("los datos del RAW están incompletos o dañados.".to_owned());
    }
    let out_w = full_w
        .checked_sub(left.saturating_add(right))
        .filter(|width| *width > 0)
        .ok_or_else(|| "el RAW tiene un recorte horizontal no válido.".to_owned())?;
    let out_h = full_h
        .checked_sub(top.saturating_add(bottom))
        .filter(|height| *height > 0)
        .ok_or_else(|| "el RAW tiene un recorte vertical no válido.".to_owned())?;
    let samples = match &raw.data {
        rawloader::RawImageData::Integer(data) => RawSamples::Integer(data),
        rawloader::RawImageData::Float(data) => RawSamples::Float(data),
    };
    let tone = RawTone::new(&raw, &samples);
    let mut out = vec![0_u8; out_w * out_h * 4];
    let cfa = &raw.cfa;
    let cpp = raw.cpp;
    for oy in 0..out_h {
        let fy = oy + top;
        for ox in 0..out_w {
            let fx = ox + left;
            let out_index = (oy * out_w + ox) * 4;
            if cpp >= 3 {
                // RAW lineal RGB (p. ej. algunos formatos no Bayer).
                let base = (fy * full_w + fx) * cpp;
                for channel in 0..3 {
                    out[out_index + channel] =
                        to_srgb8(tone.normalized(samples.get(base + channel), channel));
                }
                out[out_index + 3] = 255;
                continue;
            }
            let own = cfa.color_at(fy, fx).min(2);
            for channel in 0..3 {
                let value = if channel == own {
                    sample_at(&samples, &tone, full_w, full_h, fx, fy, cfa, 1, own)
                } else if raw.cpp == 1 {
                    let mut sum = 0.0_f32;
                    let mut count = 0_u32;
                    for dy in -1_i32..=1 {
                        for dx in -1_i32..=1 {
                            if dx == 0 && dy == 0 {
                                continue;
                            }
                            if let Some((nx, ny)) = neighbor(fx, fy, full_w, full_h, dx, dy)
                                && cfa.color_at(ny, nx).min(2) == channel
                            {
                                sum += sample_at(
                                    &samples, &tone, full_w, full_h, nx, ny, cfa, 1, channel,
                                );
                                count += 1;
                            }
                        }
                    }
                    if count == 0 {
                        // Sin vecinos de ese color en el radio 1: se usa el propio píxel.
                        sample_at(&samples, &tone, full_w, full_h, fx, fy, cfa, 1, own)
                    } else {
                        sum / count as f32
                    }
                } else {
                    sample_at(&samples, &tone, full_w, full_h, fx, fy, cfa, 1, own)
                };
                out[out_index + channel] = to_srgb8(value);
            }
            out[out_index + 3] = 255;
        }
    }
    let image = RgbaImage::from_raw(out_w as u32, out_h as u32, out)
        .ok_or_else(|| "los píxeles del RAW no coinciden con sus dimensiones.".to_owned())?;
    let orientation = raw_orientation(raw.orientation);
    if orientation == Orientation::NoTransforms {
        Ok(image)
    } else {
        let mut dynamic = DynamicImage::ImageRgba8(image);
        dynamic.apply_orientation(orientation);
        Ok(dynamic.into_rgba8())
    }
}

#[allow(clippy::too_many_arguments)]
fn sample_at(
    samples: &RawSamples<'_>,
    tone: &RawTone,
    full_w: usize,
    _full_h: usize,
    x: usize,
    y: usize,
    cfa: &rawloader::CFA,
    cpp: usize,
    channel: usize,
) -> f32 {
    let index = (y * full_w + x) * cpp;
    let raw_channel = if cpp >= 3 {
        channel
    } else {
        cfa.color_at(y, x).min(3)
    };
    tone.normalized(samples.get(index), raw_channel)
}

fn neighbor(
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    dx: i32,
    dy: i32,
) -> Option<(usize, usize)> {
    let nx = x as i64 + i64::from(dx);
    let ny = y as i64 + i64::from(dy);
    if nx < 0 || ny < 0 || nx >= width as i64 || ny >= height as i64 {
        return None;
    }
    Some((nx as usize, ny as usize))
}

/// Busca el JPEG embebido más grande (vista previa de CR3 y RAW no soportados por `rawloader`).
pub fn find_embedded_jpeg(bytes: &[u8]) -> Option<&[u8]> {
    let mut best: Option<&[u8]> = None;
    let mut index = 0_usize;
    while index + 3 < bytes.len() {
        if bytes[index] == 0xFF
            && bytes[index + 1] == 0xD8
            && bytes[index + 2] == 0xFF
            && let Some(relative) = find_eoi(&bytes[index + 2..])
        {
            let end = index + 2 + relative + 2;
            let candidate = &bytes[index..end];
            if best.is_none_or(|current| candidate.len() > current.len()) {
                best = Some(candidate);
            }
            index = end;
        } else {
            index += 1;
        }
    }
    best
}

fn find_eoi(bytes: &[u8]) -> Option<usize> {
    bytes.windows(2).position(|pair| pair == [0xFF, 0xD9])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_limit_rejects_zero_and_huge_images() {
        assert!(check_pixels("X", 0, 10, 100).is_err());
        assert!(check_pixels("X", 1000, 1000, 100).is_err());
        assert!(check_pixels("X", 10, 10, 100).is_ok());
    }

    #[test]
    fn unpremultiply_restores_straight_alpha() {
        let mut data = vec![128, 64, 32, 128, 0, 0, 0, 0, 10, 20, 30, 255];
        unpremultiply_rgba(&mut data);
        assert_eq!(&data[0..4], &[255, 128, 64, 128]);
        assert_eq!(&data[4..8], &[0, 0, 0, 0]);
        assert_eq!(&data[8..12], &[10, 20, 30, 255]);
    }

    #[test]
    fn srgb_lut_maps_black_and_white() {
        assert_eq!(to_srgb8(0.0), 0);
        assert_eq!(to_srgb8(1.0), 255);
        assert_eq!(to_srgb8(f32::NAN), 0);
        assert_eq!(to_srgb8(-1.0), 0);
    }

    #[test]
    fn embedded_jpeg_picks_the_largest_segment() {
        let mut bytes = vec![0_u8; 4];
        bytes.extend_from_slice(&[0xFF, 0xD8, 0xFF, 1, 2, 0xFF, 0xD9]);
        let start = bytes.len();
        bytes.extend_from_slice(&[0xFF, 0xD8, 0xFF, 3, 4, 5, 6, 0xFF, 0xD9]);
        let found = find_embedded_jpeg(&bytes).expect("JPEG embebido");
        assert_eq!(found.len(), bytes.len() - start);
        assert!(find_embedded_jpeg(b"sin jpeg").is_none());
    }
}
