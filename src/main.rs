//! Colibri IMG: visor y editor de imágenes rápido para Windows.
#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]

mod app;
mod bar;
mod branding;
mod context_menu;
mod dialogs;
mod editor;
mod error;
mod escape;
mod export;
mod file_info;
mod floatbar;
mod folder;
mod gallery;
mod icon_art;
mod icons;
mod jpeg_fast;
mod loader;
mod lru;
mod os_actions;
mod panels;
mod pixels;
mod settings;
mod shell_dialog;
mod shell_integration;
mod shortcuts;
mod strings;
mod tasks;
mod textures;
mod theme;
mod thumb_cache;
mod toast;
mod trace;
mod viewer;
mod window_chrome;

use std::path::PathBuf;

fn main() -> eframe::Result {
    trace::init();
    // Windows pasa la ruta como primer argumento al usar «Abrir con».
    let initial = std::env::args_os().nth(1).map(PathBuf::from);

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(branding::APP_NAME)
        .with_app_id("colibri-img")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([800.0, 480.0])
        // Sin barra de título nativa: el título y los botones los dibuja la app.
        .with_decorations(false)
        .with_drag_and_drop(true);
    if let Some(icon) = branding::window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        branding::APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(app::ColibriApp::new(cc, initial)))),
    )
}
