//! Paleta y estilo visuales derivados del logo (verde azulado y naranja).

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Theme, Vec2};

/// Verde azulado profundo: acción principal y selección (contraste ≥ 4.5:1 con texto blanco).
pub const TEAL: Color32 = Color32::from_rgb(0x15, 0x7F, 0x74);
/// Verde azulado claro para realces sobre fondo oscuro.
pub const TEAL_LIGHT: Color32 = Color32::from_rgb(0x4F, 0xD1, 0xB8);
/// Verde azulado más oscuro para texto de acento sobre fondo claro.
pub const TEAL_TEXT_ON_LIGHT: Color32 = Color32::from_rgb(0x0F, 0x6B, 0x61);
/// Naranja del marco del logo: imagen actual, avisos, asas.
pub const ORANGE: Color32 = Color32::from_rgb(0xF2, 0x8B, 0x5E);
/// Naranja oscuro legible sobre fondo claro.
pub const ORANGE_DEEP: Color32 = Color32::from_rgb(0xB8, 0x4A, 0x1E);
/// Menta del colibrí.
pub const MINT: Color32 = Color32::from_rgb(0x81, 0xE2, 0xAB);

/// Colores rápidos para anotaciones.
pub const QUICK_COLORS: [Color32; 6] = [
    Color32::from_rgb(0xF2, 0x8B, 0x5E),
    Color32::from_rgb(0xE5, 0x39, 0x35),
    Color32::from_rgb(0xFD, 0xD8, 0x35),
    Color32::from_rgb(0x2E, 0xCC, 0x9A),
    Color32::from_rgb(0xFF, 0xFF, 0xFF),
    Color32::from_rgb(0x15, 0x1C, 0x19),
];

pub const CORNER: u8 = 6;
pub const PANEL_MARGIN: i8 = 6;

/// Fondo del lienzo del visor.
pub fn canvas_background(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(0x0C, 0x12, 0x10)
    } else {
        Color32::from_rgb(0xDD, 0xE4, 0xE0)
    }
}

/// Borde de 1 px, casi invisible, que enmarca la imagen en modo Vista.
pub fn view_border(dark: bool) -> Color32 {
    if dark {
        Color32::from_white_alpha(28)
    } else {
        Color32::from_black_alpha(34)
    }
}

pub fn accent_text(dark: bool) -> Color32 {
    if dark { TEAL_LIGHT } else { TEAL_TEXT_ON_LIGHT }
}

pub fn warning_text(dark: bool) -> Color32 {
    if dark { ORANGE } else { ORANGE_DEEP }
}

/// Aplica estilo (tipografía, espaciado, colores) a ambos temas. Se llama una vez.
pub fn install(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (
                TextStyle::Heading,
                FontId::new(20.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(14.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
            (
                TextStyle::Small,
                FontId::new(12.0, FontFamily::Proportional),
            ),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.spacing.interact_size.y = 28.0;
        style.animation_time = 0.12;
    });
    ctx.set_visuals_of(Theme::Dark, visuals(true));
    ctx.set_visuals_of(Theme::Light, visuals(false));
}

fn visuals(dark: bool) -> egui::Visuals {
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let radius = CornerRadius::same(CORNER);
    v.widgets.noninteractive.corner_radius = radius;
    v.widgets.inactive.corner_radius = radius;
    v.widgets.hovered.corner_radius = radius;
    v.widgets.active.corner_radius = radius;
    v.widgets.open.corner_radius = radius;
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.selection.bg_fill = TEAL;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.hyperlink_color = accent_text(dark);
    if dark {
        v.panel_fill = Color32::from_rgb(0x16, 0x20, 0x1C);
        v.window_fill = Color32::from_rgb(0x1B, 0x27, 0x23);
        v.extreme_bg_color = Color32::from_rgb(0x0F, 0x17, 0x14);
        v.faint_bg_color = Color32::from_rgb(0x1B, 0x27, 0x23);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x2A, 0x3A, 0x34));
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x22, 0x31, 0x2B);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x2C, 0x41, 0x39);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(0x1F, 0x5C, 0x54);
        v.warn_fg_color = ORANGE;
    } else {
        v.panel_fill = Color32::from_rgb(0xF2, 0xF6, 0xF4);
        v.window_fill = Color32::from_rgb(0xFB, 0xFD, 0xFC);
        v.extreme_bg_color = Color32::WHITE;
        v.faint_bg_color = Color32::from_rgb(0xE9, 0xEF, 0xEC);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0xCB, 0xD6, 0xD1));
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0xE4, 0xEC, 0xE8);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0xD3, 0xE3, 0xDC);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(0xB8, 0xD6, 0xCC);
        v.warn_fg_color = ORANGE_DEEP;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color32) -> f32 {
        let channel = |c: u8| {
            let c = f32::from(c) / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn white_text_on_teal_meets_wcag_aa() {
        assert!(contrast(Color32::WHITE, TEAL) >= 4.5);
    }

    #[test]
    fn accent_text_is_readable_on_dark_panel() {
        assert!(contrast(accent_text(true), Color32::from_rgb(0x16, 0x20, 0x1C)) >= 4.5);
    }

    #[test]
    fn accent_text_is_readable_on_light_panel() {
        assert!(contrast(accent_text(false), Color32::from_rgb(0xF2, 0xF6, 0xF4)) >= 4.5);
    }

    #[test]
    fn warning_text_is_readable_on_light_panel() {
        assert!(contrast(warning_text(false), Color32::from_rgb(0xF2, 0xF6, 0xF4)) >= 4.5);
    }
}
