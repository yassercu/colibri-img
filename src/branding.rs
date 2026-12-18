//! Identidad visual: nombre, logo e icono de ventana.

use std::sync::Arc;

use image::RgbaImage;

use crate::icon_art::square_icon;

pub const APP_NAME: &str = "Colibri IMG";
const LOGO_BYTES: &[u8] = include_bytes!("../assets/logo.png");
/// Lado del icono de ventana (cuadrado). Alto para que se vea nítido en pantallas de alta densidad.
const ICON_SIDE: u32 = 256;

/// Decodifica el logo embebido.
pub fn logo_image() -> Option<RgbaImage> {
    image::load_from_memory(LOGO_BYTES)
        .ok()
        .map(|img| img.into_rgba8())
}

/// Icono de la ventana; `None` si el logo no se pudo decodificar.
pub fn window_icon() -> Option<Arc<egui::IconData>> {
    let logo = logo_image()?;
    let icon = square_icon(&logo, ICON_SIDE);
    Some(Arc::new(egui::IconData {
        rgba: icon.into_raw(),
        width: ICON_SIDE,
        height: ICON_SIDE,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_logo_decodes() {
        assert!(logo_image().is_some());
    }

    #[test]
    fn window_icon_buffer_matches_dimensions() {
        let icon = window_icon().expect("el logo debe decodificarse");
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
    }
}
