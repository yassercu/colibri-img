//! Composición del icono cuadrado a partir del logo. Sin dependencias de interfaz,
//! para poder reutilizarlo desde `build.rs` al generar el `.ico` del ejecutable.

use image::{Rgba, RgbaImage, imageops};

/// Coloca el logo en un lienzo cuadrado del color de su fondo, escalado a `side`.
pub fn square_icon(logo: &RgbaImage, side: u32) -> RgbaImage {
    let background = *logo.get_pixel(0, 0);
    let mut canvas = RgbaImage::from_pixel(side, side, background);
    let scale = (side as f32 / logo.width().max(logo.height()) as f32).max(0.01);
    let width = ((logo.width() as f32 * scale).round() as u32).clamp(1, side);
    let height = ((logo.height() as f32 * scale).round() as u32).clamp(1, side);
    let resized = imageops::resize(logo, width, height, imageops::FilterType::Lanczos3);
    let x = i64::from((side - width) / 2);
    let y = i64::from((side - height) / 2);
    imageops::overlay(&mut canvas, &resized, x, y);
    round_corners(&mut canvas, side as f32 * 0.18);
    canvas
}

/// Esquinas transparentes redondeadas para que el icono no sea un cuadrado duro.
fn round_corners(image: &mut RgbaImage, radius: f32) {
    let side = image.width() as f32;
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let cx = (x as f32 + 0.5).clamp(radius, side - radius);
        let cy = (y as f32 + 0.5).clamp(radius, side - radius);
        let distance = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
        if distance > radius {
            *pixel = Rgba([0, 0, 0, 0]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn logo() -> RgbaImage {
        RgbaImage::from_pixel(62, 88, Rgba([10, 20, 30, 255]))
    }

    #[test]
    fn square_icon_has_requested_side() {
        let icon = square_icon(&logo(), 64);
        assert_eq!((icon.width(), icon.height()), (64, 64));
    }

    #[test]
    fn square_icon_corners_are_transparent() {
        assert_eq!(square_icon(&logo(), 64).get_pixel(0, 0)[3], 0);
    }

    #[test]
    fn square_icon_center_keeps_logo_color() {
        assert_eq!(
            square_icon(&logo(), 64).get_pixel(32, 32),
            &Rgba([10, 20, 30, 255])
        );
    }
}
