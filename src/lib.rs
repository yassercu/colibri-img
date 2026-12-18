//! Colibri IMG: visor y editor rápido de imágenes para Windows.
//!
//! La lógica vive en esta biblioteca para poder probarla desde `tests/`; el ejecutable
//! (`src/main.rs`) solo contiene el arranque de la ventana y la selección del motor gráfico.

pub mod app;
pub mod bar;
pub mod branding;
pub mod cli;
pub mod context_menu;
pub mod decoders;
pub mod diagnostics;
pub mod dialogs;
pub mod editor;
pub mod error;
pub mod escape;
pub mod export;
pub mod file_info;
pub mod floatbar;
pub mod folder;
pub mod formats;
pub mod gallery;
pub mod icon_art;
pub mod icons;
pub mod install;
pub mod jpeg_fast;
pub mod loader;
pub mod lru;
pub mod os_actions;
pub mod panels;
pub mod pixels;
pub mod renderer;
pub mod settings;
pub mod shell_dialog;
pub mod shell_integration;
pub mod shortcuts;
pub mod startup;
pub mod strings;
pub mod tasks;
pub mod textures;
pub mod theme;
pub mod thumb_cache;
pub mod toast;
pub mod trace;
pub mod update;
pub mod viewer;
pub mod welcome;
pub mod wic;
pub mod window_chrome;
