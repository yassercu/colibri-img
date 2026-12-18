//! Colibri IMG: visor y editor de imágenes rápido para Windows.
#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]

mod app;
mod bar;
mod branding;
mod cli;
mod context_menu;
mod diagnostics;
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
mod install;
mod jpeg_fast;
mod loader;
mod lru;
mod os_actions;
mod panels;
mod pixels;
mod renderer;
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
mod welcome;
mod window_chrome;

use std::any::Any;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use renderer::RendererKind;

/// Si la ventana falla antes de este tiempo se prueba el siguiente motor gráfico; pasado, se
/// considera un fallo en uso normal y no se relanza.
const FALLBACK_WINDOW: Duration = Duration::from_secs(20);

fn main() -> ExitCode {
    diagnostics::install_panic_hook();
    trace::init();
    let started = Instant::now();
    // Windows pasa la ruta como primer argumento al usar «Abrir con» o la asociación `"%1"`.
    match cli::parse(std::env::args_os().skip(1)) {
        command @ (cli::Command::Install(_) | cli::Command::Uninstall) => {
            install::command::run(&command)
        }
        cli::Command::Open(initial) => run_gui(initial, started),
    }
}

/// Abre la aplicación con el primer motor gráfico disponible; si no arranca, lo reintenta con
/// el siguiente y, si ninguno funciona, muestra el motivo en un cuadro de diálogo.
fn run_gui(initial: Option<PathBuf>, started: Instant) -> ExitCode {
    let env = std::env::var(renderer::RENDERER_ENV).ok();
    let chain = renderer::startup_chain(env.as_deref(), renderer::load_saved());
    let Some((&kind, fallbacks)) = chain.split_first() else {
        diagnostics::report_fatal("ARRANQUE", "no hay ningún motor gráfico disponible");
        return ExitCode::FAILURE;
    };
    diagnostics::set_fallback_available(!fallbacks.is_empty());
    diagnostics::startup_log(&format!(
        "arranque de la versión {}: motor {}, reserva [{}]",
        env!("CARGO_PKG_VERSION"),
        kind.id(),
        renderer::chain_to_env(fallbacks)
    ));
    let first_run = install::first_run_pending();

    let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
        open_window(kind, initial.clone(), first_run)
    }));
    let failure = match outcome {
        Ok(Ok(())) => {
            diagnostics::startup_log("la aplicación se cerró con normalidad");
            return ExitCode::SUCCESS;
        }
        Ok(Err(error)) => error.to_string(),
        Err(payload) => panic_text(payload.as_ref()),
    };
    handle_failure(kind, fallbacks, &failure, started, initial.as_deref())
}

/// Reintenta con el motor siguiente o, sin más opciones, informa al usuario.
fn handle_failure(
    kind: RendererKind,
    fallbacks: &[RendererKind],
    failure: &str,
    started: Instant,
    initial: Option<&std::path::Path>,
) -> ExitCode {
    let context = format!("El motor gráfico «{}» falló", kind.id());
    if !fallbacks.is_empty() && started.elapsed() < FALLBACK_WINDOW {
        diagnostics::record_crash(&context, failure);
        match relaunch_with(fallbacks, initial) {
            Ok(code) => return code,
            Err(error) => {
                let detail = format!("{failure} (y no se pudo reintentar: {error})");
                diagnostics::report_fatal(&context, &detail);
                return ExitCode::FAILURE;
            }
        }
    }
    diagnostics::report_fatal(&context, failure);
    ExitCode::FAILURE
}

/// Vuelve a ejecutar este programa con los motores que quedan y espera a que termine.
fn relaunch_with(
    chain: &[RendererKind],
    initial: Option<&std::path::Path>,
) -> std::io::Result<ExitCode> {
    let mut command = std::process::Command::new(std::env::current_exe()?);
    if let Some(image) = initial {
        command.arg(image);
    }
    command.env(renderer::RENDERER_ENV, renderer::chain_to_env(chain));
    let status = command.status()?;
    Ok(ExitCode::from(
        status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .unwrap_or(1),
    ))
}

fn panic_text(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "pánico sin mensaje".to_owned())
}

fn open_window(kind: RendererKind, initial: Option<PathBuf>, first_run: bool) -> eframe::Result {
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
    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    renderer::configure(kind, &mut options);
    eframe::run_native(
        branding::APP_NAME,
        options,
        Box::new(move |cc| {
            // Solo se llega aquí si la ventana y el motor gráfico se crearon bien.
            renderer::remember(kind);
            diagnostics::startup_log(&format!("ventana creada con el motor {}", kind.id()));
            Ok(Box::new(app::ColibriApp::new(cc, initial, first_run)))
        }),
    )
}
