//! Lienzo del visor: zoom, desplazamiento, fondo de ajedrez e imagen.

use egui::{
    Color32, CornerRadius, Pos2, Rect, Response, Sense, Stroke, StrokeKind, TextureHandle, Ui,
    Vec2, vec2,
};

use crate::theme;

pub const MIN_ZOOM: f32 = 0.02;
pub const MAX_ZOOM: f32 = 64.0;
/// Margen visual (px) alrededor de la imagen ajustada a la ventana.
const FIT_MARGIN: f32 = 0.0;
/// Cuánto se puede arrastrar la imagen más allá de su borde (px).
const PAN_OVERSCROLL: f32 = 80.0;
const CHECKER_TILE: f32 = 12.0;
/// Sensibilidad de la rueda del ratón.
const WHEEL_ZOOM_SPEED: f32 = 0.0022;
/// Factor de los atajos +/-.
pub const KEY_ZOOM_STEP: f32 = 1.25;

/// Conversión entre píxeles de imagen y puntos de pantalla.
#[derive(Debug, Clone, Copy)]
pub struct ViewTransform {
    pub origin: Pos2,
    pub scale: f32,
}

impl ViewTransform {
    pub fn to_screen(self, point: Pos2) -> Pos2 {
        self.origin + point.to_vec2() * self.scale
    }

    pub fn to_image(self, point: Pos2) -> Pos2 {
        Pos2::ZERO + (point - self.origin) / self.scale
    }

    pub fn rect_to_screen(self, rect: Rect) -> Rect {
        Rect::from_min_max(self.to_screen(rect.min), self.to_screen(rect.max))
    }
}

/// Estado de zoom y desplazamiento.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewState {
    /// Con `fit` activo la imagen se ajusta a la ventana en cada fotograma.
    pub fit: bool,
    pub zoom: f32,
    /// Desplazamiento del centro de la imagen respecto al centro del lienzo.
    pub pan: Vec2,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            fit: true,
            zoom: 1.0,
            pan: Vec2::ZERO,
        }
    }
}

impl ViewState {
    /// Escala que hace caber la imagen entera en el lienzo.
    pub fn fit_scale(canvas: Vec2, image: Vec2) -> f32 {
        let available = (canvas - Vec2::splat(FIT_MARGIN * 2.0)).max(Vec2::splat(1.0));
        (available.x / image.x.max(1.0))
            .min(available.y / image.y.max(1.0))
            .clamp(MIN_ZOOM, MAX_ZOOM)
    }

    pub fn scale(&self, canvas: Vec2, image: Vec2) -> f32 {
        if self.fit {
            Self::fit_scale(canvas, image)
        } else {
            self.zoom
        }
    }

    pub fn fit_to_window(&mut self) {
        self.fit = true;
        self.pan = Vec2::ZERO;
    }

    /// Fija la escala conservando el punto de la imagen que está bajo `anchor`.
    pub fn set_scale_about(&mut self, canvas: Rect, image: Vec2, anchor: Pos2, new_scale: f32) {
        let old = self.scale(canvas.size(), image);
        let new = new_scale.clamp(MIN_ZOOM, MAX_ZOOM);
        let from_center = anchor - canvas.center();
        self.pan = from_center - (from_center - self.pan) * (new / old);
        self.zoom = new;
        self.fit = false;
        self.clamp_pan(canvas.size(), image);
    }

    pub fn zoom_about(&mut self, canvas: Rect, image: Vec2, anchor: Pos2, factor: f32) {
        let old = self.scale(canvas.size(), image);
        self.set_scale_about(canvas, image, anchor, old * factor);
    }

    pub fn pan_by(&mut self, delta: Vec2, canvas: Vec2, image: Vec2) {
        if self.fit {
            // Con la imagen ajustada no hay nada que desplazar, salvo que el usuario ya haya hecho zoom.
            return;
        }
        self.pan += delta;
        self.clamp_pan(canvas, image);
    }

    /// Mantiene la imagen centrada si cabe y limita el desplazamiento si no.
    pub fn clamp_pan(&mut self, canvas: Vec2, image: Vec2) {
        let size = image * self.scale(canvas, image);
        for axis in 0..2 {
            let overflow = size[axis] - canvas[axis];
            self.pan[axis] = if overflow <= 0.0 {
                0.0
            } else {
                let limit = overflow / 2.0 + PAN_OVERSCROLL;
                self.pan[axis].clamp(-limit, limit)
            };
        }
    }

    pub fn percent(&self, canvas: Vec2, image: Vec2) -> f32 {
        self.scale(canvas, image) * 100.0
    }
}

/// Resultado de pintar el lienzo.
pub struct CanvasFrame {
    pub response: Response,
    pub tf: ViewTransform,
    pub canvas_rect: Rect,
    pub image_size: Vec2,
}

/// Reserva el espacio disponible, procesa zoom con rueda y dibuja fondo e imagen.
pub fn show_canvas(
    ui: &mut Ui,
    view: &mut ViewState,
    texture: &TextureHandle,
    image_px: (u32, u32),
    has_alpha: bool,
    dark: bool,
) -> CanvasFrame {
    let (canvas_rect, response) =
        ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let image_size = vec2(image_px.0 as f32, image_px.1 as f32);

    if response.hovered() {
        let (scroll, pinch, pointer) = ui.input(|i| {
            (
                i.smooth_scroll_delta.y,
                i.zoom_delta(),
                i.pointer.hover_pos(),
            )
        });
        let factor = (scroll * WHEEL_ZOOM_SPEED).exp() * pinch;
        if (factor - 1.0).abs() > f32::EPSILON {
            let anchor = pointer.unwrap_or_else(|| canvas_rect.center());
            view.zoom_about(canvas_rect, image_size, anchor, factor);
        }
    }
    view.clamp_pan(canvas_rect.size(), image_size);

    let scale = view.scale(canvas_rect.size(), image_size);
    let image_rect = Rect::from_center_size(canvas_rect.center() + view.pan, image_size * scale);
    let tf = ViewTransform {
        origin: image_rect.min,
        scale,
    };

    let painter = ui.painter_at(canvas_rect);
    painter.rect_filled(
        canvas_rect,
        CornerRadius::ZERO,
        theme::canvas_background(dark),
    );
    let visible = image_rect.intersect(canvas_rect);
    if visible.is_positive() {
        if has_alpha {
            paint_checker(&painter, visible, image_rect, dark);
        }
        painter.image(
            texture.id(),
            image_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        painter.rect_stroke(
            image_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, Color32::from_black_alpha(70)),
            StrokeKind::Outside,
        );
    }
    CanvasFrame {
        response,
        tf,
        canvas_rect,
        image_size,
    }
}

/// Fondo de ajedrez que se ve a través de los píxeles transparentes.
fn paint_checker(painter: &egui::Painter, visible: Rect, origin: Rect, dark: bool) {
    let (light, shade) = if dark {
        (Color32::from_gray(0x48), Color32::from_gray(0x36))
    } else {
        (Color32::from_gray(0xF4), Color32::from_gray(0xD6))
    };
    painter.rect_filled(visible, CornerRadius::ZERO, light);
    let first_col = ((visible.min.x - origin.min.x) / CHECKER_TILE).floor() as i64;
    let last_col = ((visible.max.x - origin.min.x) / CHECKER_TILE).ceil() as i64;
    let first_row = ((visible.min.y - origin.min.y) / CHECKER_TILE).floor() as i64;
    let last_row = ((visible.max.y - origin.min.y) / CHECKER_TILE).ceil() as i64;
    for row in first_row..last_row {
        for col in first_col..last_col {
            if (row + col).rem_euclid(2) == 1 {
                let min = origin.min + vec2(col as f32, row as f32) * CHECKER_TILE;
                let tile = Rect::from_min_size(min, Vec2::splat(CHECKER_TILE)).intersect(visible);
                if tile.is_positive() {
                    painter.rect_filled(tile, CornerRadius::ZERO, shade);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))
    }

    #[test]
    fn fit_scale_fits_the_limiting_axis() {
        let scale = ViewState::fit_scale(vec2(800.0, 600.0), vec2(1600.0, 400.0));
        assert!((scale - 0.5).abs() < 1e-5);
    }

    #[test]
    fn fit_scale_upscales_small_images() {
        assert!(ViewState::fit_scale(vec2(800.0, 600.0), vec2(80.0, 60.0)) > 5.0);
    }

    #[test]
    fn zoom_about_keeps_point_under_cursor_fixed() {
        let image = vec2(1000.0, 800.0);
        let mut view = ViewState {
            fit: false,
            zoom: 1.0,
            pan: Vec2::ZERO,
        };
        let anchor = Pos2::new(600.0, 200.0);
        let before = (anchor - (canvas().center() + view.pan)) / view.zoom + image / 2.0;
        view.zoom_about(canvas(), image, anchor, 2.0);
        let after = (anchor - (canvas().center() + view.pan)) / view.zoom + image / 2.0;
        assert!((before - after).length() < 1e-3);
    }

    #[test]
    fn zoom_is_clamped_to_limits() {
        let mut view = ViewState::default();
        view.zoom_about(canvas(), vec2(100.0, 100.0), canvas().center(), 1e9);
        assert_eq!(view.zoom, MAX_ZOOM);
    }

    #[test]
    fn zooming_leaves_fit_mode() {
        let mut view = ViewState::default();
        view.zoom_about(canvas(), vec2(100.0, 100.0), canvas().center(), 1.5);
        assert!(!view.fit);
    }

    #[test]
    fn image_smaller_than_canvas_is_recentered() {
        let mut view = ViewState {
            fit: false,
            zoom: 1.0,
            pan: vec2(50.0, 50.0),
        };
        view.clamp_pan(canvas().size(), vec2(100.0, 100.0));
        assert_eq!(view.pan, Vec2::ZERO);
    }

    #[test]
    fn pan_is_limited_for_large_images() {
        let mut view = ViewState {
            fit: false,
            zoom: 1.0,
            pan: vec2(10_000.0, 0.0),
        };
        view.clamp_pan(canvas().size(), vec2(2000.0, 2000.0));
        assert!(view.pan.x <= (2000.0 - 800.0) / 2.0 + PAN_OVERSCROLL);
    }

    #[test]
    fn transform_round_trips_points() {
        let tf = ViewTransform {
            origin: Pos2::new(30.0, 40.0),
            scale: 2.5,
        };
        let point = Pos2::new(12.0, 7.0);
        assert!((tf.to_image(tf.to_screen(point)) - point).length() < 1e-4);
    }

    #[test]
    fn percent_reports_scale_times_hundred() {
        let view = ViewState {
            fit: false,
            zoom: 0.5,
            pan: Vec2::ZERO,
        };
        assert_eq!(view.percent(canvas().size(), vec2(10.0, 10.0)), 50.0);
    }
}
