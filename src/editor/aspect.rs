//! Proporciones predefinidas para recortar y redimensionar.

/// Preajuste de proporción (ancho:alto).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AspectPreset {
    #[default]
    Free,
    Square,
    FourThree,
    SixteenNine,
    ThreeTwo,
}

impl AspectPreset {
    pub const ALL: [Self; 5] = [
        Self::Free,
        Self::Square,
        Self::FourThree,
        Self::SixteenNine,
        Self::ThreeTwo,
    ];

    /// Razón ancho/alto, o `None` si es libre.
    pub fn ratio(self) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::Square => Some(1.0),
            Self::FourThree => Some(4.0 / 3.0),
            Self::SixteenNine => Some(16.0 / 9.0),
            Self::ThreeTwo => Some(3.0 / 2.0),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Free => "Libre",
            Self::Square => "1:1",
            Self::FourThree => "4:3",
            Self::SixteenNine => "16:9",
            Self::ThreeTwo => "3:2",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_preset_has_no_ratio() {
        assert_eq!(AspectPreset::Free.ratio(), None);
    }

    #[test]
    fn sixteen_nine_ratio_is_correct() {
        let ratio = AspectPreset::SixteenNine.ratio().unwrap_or_default();
        assert!((ratio - 16.0 / 9.0).abs() < 1e-6);
    }

    #[test]
    fn every_fixed_preset_has_a_ratio() {
        let fixed = AspectPreset::ALL.iter().filter(|p| p.ratio().is_some());
        assert_eq!(fixed.count(), 4);
    }
}
