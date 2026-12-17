//! Redimensionado: conversión px ↔ cm ↔ %, bloqueo de proporción y remuestreo Lanczos3.

use image::RgbaImage;
use image::imageops::{self, FilterType};

use super::aspect::AspectPreset;

pub const CM_PER_INCH: f64 = 2.54;
pub const DEFAULT_DPI: f64 = 96.0;
/// Lado máximo permitido para evitar agotar la memoria.
pub const MAX_SIDE_PX: u32 = 30_000;
/// Total de píxeles máximo permitido tras redimensionar.
pub const MAX_TOTAL_PIXELS: u64 = 200_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Unit {
    #[default]
    Px,
    Cm,
    Percent,
}

impl Unit {
    pub const ALL: [Self; 3] = [Self::Px, Self::Cm, Self::Percent];

    pub fn label(self) -> &'static str {
        match self {
            Self::Px => "px",
            Self::Cm => "cm",
            Self::Percent => "%",
        }
    }
}

pub fn px_to_cm(px: f64, dpi: f64) -> f64 {
    px / dpi * CM_PER_INCH
}

pub fn cm_to_px(cm: f64, dpi: f64) -> f64 {
    cm / CM_PER_INCH * dpi
}

/// Convierte un valor en `unit` a píxeles, dado el tamaño original del eje.
pub fn to_px(value: f64, unit: Unit, dpi: f64, original_px: u32) -> f64 {
    match unit {
        Unit::Px => value,
        Unit::Cm => cm_to_px(value, dpi),
        Unit::Percent => value / 100.0 * f64::from(original_px),
    }
}

/// Convierte píxeles a `unit`, dado el tamaño original del eje.
pub fn from_px(px: f64, unit: Unit, dpi: f64, original_px: u32) -> f64 {
    match unit {
        Unit::Px => px,
        Unit::Cm => px_to_cm(px, dpi),
        Unit::Percent => px / f64::from(original_px.max(1)) * 100.0,
    }
}

/// Estado editable del diálogo de redimensionado.
#[derive(Debug, Clone, PartialEq)]
pub struct ResizeState {
    original_width: u32,
    original_height: u32,
    pub unit: Unit,
    pub dpi: f64,
    pub lock_aspect: bool,
    /// Proporción ancho/alto que se conserva con el bloqueo activo.
    aspect: f64,
    pub width: f64,
    pub height: f64,
}

impl ResizeState {
    pub fn new(width: u32, height: u32) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        Self {
            original_width: width,
            original_height: height,
            unit: Unit::Px,
            dpi: DEFAULT_DPI,
            lock_aspect: true,
            aspect: f64::from(width) / f64::from(height),
            width: f64::from(width),
            height: f64::from(height),
        }
    }

    pub fn original_size(&self) -> (u32, u32) {
        (self.original_width, self.original_height)
    }

    fn width_px(&self) -> f64 {
        to_px(self.width, self.unit, self.dpi, self.original_width)
    }

    fn height_px(&self) -> f64 {
        to_px(self.height, self.unit, self.dpi, self.original_height)
    }

    fn set_width_px(&mut self, px: f64) {
        self.width = from_px(px, self.unit, self.dpi, self.original_width);
    }

    fn set_height_px(&mut self, px: f64) {
        self.height = from_px(px, self.unit, self.dpi, self.original_height);
    }

    /// Cambia la unidad conservando el tamaño real en píxeles.
    pub fn set_unit(&mut self, unit: Unit) {
        let (w, h) = (self.width_px(), self.height_px());
        self.unit = unit;
        self.set_width_px(w);
        self.set_height_px(h);
    }

    /// Cambia el DPI conservando el tamaño en píxeles (solo afecta a cm).
    pub fn set_dpi(&mut self, dpi: f64) {
        let (w, h) = (self.width_px(), self.height_px());
        self.dpi = dpi.clamp(1.0, 4800.0);
        self.set_width_px(w);
        self.set_height_px(h);
    }

    /// Debe llamarse tras editar `width` desde la interfaz.
    pub fn width_edited(&mut self) {
        if self.lock_aspect {
            let h = self.width_px() / self.aspect;
            self.set_height_px(h);
        }
    }

    /// Debe llamarse tras editar `height` desde la interfaz.
    pub fn height_edited(&mut self) {
        if self.lock_aspect {
            let w = self.height_px() * self.aspect;
            self.set_width_px(w);
        }
    }

    /// Activa o desactiva el bloqueo; al activarlo fija la proporción actual.
    pub fn set_lock(&mut self, lock: bool) {
        self.lock_aspect = lock;
        if lock {
            let (w, h) = (self.width_px(), self.height_px());
            if w > 0.0 && h > 0.0 {
                self.aspect = w / h;
            }
        }
    }

    /// Aplica una proporción conservando el ancho actual.
    pub fn apply_preset(&mut self, preset: AspectPreset) {
        if let Some(ratio) = preset.ratio() {
            self.aspect = f64::from(ratio);
            self.lock_aspect = true;
            let h = self.width_px() / self.aspect;
            self.set_height_px(h);
        }
    }

    /// Restaura el tamaño original.
    pub fn reset(&mut self) {
        let (unit, dpi) = (self.unit, self.dpi);
        *self = Self::new(self.original_width, self.original_height);
        self.dpi = dpi;
        self.set_unit(unit);
    }

    /// Tamaño final en píxeles, validado.
    pub fn target_size(&self) -> Result<(u32, u32), String> {
        let (w, h) = (self.width_px().round(), self.height_px().round());
        if !(w.is_finite() && h.is_finite()) || w < 1.0 || h < 1.0 {
            return Err("El ancho y el alto deben ser de al menos 1 px.".to_owned());
        }
        if w > f64::from(MAX_SIDE_PX) || h > f64::from(MAX_SIDE_PX) {
            return Err(format!(
                "Cada lado puede tener como máximo {MAX_SIDE_PX} px."
            ));
        }
        // Ambos valores están en 1..=MAX_SIDE_PX, así que la conversión es exacta.
        let (w, h) = (w as u32, h as u32);
        if u64::from(w) * u64::from(h) > MAX_TOTAL_PIXELS {
            return Err("El resultado superaría los 200 megapíxeles.".to_owned());
        }
        Ok((w, h))
    }
}

/// Redimensiona con filtro Lanczos3.
pub fn resize_image(image: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    imageops::resize(image, width, height, FilterType::Lanczos3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_inch_at_96_dpi_is_96_px() {
        assert!((cm_to_px(2.54, 96.0) - 96.0).abs() < 1e-9);
    }

    #[test]
    fn ten_cm_at_300_dpi_is_about_1181_px() {
        assert_eq!(cm_to_px(10.0, 300.0).round() as u32, 1181);
    }

    #[test]
    fn px_to_cm_inverts_cm_to_px() {
        let px = cm_to_px(12.5, 150.0);
        assert!((px_to_cm(px, 150.0) - 12.5).abs() < 1e-9);
    }

    #[test]
    fn percent_converts_relative_to_original() {
        assert!((to_px(50.0, Unit::Percent, 96.0, 800) - 400.0).abs() < 1e-9);
    }

    #[test]
    fn locked_width_edit_updates_height_keeping_aspect() {
        let mut state = ResizeState::new(1000, 500);
        state.width = 400.0;
        state.width_edited();
        assert_eq!(state.target_size(), Ok((400, 200)));
    }

    #[test]
    fn locked_height_edit_updates_width_keeping_aspect() {
        let mut state = ResizeState::new(1000, 500);
        state.height = 100.0;
        state.height_edited();
        assert_eq!(state.target_size(), Ok((200, 100)));
    }

    #[test]
    fn unlocked_edit_leaves_other_side_untouched() {
        let mut state = ResizeState::new(1000, 500);
        state.set_lock(false);
        state.width = 300.0;
        state.width_edited();
        assert_eq!(state.target_size(), Ok((300, 500)));
    }

    #[test]
    fn switching_unit_keeps_pixel_size() {
        let mut state = ResizeState::new(960, 480);
        state.set_unit(Unit::Cm);
        state.set_unit(Unit::Px);
        assert_eq!(state.target_size(), Ok((960, 480)));
    }

    #[test]
    fn width_in_cm_uses_dpi() {
        let mut state = ResizeState::new(960, 480);
        state.set_unit(Unit::Cm);
        assert!((state.width - 25.4).abs() < 1e-9);
    }

    #[test]
    fn percent_resize_scales_both_sides() {
        let mut state = ResizeState::new(1000, 600);
        state.set_unit(Unit::Percent);
        state.width = 50.0;
        state.width_edited();
        assert_eq!(state.target_size(), Ok((500, 300)));
    }

    #[test]
    fn preset_sixteen_nine_sets_height_from_width() {
        let mut state = ResizeState::new(1600, 1600);
        state.apply_preset(AspectPreset::SixteenNine);
        assert_eq!(state.target_size(), Ok((1600, 900)));
    }

    #[test]
    fn preset_square_with_lock_keeps_square_on_width_edit() {
        let mut state = ResizeState::new(1600, 900);
        state.apply_preset(AspectPreset::Square);
        state.width = 500.0;
        state.width_edited();
        assert_eq!(state.target_size(), Ok((500, 500)));
    }

    #[test]
    fn zero_size_is_rejected() {
        let mut state = ResizeState::new(100, 100);
        state.set_lock(false);
        state.width = 0.2;
        assert!(state.target_size().is_err());
    }

    #[test]
    fn oversized_target_is_rejected() {
        let mut state = ResizeState::new(100, 100);
        state.set_lock(false);
        state.width = 40_000.0;
        assert!(state.target_size().is_err());
    }

    #[test]
    fn resize_image_produces_requested_size() {
        let image = RgbaImage::new(10, 10);
        let resized = resize_image(&image, 20, 5);
        assert_eq!((resized.width(), resized.height()), (20, 5));
    }

    #[test]
    fn reset_restores_original_size() {
        let mut state = ResizeState::new(640, 480);
        state.width = 100.0;
        state.width_edited();
        state.reset();
        assert_eq!(state.target_size(), Ok((640, 480)));
    }
}
