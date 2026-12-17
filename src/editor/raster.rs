//! Aplanado de anotaciones sobre la imagen (exportación y portapapeles).

use ab_glyph::{Font, ScaleFont};
use image::RgbaImage;
use tiny_skia::{
    FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect as SkRect, Stroke,
    Transform,
};

use super::annotations::{Annotation, Shape, arrow_geometry};
use super::font::{annotation_font, line_height};
use egui::{Color32, Pos2};

/// Devuelve una copia de `base` con las anotaciones dibujadas encima.
pub fn flatten(base: &RgbaImage, annotations: &[Annotation]) -> RgbaImage {
    if annotations.is_empty() {
        return base.clone();
    }
    let Some(mut overlay) = Pixmap::new(base.width(), base.height()) else {
        return base.clone();
    };
    for annotation in annotations {
        draw_annotation(&mut overlay, annotation);
    }
    composite(base, &overlay)
}

fn paint_for(color: Color32) -> Paint<'static> {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, a);
    paint.anti_alias = true;
    paint
}

fn stroke_for(width: f32, cap: LineCap) -> Stroke {
    Stroke {
        width: width.max(0.5),
        line_cap: cap,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

fn polyline_path(points: &[Pos2], close: bool) -> Option<Path> {
    let mut builder = PathBuilder::new();
    let (first, rest) = points.split_first()?;
    builder.move_to(first.x, first.y);
    for point in rest {
        builder.line_to(point.x, point.y);
    }
    if close {
        builder.close();
    }
    builder.finish()
}

fn sk_rect(a: Pos2, b: Pos2) -> Option<SkRect> {
    let rect = egui::Rect::from_two_pos(a, b);
    SkRect::from_ltrb(rect.min.x, rect.min.y, rect.max.x, rect.max.y)
}

fn draw_annotation(pixmap: &mut Pixmap, annotation: &Annotation) {
    let paint = paint_for(annotation.effective_color());
    let width = annotation.stroke_width();
    let identity = Transform::identity();
    match &annotation.shape {
        Shape::Line { a, b } => {
            if let Some(path) = polyline_path(&[*a, *b], false) {
                pixmap.stroke_path(
                    &path,
                    &paint,
                    &stroke_for(width, LineCap::Round),
                    identity,
                    None,
                );
            }
        }
        Shape::Arrow { a, b } => {
            let (shaft_end, head) = arrow_geometry(*a, *b, width);
            if let Some(path) = polyline_path(&[*a, shaft_end], false) {
                pixmap.stroke_path(
                    &path,
                    &paint,
                    &stroke_for(width, LineCap::Butt),
                    identity,
                    None,
                );
            }
            if let Some(path) = polyline_path(&head, true) {
                pixmap.fill_path(&path, &paint, FillRule::Winding, identity, None);
            }
        }
        Shape::Rect { a, b } => {
            if let Some(path) = sk_rect(*a, *b).map(PathBuilder::from_rect) {
                if annotation.style.fill {
                    pixmap.fill_path(&path, &paint, FillRule::Winding, identity, None);
                }
                pixmap.stroke_path(
                    &path,
                    &paint,
                    &stroke_for(width, LineCap::Butt),
                    identity,
                    None,
                );
            }
        }
        Shape::Ellipse { a, b } => {
            if let Some(path) = sk_rect(*a, *b).and_then(PathBuilder::from_oval) {
                if annotation.style.fill {
                    pixmap.fill_path(&path, &paint, FillRule::Winding, identity, None);
                }
                pixmap.stroke_path(
                    &path,
                    &paint,
                    &stroke_for(width, LineCap::Butt),
                    identity,
                    None,
                );
            }
        }
        Shape::Pen { points } | Shape::Highlight { points } => {
            draw_freehand(pixmap, points, &paint, width)
        }
        Shape::Text { pos, text } => draw_text(
            pixmap,
            *pos,
            text,
            annotation.text_size(),
            annotation.style.color,
        ),
    }
}

fn draw_freehand(pixmap: &mut Pixmap, points: &[Pos2], paint: &Paint<'_>, width: f32) {
    let identity = Transform::identity();
    match points {
        [] => {}
        [only] => {
            // Un solo punto: un círculo del diámetro del trazo.
            let radius = width.max(1.0) / 2.0;
            if let Some(path) = SkRect::from_ltrb(
                only.x - radius,
                only.y - radius,
                only.x + radius,
                only.y + radius,
            )
            .and_then(PathBuilder::from_oval)
            {
                pixmap.fill_path(&path, paint, FillRule::Winding, identity, None);
            }
        }
        _ => {
            if let Some(path) = polyline_path(points, false) {
                pixmap.stroke_path(
                    &path,
                    paint,
                    &stroke_for(width, LineCap::Round),
                    identity,
                    None,
                );
            }
        }
    }
}

/// Dibuja texto (varias líneas) mezclando la cobertura de cada glifo.
fn draw_text(pixmap: &mut Pixmap, pos: Pos2, text: &str, size: f32, color: Color32) {
    let Some(font) = annotation_font() else {
        return;
    };
    let scale = font
        .pt_to_px_scale(size)
        .unwrap_or(ab_glyph::PxScale::from(size));
    let scaled = font.as_scaled(scale);
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let (width, height) = (pixmap.width() as i64, pixmap.height() as i64);
    let step = line_height(size);
    let data = pixmap.pixels_mut();
    for (row, line) in text.lines().enumerate() {
        let baseline_y = pos.y + row as f32 * step + scaled.ascent();
        let mut caret = pos.x;
        let mut previous = None;
        for ch in line.chars() {
            let id = scaled.glyph_id(ch);
            if let Some(prev) = previous {
                caret += scaled.kern(prev, id);
            }
            let glyph = id.with_scale_and_position(scale, ab_glyph::point(caret, baseline_y));
            caret += scaled.h_advance(id);
            previous = Some(id);
            let Some(outlined) = font.outline_glyph(glyph) else {
                continue;
            };
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, coverage| {
                let x = bounds.min.x as i64 + i64::from(gx);
                let y = bounds.min.y as i64 + i64::from(gy);
                if x < 0 || y < 0 || x >= width || y >= height {
                    return;
                }
                let src_a = (f32::from(a) * coverage).round() as u32;
                if src_a == 0 {
                    return;
                }
                let index = (y * width + x) as usize;
                let dst = data[index];
                let inv = 255 - src_a;
                let blend = |src: u8, dst: u8| -> u8 {
                    let premul = mul255(u32::from(src), src_a) + mul255(u32::from(dst), inv);
                    premul.min(255) as u8
                };
                let out_a = (src_a + mul255(u32::from(dst.alpha()), inv)).min(255) as u8;
                if let Some(pixel) = tiny_skia::PremultipliedColorU8::from_rgba(
                    blend(r, dst.red()),
                    blend(g, dst.green()),
                    blend(b, dst.blue()),
                    out_a,
                ) {
                    data[index] = pixel;
                }
            });
        }
    }
}

fn mul255(a: u32, b: u32) -> u32 {
    (a * b + 127) / 255
}

/// Superpone el lienzo (premultiplicado) sobre la imagen base.
fn composite(base: &RgbaImage, overlay: &Pixmap) -> RgbaImage {
    let mut out = base.clone();
    for (pixel, over) in out.pixels_mut().zip(overlay.pixels()) {
        let over_a = u32::from(over.alpha());
        if over_a == 0 {
            continue;
        }
        let inv = 255 - over_a;
        let base_a = u32::from(pixel[3]);
        let out_a = over_a + mul255(base_a, inv);
        let channel = |over_c: u8, base_c: u8| -> u8 {
            let premul = u32::from(over_c) + mul255(mul255(u32::from(base_c), base_a), inv);
            ((premul * 255 + out_a / 2) / out_a.max(1)).min(255) as u8
        };
        *pixel = image::Rgba([
            channel(over.red(), pixel[0]),
            channel(over.green(), pixel[1]),
            channel(over.blue(), pixel[2]),
            out_a.min(255) as u8,
        ]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::annotations::Style;
    use image::Rgba;

    fn white(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_pixel(width, height, Rgba([255, 255, 255, 255]))
    }

    fn style(color: Color32, fill: bool) -> Style {
        Style {
            color,
            width: 4.0,
            fill,
        }
    }

    fn rect_annotation(fill: bool) -> Annotation {
        Annotation::new(
            1,
            Shape::Rect {
                a: Pos2::new(10.0, 10.0),
                b: Pos2::new(50.0, 40.0),
            },
            style(Color32::from_rgb(255, 0, 0), fill),
        )
    }

    #[test]
    fn flatten_without_annotations_returns_identical_image() {
        let base = white(8, 8);
        assert_eq!(flatten(&base, &[]), base);
    }

    #[test]
    fn filled_rect_paints_its_interior() {
        let out = flatten(&white(64, 64), &[rect_annotation(true)]);
        assert_eq!(out.get_pixel(30, 25), &Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn unfilled_rect_leaves_interior_untouched() {
        let out = flatten(&white(64, 64), &[rect_annotation(false)]);
        assert_eq!(out.get_pixel(30, 25), &Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn unfilled_rect_paints_its_border() {
        let out = flatten(&white(64, 64), &[rect_annotation(false)]);
        assert_eq!(out.get_pixel(10, 25), &Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn pixels_outside_annotation_are_unchanged() {
        let out = flatten(&white(64, 64), &[rect_annotation(true)]);
        assert_eq!(out.get_pixel(60, 60), &Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn flatten_keeps_image_dimensions() {
        let out = flatten(&white(64, 48), &[rect_annotation(true)]);
        assert_eq!((out.width(), out.height()), (64, 48));
    }

    #[test]
    fn highlighter_blends_with_background() {
        let highlight = Annotation::new(
            2,
            Shape::Highlight {
                points: vec![Pos2::new(5.0, 30.0), Pos2::new(60.0, 30.0)],
            },
            style(Color32::from_rgb(255, 255, 0), false),
        );
        let out = flatten(&white(64, 64), &[highlight]);
        let pixel = out.get_pixel(30, 30);
        assert!(
            pixel[0] == 255 && pixel[1] == 255 && pixel[2] < 200,
            "píxel mezclado: {pixel:?}"
        );
    }

    #[test]
    fn annotation_over_transparent_pixel_keeps_alpha() {
        let transparent = RgbaImage::from_pixel(64, 64, Rgba([0, 0, 0, 0]));
        let out = flatten(&transparent, &[rect_annotation(true)]);
        assert_eq!(out.get_pixel(30, 25), &Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn ellipse_fill_paints_center_but_not_corner() {
        let ellipse = Annotation::new(
            3,
            Shape::Ellipse {
                a: Pos2::new(0.0, 0.0),
                b: Pos2::new(60.0, 40.0),
            },
            style(Color32::BLUE, true),
        );
        let out = flatten(&white(64, 64), &[ellipse]);
        assert_eq!(
            (out.get_pixel(30, 20), out.get_pixel(1, 1)),
            (&Rgba([0, 0, 255, 255]), &Rgba([255, 255, 255, 255]))
        );
    }

    #[test]
    fn arrow_paints_pixels_along_the_shaft() {
        let arrow = Annotation::new(
            4,
            Shape::Arrow {
                a: Pos2::new(5.0, 32.0),
                b: Pos2::new(59.0, 32.0),
            },
            style(Color32::BLACK, false),
        );
        let out = flatten(&white(64, 64), &[arrow]);
        assert_eq!(out.get_pixel(20, 32), &Rgba([0, 0, 0, 255]));
    }

    #[test]
    fn pen_with_one_point_draws_a_dot() {
        let pen = Annotation::new(
            5,
            Shape::Pen {
                points: vec![Pos2::new(30.0, 30.0)],
            },
            style(Color32::BLACK, false),
        );
        let out = flatten(&white(64, 64), &[pen]);
        assert_eq!(out.get_pixel(30, 30), &Rgba([0, 0, 0, 255]));
    }

    #[test]
    fn text_darkens_some_pixels_inside_its_box() {
        let text = Annotation::new(
            6,
            Shape::Text {
                pos: Pos2::new(4.0, 4.0),
                text: "HHH".to_owned(),
            },
            Style {
                color: Color32::BLACK,
                width: 5.0,
                fill: false,
            },
        );
        let out = flatten(&white(120, 60), &[text]);
        assert!(out.pixels().any(|p| p[0] < 100));
    }

    #[test]
    fn annotations_are_clipped_to_image_bounds() {
        let big = Annotation::new(
            7,
            Shape::Rect {
                a: Pos2::new(-100.0, -100.0),
                b: Pos2::new(500.0, 500.0),
            },
            style(Color32::BLACK, true),
        );
        let out = flatten(&white(16, 16), &[big]);
        assert_eq!(out.get_pixel(8, 8), &Rgba([0, 0, 0, 255]));
    }
}
