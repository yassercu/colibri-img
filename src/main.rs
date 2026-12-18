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
mod startup;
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
use std::ffi::OsString;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use renderer::RendererKind;

/// Si la ventana falla antes de este tiempo se prueba el siguiente motor gráfico; pasado, se
/// considera un fallo en uso normal y no se relanza.
const FALLBACK_WINDOW: Duration = Duration::from_secs(20);

fn main() -> ExitCode {
    // Primera línea, antes de cualquier otra cosa: si este archivo no aparece, Windows o el
    // antivirus bloquearon el exe antes de ejecutarlo (no es un fallo de la aplicación).
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    startup::log_entry(&args);
    diagnostics::install_panic_hook();
    trace::init();
    let started = Instant::now();
    // Windows pasa la ruta como primer argumento al usar «Abrir con» o la asociación `"%1"`.
    match cli::parse(args.iter().cloned()) {
        command @ (cli::Command::Install(_) | cli::Command::Uninstall) => {
            install::command::run(&command)
        }
        cli::Command::Diagnose => startup::diagnose(),
        cli::Command::Safe(initial) => run_gui(initial, started, &args, Some("wgpu-warp")),
        cli::Command::Open(initial) => run_gui(initial, started, &args, None),
    }
}

/// Abre la aplicación con el primer motor gráfico disponible; si no arranca, lo reintenta con
/// el siguiente y, si ninguno funciona, muestra el motivo en un cuadro de diálogo.
fn run_gui(
    initial: Option<PathBuf>,
    started: Instant,
    args: &[OsString],
    forced: Option<&str>,
) -> ExitCode {
    let env = std::env::var(renderer::RENDERER_ENV).ok();
    let selected = forced.map(str::to_owned).or(env);
    let chain = renderer::startup_chain(selected.as_deref(), renderer::load_saved());
    let Some((&kind, _)) = chain.split_first() else {
        diagnostics::report_fatal("ARRANQUE", "no hay ningún motor gráfico disponible");
        return ExitCode::FAILURE;
    };
    let fallbacks = startup::remaining_chain(&chain);
    diagnostics::startup_log_detail(&format!("motor forzado: {selected:?}"));
    diagnostics::set_fallback_available(!fallbacks.is_empty());
    diagnostics::startup_log(&format!(
        "cadena de motores: [{}] (actual {}, reserva [{}])",
        renderer::chain_to_env(&chain),
        kind.id(),
        renderer::chain_to_env(fallbacks)
    ));
    let first_run = install::first_run_pending();
    diagnostics::startup_log_detail(&format!("diálogo de bienvenida pendiente: {first_run}"));

    startup::arm_watchdog();
    startup::spawn_watchdog(kind, fallbacks, args);
    diagnostics::startup_log(&format!("antes de run_native (motor {})", kind.id()));

    let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
        open_window(kind, initial.clone(), first_run)
    }));
    startup::disarm_watchdog();
    let failure = match outcome {
        Ok(Ok(())) => {
            diagnostics::startup_log("la aplicación se cerró con normalidad");
            return ExitCode::SUCCESS;
        }
        Ok(Err(error)) => {
            let text = error.to_string();
            diagnostics::startup_log(&format!("error con el motor {}: {text}", kind.id()));
            text
        }
        Err(payload) => {
            let text = panic_text(payload.as_ref());
            diagnostics::startup_log(&format!("pánico con el motor {}: {text}", kind.id()));
            text
        }
    };
    handle_failure(kind, fallbacks, &failure, started, args)
}

/// Reintenta con el motor siguiente o, sin más opciones, informa al usuario.
fn handle_failure(
    kind: RendererKind,
    fallbacks: &[RendererKind],
    failure: &str,
    started: Instant,
    args: &[OsString],
) -> ExitCode {
    let context = format!("El motor gráfico «{}» falló", kind.id());
    if !fallbacks.is_empty() && started.elapsed() < FALLBACK_WINDOW {
        diagnostics::record_crash(&context, failure);
        match startup::relaunch_with_chain(fallbacks, args) {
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
        .with_drag_and_drop(true)
        // Refuerza que la ventana se muestre y reciba el foco inicial (DWM / escritorio remoto).
        .with_visible(true)
        .with_active(true);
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
            diagnostics::startup_log(&format!("ventana creada (motor {})", kind.id()));
            Ok(Box::new(app::ColibriApp::new(cc, initial, first_run)))
        }),
    )
}
