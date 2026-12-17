//! Tamaños de vista previa y conversión de píxeles lista para la GPU (siempre en hilos de trabajo).

use egui::{Color32, ColorImage};
use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::RgbaImage;
use zune_core::options::JpegScale;

use crate::loader::scaled_dimension;

/// Lado largo mínimo de la vista previa (ventanas pequeñas siguen viéndose nítidas al maximizar).
pub const MIN_PREVIEW_SIDE: u32 = 1600;
/// Lado largo máximo de la vista previa: por encima conviene la textura completa bajo demanda.
pub const MAX_PREVIEW_SIDE: u32 = 3072;
/// Lado largo máximo de la textura nítida (96 MB para 6000×4000 en RGBA).
pub const SHARP_TEXTURE_CAP: u32 = 8192;
/// Mayor reducción `n/8` en la que la IDCT reducida compensa frente a la decodificación completa.
const MAX_SCALED_EIGHTHS: u32 = 1;
/// La textura se refina cuando la imagen se muestra más grande que esto respecto a su resolución.
const SHARPEN_THRESHOLD: f32 = 1.1;

/// Lado largo de la vista previa: lo que ocupa la ventana en píxeles físicos, acotado.
pub fn preview_side(window_px: (f32, f32), max_texture_side: u32) -> u32 {
    let wanted = window_px.0.max(window_px.1).max(0.0).ceil() as u32;
    wanted
        .clamp(MIN_PREVIEW_SIDE, MAX_PREVIEW_SIDE)
        .min(max_texture_side.max(512))
}

/// Lado largo de la textura nítida: la imagen entera si cabe en la GPU y en el límite de memoria.
pub fn sharp_texture_side(image_long_side: u32, max_texture_side: u32) -> u32 {
    image_long_side
        .min(max_texture_side.max(512))
        .min(SHARP_TEXTURE_CAP)
}

/// ¿Hay que subir una textura más grande? `displayed_px` es el lado largo mostrado en píxeles físicos.
pub fn needs_sharper_texture(texture_side: u32, displayed_px: f32, ceiling: u32) -> bool {
    texture_side < ceiling && displayed_px > texture_side as f32 * SHARPEN_THRESHOLD
}

/// Lado largo tras reducir una dimensión con una escala JPEG `n/8`.
fn scaled_long_side(long: u32, numerator: u32) -> u32 {
    (u64::from(long) * u64::from(numerator)).div_ceil(8) as u32
}

fn jpeg_scale_for(numerator: u32) -> Option<JpegScale> {
    match numerator {
        1 => Some(JpegScale::Eighth),
        2 => Some(JpegScale::Quarter),
        3 => Some(JpegScale::ThreeEighths),
        4 => Some(JpegScale::Half),
        5 => Some(JpegScale::FiveEighths),
        6 => Some(JpegScale::ThreeQuarters),
        7 => Some(JpegScale::SevenEighths),
        _ => None,
    }
}

/// Escala `n/8` más pequeña cuyo lado largo sigue siendo ≥ `target_side`.
///
/// Devuelve `None` (decodificación completa) si hace falta más de `MAX_SCALED_EIGHTHS`/8. La IDCT
/// reducida de `zune-jpeg` es escalar: medida con un JPEG de 24 MP, 1/8 tarda ~64 ms frente a
/// ~76 ms de la decodificación completa con SIMD, pero 1/4 ya tarda 83 ms y 1/2 unos 120 ms. Solo
/// compensa, por tanto, para miniaturas; las vistas previas se reducen tras decodificar entero.
pub fn pick_jpeg_scale(width: u32, height: u32, target_side: u32) -> Option<JpegScale> {
    let long = width.max(height);
    (1..=MAX_SCALED_EIGHTHS)
        .find(|numerator| scaled_long_side(long, *numerator) >= target_side)
        .and_then(jpeg_scale_for)
}

/// Premultiplica el alfa en sitio (formato que espera egui).
pub fn premultiply_in_place(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        if alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
    }
}

/// Reduce `src` a `dw`×`dh` escribiendo en `dst` (RGBA8). Con `use_alpha` el color se pondera por alfa.
pub fn resize_rgba_into(
    src: &RgbaImage,
    dst: &mut [u8],
    (dw, dh): (u32, u32),
    use_alpha: bool,
) -> Result<(), String> {
    let source = ImageRef::new(src.width(), src.height(), src.as_raw(), PixelType::U8x4)
        .map_err(|error| error.to_string())?;
    let mut target =
        Image::from_slice_u8(dw, dh, dst, PixelType::U8x4).map_err(|error| error.to_string())?;
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
        .use_alpha(use_alpha);
    Resizer::new()
        .resize(&source, &mut target, &options)
        .map_err(|error| error.to_string())
}

/// Reduce una imagen RGBA con el remuestreador SIMD; si fallara, usa `imageops` (más lento).
pub fn resize_rgba(src: &RgbaImage, size: (u32, u32), use_alpha: bool) -> RgbaImage {
    let mut out = vec![0_u8; size.0 as usize * size.1 as usize * 4];
    match resize_rgba_into(src, &mut out, size, use_alpha) {
        Ok(()) => RgbaImage::from_raw(size.0, size.1, out).unwrap_or_else(|| {
            image::imageops::resize(src, size.0, size.1, image::imageops::FilterType::Triangle)
        }),
        Err(error) => {
            crate::trace::log("resize-fallback", std::path::Path::new("-"), &error);
            image::imageops::resize(src, size.0, size.1, image::imageops::FilterType::Triangle)
        }
    }
}

/// Imagen lista para subir como textura: reducida a `max_side` y con el alfa premultiplicado.
pub fn color_image_from_rgba(image: &RgbaImage, max_side: u32, has_alpha: bool) -> ColorImage {
    let (width, height) = image.dimensions();
    let (target_w, target_h) = scaled_dimension(width, height, max_side);
    let size = [target_w as usize, target_h as usize];
    let mut color = if (target_w, target_h) == (width, height) {
        ColorImage::from_rgba_premultiplied(size, image.as_raw())
    } else {
        let mut color = ColorImage::filled(size, Color32::TRANSPARENT);
        if let Err(error) =
            resize_rgba_into(image, color.as_raw_mut(), (target_w, target_h), has_alpha)
        {
            crate::trace::log("resize-fallback", std::path::Path::new("-"), &error);
            let reduced = image::imageops::resize(
                image,
                target_w,
                target_h,
                image::imageops::FilterType::Triangle,
            );
            color.as_raw_mut().copy_from_slice(reduced.as_raw());
        }
        color
    };
    if has_alpha {
        premultiply_in_place(color.as_raw_mut());
    }
    color
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn preview_side_follows_the_window_within_bounds() {
        assert_eq!(preview_side((2400.0, 1300.0), 16384), 2400);
        assert_eq!(preview_side((800.0, 600.0), 16384), MIN_PREVIEW_SIDE);
        assert_eq!(preview_side((7680.0, 4320.0), 16384), MAX_PREVIEW_SIDE);
    }

    #[test]
    fn preview_side_respects_the_gpu_limit() {
        assert_eq!(preview_side((2400.0, 1300.0), 2048), 2048);
    }

    #[test]
    fn sharp_texture_is_the_whole_image_up_to_the_caps() {
        assert_eq!(sharp_texture_side(6000, 16384), 6000);
        assert_eq!(sharp_texture_side(20000, 16384), SHARP_TEXTURE_CAP);
        assert_eq!(sharp_texture_side(6000, 4096), 4096);
    }

    #[test]
    fn sharper_texture_is_requested_only_when_zoomed_past_the_preview() {
        assert!(!needs_sharper_texture(2400, 2400.0, 6000));
        assert!(!needs_sharper_texture(2400, 2600.0, 6000));
        assert!(needs_sharper_texture(2400, 3000.0, 6000));
        assert!(!needs_sharper_texture(6000, 9000.0, 6000));
    }

    #[test]
    fn jpeg_scale_for_thumbnails_keeps_at_least_the_target_resolution() {
        assert_eq!(pick_jpeg_scale(6000, 4000, 256), Some(JpegScale::Eighth));
        assert!(scaled_long_side(6000, 1) >= 256);
        assert_eq!(pick_jpeg_scale(1500, 1000, 256), None);
    }

    #[test]
    fn jpeg_scale_is_none_when_the_reduced_idct_would_not_pay_off() {
        assert!(pick_jpeg_scale(6000, 4000, 1600).is_none());
        assert!(pick_jpeg_scale(6000, 4000, 2560).is_none());
    }

    #[test]
    fn jpeg_scale_is_none_when_the_image_is_not_much_bigger() {
        assert!(pick_jpeg_scale(1700, 1000, 1700).is_none());
        assert!(pick_jpeg_scale(800, 600, 1600).is_none());
    }

    #[test]
    fn jpeg_scale_picks_an_eighth_for_huge_images() {
        let scale = pick_jpeg_scale(24000, 16000, 1600).expect("debe haber escala");
        assert_eq!(scale, JpegScale::Eighth);
    }

    #[test]
    fn premultiply_scales_color_by_alpha() {
        let mut pixels = [200, 100, 50, 128, 10, 20, 30, 255];
        premultiply_in_place(&mut pixels);
        assert_eq!(pixels, [100, 50, 25, 128, 10, 20, 30, 255]);
    }

    #[test]
    fn color_image_keeps_small_images_and_shrinks_big_ones() {
        let small = RgbaImage::from_pixel(100, 50, Rgba([1, 2, 3, 255]));
        assert_eq!(
            color_image_from_rgba(&small, 4096, false).resolution(),
            [100, 50]
        );
        let big = RgbaImage::from_pixel(1000, 500, Rgba([9, 8, 7, 255]));
        let reduced = color_image_from_rgba(&big, 250, false);
        assert_eq!(reduced.resolution(), [250, 125]);
        assert_eq!(reduced.pixels()[0], Color32::from_rgb(9, 8, 7));
    }

    #[test]
    fn translucent_images_are_premultiplied_for_the_gpu() {
        let image = RgbaImage::from_pixel(8, 8, Rgba([200, 100, 50, 128]));
        let color = color_image_from_rgba(&image, 4096, true);
        assert_eq!(
            color.pixels()[0],
            Color32::from_rgba_premultiplied(100, 50, 25, 128)
        );
    }
}
