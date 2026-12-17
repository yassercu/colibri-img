//! Modelo de anotaciones vectoriales (coordenadas en píxeles de imagen).

use egui::{Color32, Pos2, Rect, Vec2};

use super::font;

/// El resaltador es más grueso que el trazo normal.
pub const HIGHLIGHT_WIDTH_FACTOR: f32 = 4.0;
/// Opacidad máxima del resaltador.
pub const HIGHLIGHT_ALPHA: u8 = 110;
/// Tamaño de texto = grosor × este factor.
pub const TEXT_SIZE_FACTOR: f32 = 6.0;
pub const MIN_TEXT_SIZE: f32 = 12.0;
/// Número de segmentos para aproximar una elipse.
const ELLIPSE_SEGMENTS: usize = 64;

/// Aspecto de una anotación.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub color: Color32,
    pub width: f32,
    pub fill: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Line { a: Pos2, b: Pos2 },
    Arrow { a: Pos2, b: Pos2 },
    Rect { a: Pos2, b: Pos2 },
    Ellipse { a: Pos2, b: Pos2 },
    Pen { points: Vec<Pos2> },
    Highlight { points: Vec<Pos2> },
    Text { pos: Pos2, text: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    pub id: u64,
    pub shape: Shape,
    pub style: Style,
}

impl Annotation {
    pub fn new(id: u64, shape: Shape, style: Style) -> Self {
        Self { id, shape, style }
    }

    /// Grosor real del trazo en píxeles de imagen.
    pub fn stroke_width(&self) -> f32 {
        match self.shape {
            Shape::Highlight { .. } => self.style.width * HIGHLIGHT_WIDTH_FACTOR,
            _ => self.style.width,
        }
    }

    /// Color con el que se dibuja (el resaltador limita su opacidad).
    pub fn effective_color(&self) -> Color32 {
        let [r, g, b, a] = self.style.color.to_srgba_unmultiplied();
        match self.shape {
            Shape::Highlight { .. } => {
                Color32::from_rgba_unmultiplied(r, g, b, a.min(HIGHLIGHT_ALPHA))
            }
            _ => self.style.color,
        }
    }

    /// Tamaño de fuente en píxeles de imagen (solo texto).
    pub fn text_size(&self) -> f32 {
        text_size_for_width(self.style.width)
    }

    /// Caja que ocupa la anotación, incluido el grosor del trazo.
    pub fn bounds(&self) -> Rect {
        let half = self.stroke_width() / 2.0;
        match &self.shape {
            Shape::Line { a, b }
            | Shape::Arrow { a, b }
            | Shape::Rect { a, b }
            | Shape::Ellipse { a, b } => Rect::from_two_pos(*a, *b).expand(half),
            Shape::Pen { points } | Shape::Highlight { points } => {
                Rect::from_points(points).expand(half)
            }
            Shape::Text { pos, text } => {
                Rect::from_min_size(*pos, font::text_extent(text, self.text_size()))
            }
        }
    }

    /// ¿Está el punto sobre la anotación (con una tolerancia en px de imagen)?
    pub fn hit_test(&self, point: Pos2, tolerance: f32) -> bool {
        let reach = self.stroke_width() / 2.0 + tolerance;
        match &self.shape {
            Shape::Line { a, b } | Shape::Arrow { a, b } => {
                distance_to_segment(point, *a, *b) <= reach
            }
            Shape::Rect { a, b } => {
                let rect = Rect::from_two_pos(*a, *b);
                if self.style.fill {
                    rect.expand(reach).contains(point)
                } else {
                    let corners = [
                        rect.left_top(),
                        rect.right_top(),
                        rect.right_bottom(),
                        rect.left_bottom(),
                    ];
                    polyline_distance(&corners, true, point) <= reach
                }
            }
            Shape::Ellipse { a, b } => {
                let rect = Rect::from_two_pos(*a, *b);
                let polygon = ellipse_polygon(rect);
                if self.style.fill && point_in_polygon(&polygon, point) {
                    return true;
                }
                polyline_distance(&polygon, true, point) <= reach
            }
            Shape::Pen { points } | Shape::Highlight { points } => {
                polyline_distance(points, false, point) <= reach
            }
            Shape::Text { .. } => self.bounds().expand(tolerance).contains(point),
        }
    }

    pub fn translate(&mut self, delta: Vec2) {
        self.map_points(|p| p + delta);
    }

    /// Aplica una transformación a todos los puntos de definición.
    pub fn map_points(&mut self, f: impl Fn(Pos2) -> Pos2) {
        match &mut self.shape {
            Shape::Line { a, b }
            | Shape::Arrow { a, b }
            | Shape::Rect { a, b }
            | Shape::Ellipse { a, b } => {
                *a = f(*a);
                *b = f(*b);
            }
            Shape::Pen { points } | Shape::Highlight { points } => {
                for point in points {
                    *point = f(*point);
                }
            }
            Shape::Text { pos, .. } => *pos = f(*pos),
        }
    }

    /// Escala posición y grosor (al redimensionar la imagen).
    pub fn scale_by(&mut self, sx: f32, sy: f32) {
        self.map_points(|p| Pos2::new(p.x * sx, p.y * sy));
        self.style.width = (self.style.width * (sx * sy).sqrt()).max(0.5);
    }

    /// Una anotación sin tamaño visible no se conserva.
    pub fn is_degenerate(&self) -> bool {
        match &self.shape {
            Shape::Line { a, b }
            | Shape::Arrow { a, b }
            | Shape::Rect { a, b }
            | Shape::Ellipse { a, b } => a.distance(*b) < 2.0,
            Shape::Pen { points } | Shape::Highlight { points } => points.is_empty(),
            Shape::Text { text, .. } => text.trim().is_empty(),
        }
    }
}

pub fn text_size_for_width(width: f32) -> f32 {
    (width * TEXT_SIZE_FACTOR).max(MIN_TEXT_SIZE)
}

/// Distancia de un punto a un segmento.
pub fn distance_to_segment(point: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let length_sq = ab.length_sq();
    if length_sq <= f32::EPSILON {
        return point.distance(a);
    }
    let t = ((point - a).dot(ab) / length_sq).clamp(0.0, 1.0);
    point.distance(a + ab * t)
}

/// Distancia mínima de un punto a una polilínea (opcionalmente cerrada).
pub fn polyline_distance(points: &[Pos2], closed: bool, point: Pos2) -> f32 {
    match points {
        [] => f32::INFINITY,
        [only] => point.distance(*only),
        _ => {
            let open = points
                .windows(2)
                .map(|w| distance_to_segment(point, w[0], w[1]));
            let closing = closed
                .then(|| distance_to_segment(point, points[points.len() - 1], points[0]))
                .into_iter();
            open.chain(closing).fold(f32::INFINITY, f32::min)
        }
    }
}

/// Polígono que aproxima la elipse inscrita en `rect`.
pub fn ellipse_polygon(rect: Rect) -> Vec<Pos2> {
    let center = rect.center();
    let radii = rect.size() / 2.0;
    (0..ELLIPSE_SEGMENTS)
        .map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / ELLIPSE_SEGMENTS as f32;
            center + Vec2::new(angle.cos() * radii.x, angle.sin() * radii.y)
        })
        .collect()
}

fn point_in_polygon(polygon: &[Pos2], point: Pos2) -> bool {
    let mut inside = false;
    let mut previous = polygon[polygon.len() - 1];
    for &current in polygon {
        if (current.y > point.y) != (previous.y > point.y)
            && point.x
                < (previous.x - current.x) * (point.y - current.y) / (previous.y - current.y)
                    + current.x
        {
            inside = !inside;
        }
        previous = current;
    }
    inside
}

/// Geometría de una flecha: fin del cuerpo y triángulo de la punta `[punta, izq, der]`.
pub fn arrow_geometry(a: Pos2, b: Pos2, width: f32) -> (Pos2, [Pos2; 3]) {
    let delta = b - a;
    let length = delta.length();
    if length < f32::EPSILON {
        return (b, [b, b, b]);
    }
    let direction = delta / length;
    let normal = Vec2::new(-direction.y, direction.x);
    let head_length = (width * 4.5).max(12.0).min(length * 0.6);
    let head_half_width = head_length * 0.5;
    let base = b - direction * head_length;
    let shaft_end = b - direction * (head_length * 0.8);
    (
        shaft_end,
        [
            b,
            base + normal * head_half_width,
            base - normal * head_half_width,
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style() -> Style {
        Style {
            color: Color32::RED,
            width: 4.0,
            fill: false,
        }
    }

    fn line(a: (f32, f32), b: (f32, f32)) -> Annotation {
        Annotation::new(
            1,
            Shape::Line {
                a: Pos2::new(a.0, a.1),
                b: Pos2::new(b.0, b.1),
            },
            style(),
        )
    }

    #[test]
    fn segment_distance_is_perpendicular_inside_the_segment() {
        let d = distance_to_segment(
            Pos2::new(5.0, 3.0),
            Pos2::new(0.0, 0.0),
            Pos2::new(10.0, 0.0),
        );
        assert!((d - 3.0).abs() < 1e-5);
    }

    #[test]
    fn segment_distance_uses_endpoint_beyond_the_segment() {
        let d = distance_to_segment(
            Pos2::new(13.0, 4.0),
            Pos2::new(0.0, 0.0),
            Pos2::new(10.0, 0.0),
        );
        assert!((d - 5.0).abs() < 1e-5);
    }

    #[test]
    fn line_hit_test_accepts_point_on_the_line() {
        assert!(line((0.0, 0.0), (100.0, 0.0)).hit_test(Pos2::new(50.0, 1.0), 1.0));
    }

    #[test]
    fn line_hit_test_rejects_far_point() {
        assert!(!line((0.0, 0.0), (100.0, 0.0)).hit_test(Pos2::new(50.0, 30.0), 1.0));
    }

    #[test]
    fn unfilled_rect_is_not_hit_in_its_interior() {
        let rect = Annotation::new(
            2,
            Shape::Rect {
                a: Pos2::new(0.0, 0.0),
                b: Pos2::new(100.0, 100.0),
            },
            style(),
        );
        assert!(!rect.hit_test(Pos2::new(50.0, 50.0), 1.0));
    }

    #[test]
    fn filled_rect_is_hit_in_its_interior() {
        let mut rect = Annotation::new(
            2,
            Shape::Rect {
                a: Pos2::new(0.0, 0.0),
                b: Pos2::new(100.0, 100.0),
            },
            style(),
        );
        rect.style.fill = true;
        assert!(rect.hit_test(Pos2::new(50.0, 50.0), 1.0));
    }

    #[test]
    fn ellipse_outline_is_hit_at_its_extreme() {
        let ellipse = Annotation::new(
            3,
            Shape::Ellipse {
                a: Pos2::new(0.0, 0.0),
                b: Pos2::new(100.0, 50.0),
            },
            style(),
        );
        assert!(ellipse.hit_test(Pos2::new(100.0, 25.0), 1.0));
    }

    #[test]
    fn translate_moves_every_point() {
        let mut annotation = line((0.0, 0.0), (10.0, 10.0));
        annotation.translate(Vec2::new(5.0, -5.0));
        assert_eq!(
            annotation.shape,
            Shape::Line {
                a: Pos2::new(5.0, -5.0),
                b: Pos2::new(15.0, 5.0)
            }
        );
    }

    #[test]
    fn scale_by_scales_points_and_width() {
        let mut annotation = line((10.0, 10.0), (20.0, 20.0));
        annotation.scale_by(2.0, 2.0);
        assert!((annotation.style.width - 8.0).abs() < 1e-5);
    }

    #[test]
    fn highlight_is_thicker_and_translucent() {
        let highlight = Annotation::new(
            4,
            Shape::Highlight {
                points: vec![Pos2::ZERO, Pos2::new(10.0, 0.0)],
            },
            style(),
        );
        assert_eq!(
            (highlight.stroke_width(), highlight.effective_color().a()),
            (16.0, HIGHLIGHT_ALPHA)
        );
    }

    #[test]
    fn tiny_shape_is_degenerate() {
        assert!(line((0.0, 0.0), (0.5, 0.5)).is_degenerate());
    }

    #[test]
    fn blank_text_is_degenerate() {
        let text = Annotation::new(
            5,
            Shape::Text {
                pos: Pos2::ZERO,
                text: "  ".to_owned(),
            },
            style(),
        );
        assert!(text.is_degenerate());
    }

    #[test]
    fn arrow_head_tip_is_the_end_point() {
        let (_, head) = arrow_geometry(Pos2::new(0.0, 0.0), Pos2::new(100.0, 0.0), 4.0);
        assert_eq!(head[0], Pos2::new(100.0, 0.0));
    }

    #[test]
    fn text_bounds_start_at_position() {
        let text = Annotation::new(
            6,
            Shape::Text {
                pos: Pos2::new(10.0, 20.0),
                text: "Hola".to_owned(),
            },
            style(),
        );
        assert_eq!(text.bounds().min, Pos2::new(10.0, 20.0));
    }
}
