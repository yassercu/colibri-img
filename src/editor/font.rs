//! Fuente usada para medir y rasterizar el texto de las anotaciones.
//!
//! Es la misma fuente proporcional que egui, para que lo que se ve en pantalla
//! coincida (casi) píxel a píxel con lo que se aplana al exportar.

use std::sync::OnceLock;

use ab_glyph::{Font, FontArc, ScaleFont};
use egui::Vec2;

const PREFERRED_FONT: &str = "Ubuntu-Light";

/// Fuente de anotaciones; `None` si no hay fuentes por defecto compiladas.
pub fn annotation_font() -> Option<&'static FontArc> {
    static FONT: OnceLock<Option<FontArc>> = OnceLock::new();
    FONT.get_or_init(load_font).as_ref()
}

fn load_font() -> Option<FontArc> {
    let definitions = egui::FontDefinitions::default();
    let data = definitions
        .font_data
        .get(PREFERRED_FONT)
        .or_else(|| definitions.font_data.values().next())?;
    let bytes: &[u8] = (*data.font).as_ref();
    FontArc::try_from_vec(bytes.to_vec()).ok()
}

/// Altura de línea y ancho de una línea de texto, en píxeles de imagen.
pub fn line_height(size: f32) -> f32 {
    annotation_font().map_or(size * 1.2, |font| {
        let scaled = font.as_scaled(
            font.pt_to_px_scale(size)
                .unwrap_or(ab_glyph::PxScale::from(size)),
        );
        scaled.height() + scaled.line_gap()
    })
}

fn line_width(line: &str, size: f32) -> f32 {
    let Some(font) = annotation_font() else {
        return line.chars().count() as f32 * size * 0.55;
    };
    let scale = font
        .pt_to_px_scale(size)
        .unwrap_or(ab_glyph::PxScale::from(size));
    let scaled = font.as_scaled(scale);
    let mut width = 0.0;
    let mut previous = None;
    for ch in line.chars() {
        let id = scaled.glyph_id(ch);
        if let Some(prev) = previous {
            width += scaled.kern(prev, id);
        }
        width += scaled.h_advance(id);
        previous = Some(id);
    }
    width
}

/// Tamaño de la caja de un texto (varias líneas separadas por `\n`).
pub fn text_extent(text: &str, size: f32) -> Vec2 {
    let lines = text.lines().count().max(1);
    let width = text
        .lines()
        .map(|line| line_width(line, size))
        .fold(0.0, f32::max);
    Vec2::new(width.max(size * 0.5), line_height(size) * lines as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_font_is_available() {
        assert!(annotation_font().is_some());
    }

    #[test]
    fn longer_text_is_wider() {
        assert!(text_extent("Hola mundo", 20.0).x > text_extent("Hola", 20.0).x);
    }

    #[test]
    fn two_lines_are_taller_than_one() {
        assert!(text_extent("a\nb", 20.0).y > text_extent("a", 20.0).y);
    }
}
