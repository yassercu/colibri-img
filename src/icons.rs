//! Iconos dibujados con el painter (sin fuentes externas) y botón de icono.

use egui::{
    Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Prev,
    Next,
    Gallery,
    Viewer,
    Fit,
    ActualSize,
    Edit,
    Settings,
    Grip,
    Sliders,
    Select,
    Arrow,
    Rect,
    Ellipse,
    Line,
    Pen,
    Highlighter,
    Text,
    Crop,
    RotateLeft,
    RotateRight,
    FlipHorizontal,
    FlipVertical,
    Resize,
    Undo,
    Redo,
    Copy,
}

/// Lado del botón de icono en puntos.
pub const BUTTON_SIDE: f32 = 30.0;

struct Canvas<'a> {
    painter: &'a Painter,
    rect: Rect,
    stroke: Stroke,
}

impl Canvas<'_> {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.rect.min + Vec2::new(x, y) * self.rect.size()
    }

    fn line(&self, points: &[(f32, f32)]) {
        let points = points.iter().map(|&(x, y)| self.p(x, y)).collect();
        self.painter.add(Shape::line(points, self.stroke));
    }

    fn polygon(&self, points: &[(f32, f32)], fill: Color32) {
        let points = points.iter().map(|&(x, y)| self.p(x, y)).collect();
        self.painter
            .add(Shape::convex_polygon(points, fill, self.stroke));
    }

    fn closed(&self, points: &[(f32, f32)]) {
        let points = points.iter().map(|&(x, y)| self.p(x, y)).collect();
        self.painter.add(Shape::closed_line(points, self.stroke));
    }

    fn rect(&self, x: f32, y: f32, w: f32, h: f32) {
        let rect = Rect::from_min_max(self.p(x, y), self.p(x + w, y + h));
        self.painter
            .rect_stroke(rect, CornerRadius::same(2), self.stroke, StrokeKind::Middle);
    }

    fn circle(&self, x: f32, y: f32, r: f32) {
        self.painter
            .circle_stroke(self.p(x, y), r * self.rect.width(), self.stroke);
    }

    fn dot(&self, x: f32, y: f32, r: f32) {
        self.painter
            .circle_filled(self.p(x, y), r * self.rect.width(), self.stroke.color);
    }

    fn arc(&self, cx: f32, cy: f32, r: f32, from_deg: f32, to_deg: f32) -> Vec<(f32, f32)> {
        let steps = 20;
        (0..=steps)
            .map(|i| {
                let t = from_deg + (to_deg - from_deg) * i as f32 / steps as f32;
                let rad = t.to_radians();
                (cx + r * rad.cos(), cy + r * rad.sin())
            })
            .collect()
    }

    fn text(&self, text: &str, size: f32) {
        self.painter.text(
            self.rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::proportional(size),
            self.stroke.color,
        );
    }
}

/// Dibuja `icon` dentro de `rect` (se usa el mayor cuadrado centrado).
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let side = rect.width().min(rect.height());
    let rect = Rect::from_center_size(rect.center(), Vec2::splat(side));
    let canvas = Canvas {
        painter,
        rect,
        stroke: Stroke::new((side / 11.0).clamp(1.3, 2.2), color),
    };
    draw(&canvas, icon);
}

fn draw(c: &Canvas<'_>, icon: Icon) {
    match icon {
        Icon::Prev => c.line(&[(0.62, 0.18), (0.32, 0.5), (0.62, 0.82)]),
        Icon::Next => c.line(&[(0.38, 0.18), (0.68, 0.5), (0.38, 0.82)]),
        Icon::Gallery => {
            c.rect(0.1, 0.1, 0.34, 0.34);
            c.rect(0.56, 0.1, 0.34, 0.34);
            c.rect(0.1, 0.56, 0.34, 0.34);
            c.rect(0.56, 0.56, 0.34, 0.34);
        }
        Icon::Viewer => {
            c.rect(0.1, 0.16, 0.8, 0.68);
            c.line(&[
                (0.14, 0.76),
                (0.38, 0.5),
                (0.54, 0.66),
                (0.68, 0.5),
                (0.86, 0.72),
            ]);
            c.dot(0.7, 0.34, 0.05);
        }
        Icon::Fit => {
            c.line(&[(0.12, 0.34), (0.12, 0.12), (0.34, 0.12)]);
            c.line(&[(0.66, 0.12), (0.88, 0.12), (0.88, 0.34)]);
            c.line(&[(0.88, 0.66), (0.88, 0.88), (0.66, 0.88)]);
            c.line(&[(0.34, 0.88), (0.12, 0.88), (0.12, 0.66)]);
            c.rect(0.3, 0.3, 0.4, 0.4);
        }
        Icon::ActualSize => c.text("1:1", c.rect.height() * 0.5),
        Icon::Edit => {
            c.closed(&[
                (0.18, 0.82),
                (0.24, 0.6),
                (0.66, 0.18),
                (0.82, 0.34),
                (0.4, 0.76),
            ]);
            c.line(&[(0.54, 0.3), (0.7, 0.46)]);
        }
        Icon::Settings => {
            c.circle(0.5, 0.5, 0.15);
            for i in 0..8 {
                let angle = (i as f32 * 45.0).to_radians();
                let (s, co) = angle.sin_cos();
                c.line(&[
                    (0.5 + co * 0.28, 0.5 + s * 0.28),
                    (0.5 + co * 0.4, 0.5 + s * 0.4),
                ]);
            }
            c.circle(0.5, 0.5, 0.3);
        }
        Icon::Grip => {
            for x in [0.38, 0.62] {
                for y in [0.25, 0.5, 0.75] {
                    c.dot(x, y, 0.06);
                }
            }
        }
        Icon::Sliders => {
            c.line(&[(0.12, 0.28), (0.88, 0.28)]);
            c.line(&[(0.12, 0.5), (0.88, 0.5)]);
            c.line(&[(0.12, 0.72), (0.88, 0.72)]);
            c.dot(0.35, 0.28, 0.09);
            c.dot(0.65, 0.5, 0.09);
            c.dot(0.45, 0.72, 0.09);
        }
        Icon::Select => c.polygon(
            &[
                (0.24, 0.1),
                (0.24, 0.8),
                (0.42, 0.64),
                (0.56, 0.92),
                (0.68, 0.86),
                (0.54, 0.6),
                (0.78, 0.58),
            ],
            Color32::TRANSPARENT,
        ),
        Icon::Arrow => {
            c.line(&[(0.14, 0.86), (0.84, 0.16)]);
            c.line(&[(0.5, 0.16), (0.84, 0.16), (0.84, 0.5)]);
        }
        Icon::Rect => c.rect(0.12, 0.24, 0.76, 0.52),
        Icon::Ellipse => {
            let points: Vec<(f32, f32)> = (0..32)
                .map(|i| {
                    let t = (i as f32 / 32.0) * std::f32::consts::TAU;
                    (0.5 + 0.4 * t.cos(), 0.5 + 0.28 * t.sin())
                })
                .collect();
            c.closed(&points);
        }
        Icon::Line => c.line(&[(0.14, 0.84), (0.86, 0.16)]),
        Icon::Pen => {
            let points: Vec<(f32, f32)> = (0..=24)
                .map(|i| {
                    let x = 0.1 + 0.8 * i as f32 / 24.0;
                    (
                        x,
                        0.5 + 0.26 * ((x - 0.1) * std::f32::consts::TAU * 1.25).sin(),
                    )
                })
                .collect();
            c.line(&points);
        }
        Icon::Highlighter => {
            c.closed(&[(0.58, 0.1), (0.9, 0.42), (0.52, 0.8), (0.2, 0.48)]);
            c.line(&[(0.2, 0.48), (0.14, 0.66), (0.3, 0.7)]);
            c.line(&[(0.12, 0.9), (0.56, 0.9)]);
        }
        Icon::Text => {
            c.line(&[(0.2, 0.2), (0.8, 0.2)]);
            c.line(&[(0.5, 0.2), (0.5, 0.86)]);
        }
        Icon::Crop => {
            c.line(&[(0.28, 0.08), (0.28, 0.72), (0.92, 0.72)]);
            c.line(&[(0.08, 0.28), (0.72, 0.28), (0.72, 0.92)]);
        }
        Icon::RotateRight => rotate_icon(c, false),
        Icon::RotateLeft => rotate_icon(c, true),
        Icon::FlipHorizontal => {
            c.line(&[(0.5, 0.08), (0.5, 0.2)]);
            c.line(&[(0.5, 0.4), (0.5, 0.6)]);
            c.line(&[(0.5, 0.8), (0.5, 0.92)]);
            c.closed(&[(0.4, 0.22), (0.4, 0.78), (0.1, 0.78)]);
            c.closed(&[(0.6, 0.22), (0.6, 0.78), (0.9, 0.78)]);
        }
        Icon::FlipVertical => {
            c.line(&[(0.08, 0.5), (0.2, 0.5)]);
            c.line(&[(0.4, 0.5), (0.6, 0.5)]);
            c.line(&[(0.8, 0.5), (0.92, 0.5)]);
            c.closed(&[(0.22, 0.4), (0.78, 0.4), (0.78, 0.1)]);
            c.closed(&[(0.22, 0.6), (0.78, 0.6), (0.78, 0.9)]);
        }
        Icon::Resize => {
            c.rect(0.1, 0.4, 0.5, 0.5);
            c.line(&[(0.42, 0.58), (0.88, 0.12)]);
            c.line(&[(0.58, 0.12), (0.88, 0.12), (0.88, 0.42)]);
        }
        Icon::Undo => undo_icon(c, false),
        Icon::Redo => undo_icon(c, true),
        Icon::Copy => {
            c.line(&[
                (0.32, 0.28),
                (0.32, 0.1),
                (0.9, 0.1),
                (0.9, 0.68),
                (0.72, 0.68),
            ]);
            c.rect(0.1, 0.3, 0.6, 0.6);
        }
    }
}
/// Flecha curva de 250° con punta; `mirror` la refleja (giro a la izquierda).
fn rotate_icon(c: &Canvas<'_>, mirror: bool) {
    let flip = |x: f32| if mirror { 1.0 - x } else { x };
    let arc = c.arc(0.5, 0.55, 0.32, -150.0, 80.0);
    let points: Vec<(f32, f32)> = arc.iter().map(|&(x, y)| (flip(x), y)).collect();
    c.line(&points);
    let tip = (
        flip(0.5 + 0.32 * 80f32.to_radians().cos()),
        0.55 + 0.32 * 80f32.to_radians().sin(),
    );
    let dx = if mirror { -1.0 } else { 1.0 };
    c.line(&[
        (tip.0 + dx * 0.02, tip.1 - 0.22),
        tip,
        (tip.0 + dx * 0.24, tip.1 - 0.06),
    ]);
}

/// Flecha de deshacer (o su reflejo para rehacer).
fn undo_icon(c: &Canvas<'_>, mirror: bool) {
    let flip = |x: f32| if mirror { 1.0 - x } else { x };
    let mut path = vec![(0.3, 0.34), (0.58, 0.34)];
    path.extend(c.arc(0.58, 0.56, 0.22, -90.0, 90.0));
    path.push((0.3, 0.78));
    let path: Vec<(f32, f32)> = path.into_iter().map(|(x, y)| (flip(x), y)).collect();
    c.line(&path);
    let barb = |x: f32, y: f32| (flip(x), y);
    c.line(&[barb(0.4, 0.2), barb(0.2, 0.34), barb(0.4, 0.48)]);
}

/// Botón cuadrado con icono, estado seleccionado y tooltip (con atajo).
pub fn icon_button(ui: &mut Ui, icon: Icon, selected: bool, tooltip: &str) -> Response {
    icon_button_enabled(ui, icon, selected, true, tooltip)
}

pub fn icon_button_enabled(
    ui: &mut Ui,
    icon: Icon,
    selected: bool,
    enabled: bool,
    tooltip: &str,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(BUTTON_SIDE), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tooltip));
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let (fill, icon_color) = if !enabled {
            (
                Color32::TRANSPARENT,
                visuals.weak_text_color().gamma_multiply(0.6),
            )
        } else if selected {
            (visuals.selection.bg_fill, visuals.selection.stroke.color)
        } else if response.is_pointer_button_down_on() {
            (
                visuals.widgets.active.weak_bg_fill,
                visuals.strong_text_color(),
            )
        } else if response.hovered() || response.has_focus() {
            (
                visuals.widgets.hovered.weak_bg_fill,
                visuals.strong_text_color(),
            )
        } else {
            (
                Color32::TRANSPARENT,
                visuals.widgets.inactive.fg_stroke.color,
            )
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(crate::theme::CORNER), fill);
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(crate::theme::CORNER),
                Stroke::new(2.0, visuals.selection.bg_fill),
                StrokeKind::Inside,
            );
        }
        paint(ui.painter(), rect.shrink(6.5), icon, icon_color);
    }
    if enabled {
        response.on_hover_text(tooltip)
    } else {
        response.on_disabled_hover_text(tooltip)
    }
}
