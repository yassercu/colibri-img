//! Lógica de anclaje de la barra flotante (sin dibujo): posiciones, guía y borde más cercano.

use egui::{Align2, Pos2, Rect, Vec2, vec2};
use serde::{Deserialize, Serialize};

/// Distancia de la barra al borde de la ventana.
pub const BAR_MARGIN: f32 = 14.0;
/// Grosor de la guía que se muestra al arrastrar la barra.
pub const GUIDE_THICKNESS: f32 = 64.0;

/// Borde de la ventana al que está anclada la barra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarPosition {
    Top,
    #[default]
    Bottom,
    Left,
    Right,
}

impl BarPosition {
    /// En los laterales la barra se orienta en vertical.
    pub fn is_vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Top => "Arriba",
            Self::Bottom => "Abajo",
            Self::Left => "Izquierda",
            Self::Right => "Derecha",
        }
    }

    /// Alineación del área flotante dentro de la ventana.
    pub fn align(self) -> Align2 {
        match self {
            Self::Top => Align2::CENTER_TOP,
            Self::Bottom => Align2::CENTER_BOTTOM,
            Self::Left => Align2::LEFT_CENTER,
            Self::Right => Align2::RIGHT_CENTER,
        }
    }

    /// Desplazamiento desde el borde (hacia dentro de la ventana).
    pub fn offset(self) -> Vec2 {
        match self {
            Self::Top => vec2(0.0, BAR_MARGIN),
            Self::Bottom => vec2(0.0, -BAR_MARGIN),
            Self::Left => vec2(BAR_MARGIN, 0.0),
            Self::Right => vec2(-BAR_MARGIN, 0.0),
        }
    }

    /// Franja que indica dónde quedará anclada la barra.
    pub fn guide_rect(self, screen: Rect) -> Rect {
        let band = GUIDE_THICKNESS;
        match self {
            Self::Top => Rect::from_min_size(screen.min, vec2(screen.width(), band)),
            Self::Bottom => Rect::from_min_size(
                Pos2::new(screen.min.x, screen.max.y - band),
                vec2(screen.width(), band),
            ),
            Self::Left => Rect::from_min_size(screen.min, vec2(band, screen.height())),
            Self::Right => Rect::from_min_size(
                Pos2::new(screen.max.x - band, screen.min.y),
                vec2(band, screen.height()),
            ),
        }
    }
}

/// Borde más cercano a `point`. En un empate gana el inferior, luego el superior y los laterales.
pub fn nearest_edge(point: Pos2, screen: Rect) -> BarPosition {
    let candidates = [
        (BarPosition::Bottom, screen.max.y - point.y),
        (BarPosition::Top, point.y - screen.min.y),
        (BarPosition::Left, point.x - screen.min.x),
        (BarPosition::Right, screen.max.x - point.x),
    ];
    candidates
        .into_iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(BarPosition::Bottom, |(position, _)| position)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))
    }

    #[test]
    fn point_near_bottom_edge_anchors_bottom() {
        assert_eq!(
            nearest_edge(Pos2::new(500.0, 580.0), screen()),
            BarPosition::Bottom
        );
    }

    #[test]
    fn point_near_top_edge_anchors_top() {
        assert_eq!(
            nearest_edge(Pos2::new(500.0, 20.0), screen()),
            BarPosition::Top
        );
    }

    #[test]
    fn point_near_left_edge_anchors_left() {
        assert_eq!(
            nearest_edge(Pos2::new(30.0, 300.0), screen()),
            BarPosition::Left
        );
    }

    #[test]
    fn point_near_right_edge_anchors_right() {
        assert_eq!(
            nearest_edge(Pos2::new(960.0, 300.0), screen()),
            BarPosition::Right
        );
    }

    #[test]
    fn exact_center_prefers_bottom() {
        // Distancias: arriba 300, abajo 300, izquierda 500, derecha 500.
        assert_eq!(
            nearest_edge(Pos2::new(500.0, 300.0), screen()),
            BarPosition::Bottom
        );
    }

    #[test]
    fn point_outside_the_window_still_resolves_to_nearest_edge() {
        assert_eq!(
            nearest_edge(Pos2::new(2000.0, 300.0), screen()),
            BarPosition::Right
        );
    }

    #[test]
    fn only_side_positions_are_vertical() {
        let all = [
            BarPosition::Top,
            BarPosition::Bottom,
            BarPosition::Left,
            BarPosition::Right,
        ];
        let vertical: Vec<_> = all.into_iter().filter(|p| p.is_vertical()).collect();
        assert_eq!(vertical, vec![BarPosition::Left, BarPosition::Right]);
    }

    #[test]
    fn default_position_is_bottom() {
        assert_eq!(BarPosition::default(), BarPosition::Bottom);
    }

    #[test]
    fn offsets_point_into_the_window() {
        assert!(BarPosition::Bottom.offset().y < 0.0 && BarPosition::Right.offset().x < 0.0);
        assert!(BarPosition::Top.offset().y > 0.0 && BarPosition::Left.offset().x > 0.0);
    }

    #[test]
    fn guide_hugs_its_edge() {
        let guide = BarPosition::Bottom.guide_rect(screen());
        assert_eq!((guide.max.y, guide.width()), (600.0, 1000.0));
    }

    #[test]
    fn side_guide_spans_the_full_height() {
        assert_eq!(BarPosition::Left.guide_rect(screen()).height(), 600.0);
    }

    #[test]
    fn position_serializes_as_lowercase_name() {
        let json = serde_json::to_string(&BarPosition::Right).unwrap_or_default();
        assert_eq!(json, "\"right\"");
    }
}
