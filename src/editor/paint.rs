//! Dibujo de anotaciones con el painter de egui.

use egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape as EguiShape, Stroke,
    StrokeKind, Vec2,
};

use super::annotations::{Annotation, Shape, arrow_geometry};
use crate::viewer::ViewTransform;

/// Dibuja una anotación transformada a pantalla.
pub fn paint_annotation(painter: &Painter, annotation: &Annotation, tf: &ViewTransform) {
    let color = annotation.effective_color();
    let width = (annotation.stroke_width() * tf.scale).max(1.0);
    let stroke = Stroke::new(width, color);
    match &annotation.shape {
        Shape::Line { a, b } => {
            let (a, b) = (tf.to_screen(*a), tf.to_screen(*b));
            painter.line_segment([a, b], stroke);
            round_caps(painter, &[a, b], width, color);
        }
        Shape::Arrow { a, b } => {
            let (shaft_end, head) = arrow_geometry(*a, *b, annotation.stroke_width());
            let a = tf.to_screen(*a);
            painter.line_segment([a, tf.to_screen(shaft_end)], stroke);
            let head = head.iter().map(|p| tf.to_screen(*p)).collect();
            painter.add(EguiShape::convex_polygon(
                head,
                color,
                Stroke::new(1.0, color),
            ));
        }
        Shape::Rect { a, b } => {
            let rect = tf.rect_to_screen(Rect::from_two_pos(*a, *b));
            let fill = if annotation.style.fill {
                color
            } else {
                Color32::TRANSPARENT
            };
            painter.rect(rect, CornerRadius::ZERO, fill, stroke, StrokeKind::Middle);
        }
        Shape::Ellipse { a, b } => {
            let rect = tf.rect_to_screen(Rect::from_two_pos(*a, *b));
            let fill = if annotation.style.fill {
                color
            } else {
                Color32::TRANSPARENT
            };
            painter.add(EguiShape::ellipse_stroke(
                rect.center(),
                rect.size() / 2.0,
                stroke,
            ));
            if annotation.style.fill {
                painter.add(EguiShape::Ellipse(egui::epaint::EllipseShape::filled(
                    rect.center(),
                    rect.size() / 2.0,
                    fill,
                )));
            }
        }
        Shape::Pen { points } | Shape::Highlight { points } => {
            let screen: Vec<Pos2> = points.iter().map(|p| tf.to_screen(*p)).collect();
            match screen.as_slice() {
                [] => {}
                [only] => {
                    painter.circle_filled(*only, width / 2.0, color);
                }
                _ => {
                    painter.add(EguiShape::line(screen.clone(), stroke));
                    round_caps(
                        painter,
                        &[screen[0], screen[screen.len() - 1]],
                        width,
                        color,
                    );
                }
            }
        }
        Shape::Text { pos, text } => {
            painter.text(
                tf.to_screen(*pos),
                Align2::LEFT_TOP,
                text,
                FontId::proportional(annotation.text_size() * tf.scale),
                color,
            );
        }
    }
}

/// Extremos redondeados para trazos gruesos.
fn round_caps(painter: &Painter, points: &[Pos2], width: f32, color: Color32) {
    if width >= 3.0 {
        for point in points {
            painter.circle_filled(*point, width / 2.0, color);
        }
    }
}

/// Contorno de selección alrededor de una anotación.
pub fn paint_selection(
    painter: &Painter,
    annotation: &Annotation,
    tf: &ViewTransform,
    accent: Color32,
) {
    let rect = tf.rect_to_screen(annotation.bounds()).expand(4.0);
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.5, accent),
        StrokeKind::Outside,
    );
    let handle = Vec2::splat(6.0);
    for corner in [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ] {
        let square = Rect::from_center_size(corner, handle);
        painter.rect_filled(square, CornerRadius::same(1), Color32::WHITE);
        painter.rect_stroke(
            square,
            CornerRadius::same(1),
            Stroke::new(1.0, accent),
            StrokeKind::Middle,
        );
    }
}
