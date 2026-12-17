//! Geometría del recorte: asas, proporciones y conversión a píxeles.

use egui::{Pos2, Rect, Vec2};

use super::transform::PixelRect;

/// Lado mínimo del recorte en píxeles de imagen.
pub const MIN_CROP_SIDE: f32 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl Handle {
    pub const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Right,
        Self::BottomRight,
        Self::Bottom,
        Self::BottomLeft,
        Self::Left,
    ];

    /// Posición del asa sobre el rectángulo.
    pub fn position(self, rect: Rect) -> Pos2 {
        match self {
            Self::TopLeft => rect.left_top(),
            Self::Top => rect.center_top(),
            Self::TopRight => rect.right_top(),
            Self::Right => rect.right_center(),
            Self::BottomRight => rect.right_bottom(),
            Self::Bottom => rect.center_bottom(),
            Self::BottomLeft => rect.left_bottom(),
            Self::Left => rect.left_center(),
        }
    }

    fn is_corner(self) -> bool {
        matches!(
            self,
            Self::TopLeft | Self::TopRight | Self::BottomLeft | Self::BottomRight
        )
    }

    /// Signo (-1, 0, 1) del movimiento en cada eje.
    fn direction(self) -> (f32, f32) {
        match self {
            Self::TopLeft => (-1.0, -1.0),
            Self::Top => (0.0, -1.0),
            Self::TopRight => (1.0, -1.0),
            Self::Right => (1.0, 0.0),
            Self::BottomRight => (1.0, 1.0),
            Self::Bottom => (0.0, 1.0),
            Self::BottomLeft => (-1.0, 1.0),
            Self::Left => (-1.0, 0.0),
        }
    }
}

/// Asa del rectángulo que está a menos de `radius` del punto, la más cercana.
pub fn handle_at(rect: Rect, point: Pos2, radius: f32) -> Option<Handle> {
    Handle::ALL
        .into_iter()
        .map(|handle| (handle, handle.position(rect).distance(point)))
        .filter(|(_, distance)| *distance <= radius)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(handle, _)| handle)
}

/// Mueve `rect` dentro de `bounds` sin cambiar su tamaño.
pub fn shift_into(rect: Rect, bounds: Rect) -> Rect {
    let dx = if rect.min.x < bounds.min.x {
        bounds.min.x - rect.min.x
    } else if rect.max.x > bounds.max.x {
        bounds.max.x - rect.max.x
    } else {
        0.0
    };
    let dy = if rect.min.y < bounds.min.y {
        bounds.min.y - rect.min.y
    } else if rect.max.y > bounds.max.y {
        bounds.max.y - rect.max.y
    } else {
        0.0
    };
    rect.translate(Vec2::new(dx, dy))
}

/// Mayor rectángulo con proporción `ratio` (ancho/alto) centrado dentro de `rect`.
pub fn fit_aspect(rect: Rect, ratio: f32) -> Rect {
    let (mut width, mut height) = (rect.width(), rect.height());
    if width / height > ratio {
        width = height * ratio;
    } else {
        height = width / ratio;
    }
    Rect::from_center_size(rect.center(), Vec2::new(width, height))
}

/// Arrastra un asa hasta `pointer`, respetando límites, tamaño mínimo y proporción.
pub fn drag_handle(
    rect: Rect,
    handle: Handle,
    pointer: Pos2,
    aspect: Option<f32>,
    bounds: Rect,
) -> Rect {
    let pointer = pointer.clamp(bounds.min, bounds.max);
    match aspect {
        None => drag_free(rect, handle, pointer),
        Some(ratio) if handle.is_corner() => {
            drag_corner_locked(rect, handle, pointer, ratio, bounds)
        }
        Some(ratio) => drag_edge_locked(rect, handle, pointer, ratio, bounds),
    }
}

fn drag_free(rect: Rect, handle: Handle, pointer: Pos2) -> Rect {
    let (dx, dy) = handle.direction();
    let mut out = rect;
    if dx < 0.0 {
        out.min.x = pointer.x.min(rect.max.x - MIN_CROP_SIDE);
    } else if dx > 0.0 {
        out.max.x = pointer.x.max(rect.min.x + MIN_CROP_SIDE);
    }
    if dy < 0.0 {
        out.min.y = pointer.y.min(rect.max.y - MIN_CROP_SIDE);
    } else if dy > 0.0 {
        out.max.y = pointer.y.max(rect.min.y + MIN_CROP_SIDE);
    }
    out
}

fn drag_corner_locked(rect: Rect, handle: Handle, pointer: Pos2, ratio: f32, bounds: Rect) -> Rect {
    let (sx, sy) = handle.direction();
    let anchor = Pos2::new(
        if sx > 0.0 { rect.min.x } else { rect.max.x },
        if sy > 0.0 { rect.min.y } else { rect.max.y },
    );
    let dx = ((pointer.x - anchor.x) * sx).max(MIN_CROP_SIDE);
    let dy = ((pointer.y - anchor.y) * sy).max(MIN_CROP_SIDE);
    let mut width = dx.max(dy * ratio);
    let room_x = if sx > 0.0 {
        bounds.max.x - anchor.x
    } else {
        anchor.x - bounds.min.x
    };
    let room_y = if sy > 0.0 {
        bounds.max.y - anchor.y
    } else {
        anchor.y - bounds.min.y
    };
    width = width.min(room_x).min(room_y * ratio);
    let height = width / ratio;
    let corner = Pos2::new(anchor.x + sx * width, anchor.y + sy * height);
    Rect::from_two_pos(anchor, corner)
}

fn drag_edge_locked(rect: Rect, handle: Handle, pointer: Pos2, ratio: f32, bounds: Rect) -> Rect {
    let (dx, dy) = handle.direction();
    let horizontal = dx != 0.0;
    let (mut width, mut height) = if horizontal {
        let edge = if dx > 0.0 { rect.min.x } else { rect.max.x };
        let width = ((pointer.x - edge) * dx).max(MIN_CROP_SIDE);
        (width, width / ratio)
    } else {
        let edge = if dy > 0.0 { rect.min.y } else { rect.max.y };
        let height = ((pointer.y - edge) * dy).max(MIN_CROP_SIDE);
        (height * ratio, height)
    };
    if height > bounds.height() {
        height = bounds.height();
        width = height * ratio;
    }
    if width > bounds.width() {
        width = bounds.width();
        height = width / ratio;
    }
    let out = if horizontal {
        let (min_x, max_x) = if dx > 0.0 {
            (rect.min.x, rect.min.x + width)
        } else {
            (rect.max.x - width, rect.max.x)
        };
        let cy = rect.center().y;
        Rect::from_min_max(
            Pos2::new(min_x, cy - height / 2.0),
            Pos2::new(max_x, cy + height / 2.0),
        )
    } else {
        let (min_y, max_y) = if dy > 0.0 {
            (rect.min.y, rect.min.y + height)
        } else {
            (rect.max.y - height, rect.max.y)
        };
        let cx = rect.center().x;
        Rect::from_min_max(
            Pos2::new(cx - width / 2.0, min_y),
            Pos2::new(cx + width / 2.0, max_y),
        )
    };
    shift_into(out, bounds)
}

/// Selección nueva anclada en `anchor` y arrastrada hasta `pointer`.
pub fn new_selection(anchor: Pos2, pointer: Pos2, aspect: Option<f32>, bounds: Rect) -> Rect {
    let pointer = pointer.clamp(bounds.min, bounds.max);
    let Some(ratio) = aspect else {
        return Rect::from_two_pos(anchor, pointer);
    };
    let handle = match (pointer.x >= anchor.x, pointer.y >= anchor.y) {
        (true, true) => Handle::BottomRight,
        (false, true) => Handle::BottomLeft,
        (true, false) => Handle::TopRight,
        (false, false) => Handle::TopLeft,
    };
    drag_corner_locked(
        Rect::from_min_max(anchor, anchor),
        handle,
        pointer,
        ratio,
        bounds,
    )
}

/// Convierte un rectángulo de imagen a píxeles enteros dentro de `width` x `height`.
pub fn to_pixel_rect(rect: Rect, width: u32, height: u32) -> Option<PixelRect> {
    let max_x = width as f32;
    let max_y = height as f32;
    let x0 = rect.min.x.clamp(0.0, max_x).round();
    let y0 = rect.min.y.clamp(0.0, max_y).round();
    let x1 = rect.max.x.clamp(0.0, max_x).round();
    let y1 = rect.max.y.clamp(0.0, max_y).round();
    if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
        return None;
    }
    Some(PixelRect {
        x: x0 as u32,
        y: y0 as u32,
        width: (x1 - x0) as u32,
        height: (y1 - y0) as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0))
    }

    #[test]
    fn fit_aspect_produces_requested_ratio() {
        let fitted = fit_aspect(bounds(), 1.0);
        assert!((fitted.width() / fitted.height() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn fit_aspect_stays_inside_source_rect() {
        let fitted = fit_aspect(bounds(), 16.0 / 9.0);
        assert!(bounds().contains_rect(fitted));
    }

    #[test]
    fn free_drag_moves_only_the_dragged_edge() {
        let rect = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(200.0, 200.0));
        let dragged = drag_handle(rect, Handle::Right, Pos2::new(250.0, 10.0), None, bounds());
        assert_eq!(
            dragged,
            Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(250.0, 200.0))
        );
    }

    #[test]
    fn free_drag_cannot_leave_bounds() {
        let rect = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(200.0, 200.0));
        let dragged = drag_handle(
            rect,
            Handle::BottomRight,
            Pos2::new(900.0, 900.0),
            None,
            bounds(),
        );
        assert_eq!(dragged.max, Pos2::new(400.0, 300.0));
    }

    #[test]
    fn free_drag_keeps_minimum_size() {
        let rect = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(200.0, 200.0));
        let dragged = drag_handle(rect, Handle::Right, Pos2::new(50.0, 150.0), None, bounds());
        assert!(dragged.width() >= MIN_CROP_SIDE);
    }

    #[test]
    fn locked_corner_drag_keeps_ratio() {
        let rect = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(200.0, 200.0));
        let dragged = drag_handle(
            rect,
            Handle::BottomRight,
            Pos2::new(300.0, 220.0),
            Some(2.0),
            bounds(),
        );
        assert!((dragged.width() / dragged.height() - 2.0).abs() < 1e-4);
    }

    #[test]
    fn locked_corner_drag_stays_in_bounds() {
        let rect = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(200.0, 200.0));
        let dragged = drag_handle(
            rect,
            Handle::BottomRight,
            Pos2::new(900.0, 900.0),
            Some(2.0),
            bounds(),
        );
        assert!(bounds().contains_rect(dragged));
    }

    #[test]
    fn locked_edge_drag_keeps_ratio_and_bounds() {
        let rect = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(200.0, 200.0));
        let dragged = drag_handle(
            rect,
            Handle::Right,
            Pos2::new(390.0, 150.0),
            Some(1.0),
            bounds(),
        );
        assert!(
            bounds().contains_rect(dragged) && (dragged.width() - dragged.height()).abs() < 1e-3
        );
    }

    #[test]
    fn pixel_rect_rounds_and_clamps() {
        let rect = Rect::from_min_max(Pos2::new(-5.0, 1.4), Pos2::new(10.6, 99.0));
        assert_eq!(
            to_pixel_rect(rect, 20, 50),
            Some(PixelRect {
                x: 0,
                y: 1,
                width: 11,
                height: 49
            })
        );
    }

    #[test]
    fn pixel_rect_rejects_empty_selection() {
        let rect = Rect::from_min_max(Pos2::new(5.0, 5.0), Pos2::new(5.2, 9.0));
        assert_eq!(to_pixel_rect(rect, 20, 20), None);
    }

    #[test]
    fn handle_at_finds_nearest_handle() {
        let rect = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(100.0, 100.0));
        assert_eq!(
            handle_at(rect, Pos2::new(98.0, 3.0), 10.0),
            Some(Handle::TopRight)
        );
    }

    #[test]
    fn handle_at_returns_none_when_far() {
        let rect = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(100.0, 100.0));
        assert_eq!(handle_at(rect, Pos2::new(50.0, 50.0), 10.0), None);
    }
}
