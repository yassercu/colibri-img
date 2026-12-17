//! Transformaciones geométricas de la imagen: rotar, voltear y recortar.

use egui::Pos2;
use image::RgbaImage;
use image::imageops;

/// Operación geométrica que no cambia el contenido, solo su orientación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeoOp {
    RotateCw,
    RotateCcw,
    FlipHorizontal,
    FlipVertical,
}

impl GeoOp {
    pub fn apply(self, image: &RgbaImage) -> RgbaImage {
        match self {
            Self::RotateCw => imageops::rotate90(image),
            Self::RotateCcw => imageops::rotate270(image),
            Self::FlipHorizontal => imageops::flip_horizontal(image),
            Self::FlipVertical => imageops::flip_vertical(image),
        }
    }

    /// Lleva un punto de la imagen original (`width` x `height`) a la imagen transformada.
    pub fn map_point(self, point: Pos2, width: f32, height: f32) -> Pos2 {
        match self {
            Self::RotateCw => Pos2::new(height - point.y, point.x),
            Self::RotateCcw => Pos2::new(point.y, width - point.x),
            Self::FlipHorizontal => Pos2::new(width - point.x, point.y),
            Self::FlipVertical => Pos2::new(point.x, height - point.y),
        }
    }
}

/// Rectángulo en píxeles enteros.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Recorta la imagen. Devuelve `None` si el rectángulo queda fuera o es vacío.
pub fn crop(image: &RgbaImage, rect: PixelRect) -> Option<RgbaImage> {
    let right = rect.x.checked_add(rect.width)?;
    let bottom = rect.y.checked_add(rect.height)?;
    if rect.width == 0 || rect.height == 0 || right > image.width() || bottom > image.height() {
        return None;
    }
    Some(imageops::crop_imm(image, rect.x, rect.y, rect.width, rect.height).to_image())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// Imagen 3x2 donde cada píxel es identificable por (x, y).
    fn sample() -> RgbaImage {
        RgbaImage::from_fn(3, 2, |x, y| Rgba([x as u8, y as u8, 0, 255]))
    }

    #[test]
    fn rotate_cw_swaps_dimensions() {
        let rotated = GeoOp::RotateCw.apply(&sample());
        assert_eq!((rotated.width(), rotated.height()), (2, 3));
    }

    #[test]
    fn rotate_cw_moves_top_left_to_top_right() {
        let rotated = GeoOp::RotateCw.apply(&sample());
        assert_eq!(rotated.get_pixel(1, 0), &Rgba([0, 0, 0, 255]));
    }

    #[test]
    fn rotate_ccw_moves_top_left_to_bottom_left() {
        let rotated = GeoOp::RotateCcw.apply(&sample());
        assert_eq!(rotated.get_pixel(0, 2), &Rgba([0, 0, 0, 255]));
    }

    #[test]
    fn rotate_cw_then_ccw_restores_original() {
        let original = sample();
        let back = GeoOp::RotateCcw.apply(&GeoOp::RotateCw.apply(&original));
        assert_eq!(back, original);
    }

    #[test]
    fn flip_horizontal_mirrors_columns() {
        let flipped = GeoOp::FlipHorizontal.apply(&sample());
        assert_eq!(flipped.get_pixel(0, 0), &Rgba([2, 0, 0, 255]));
    }

    #[test]
    fn flip_vertical_mirrors_rows() {
        let flipped = GeoOp::FlipVertical.apply(&sample());
        assert_eq!(flipped.get_pixel(0, 0), &Rgba([0, 1, 0, 255]));
    }

    #[test]
    fn flip_twice_restores_original() {
        let original = sample();
        let back = GeoOp::FlipVertical.apply(&GeoOp::FlipVertical.apply(&original));
        assert_eq!(back, original);
    }

    #[test]
    fn crop_extracts_requested_region() {
        let rect = PixelRect {
            x: 1,
            y: 0,
            width: 2,
            height: 1,
        };
        let cropped = crop(&sample(), rect).unwrap_or_default();
        assert_eq!(
            (cropped.width(), cropped.height(), cropped.get_pixel(0, 0)),
            (2, 1, &Rgba([1, 0, 0, 255]))
        );
    }

    #[test]
    fn crop_outside_bounds_returns_none() {
        let rect = PixelRect {
            x: 2,
            y: 0,
            width: 5,
            height: 1,
        };
        assert!(crop(&sample(), rect).is_none());
    }

    #[test]
    fn crop_empty_rect_returns_none() {
        let rect = PixelRect {
            x: 0,
            y: 0,
            width: 0,
            height: 1,
        };
        assert!(crop(&sample(), rect).is_none());
    }

    #[test]
    fn map_point_matches_pixel_movement_for_rotate_cw() {
        // El píxel (0,0) de una imagen 3x2 acaba en (1,0) tras girar; el punto en su centro igual.
        let mapped = GeoOp::RotateCw.map_point(Pos2::new(0.5, 0.5), 3.0, 2.0);
        assert_eq!(mapped, Pos2::new(1.5, 0.5));
    }

    #[test]
    fn map_point_matches_pixel_movement_for_rotate_ccw() {
        let mapped = GeoOp::RotateCcw.map_point(Pos2::new(0.5, 0.5), 3.0, 2.0);
        assert_eq!(mapped, Pos2::new(0.5, 2.5));
    }

    #[test]
    fn map_point_flip_horizontal() {
        let mapped = GeoOp::FlipHorizontal.map_point(Pos2::new(0.5, 0.5), 3.0, 2.0);
        assert_eq!(mapped, Pos2::new(2.5, 0.5));
    }
}
