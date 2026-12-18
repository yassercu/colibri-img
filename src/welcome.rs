//! Diálogo de bienvenida del primer arranque: instala Colibri IMG para el usuario actual (sin
//! administrador) y abre la Configuración de Windows para que confirme la app predeterminada.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use egui::{Id, Modal, RichText, Ui, Vec2};

use crate::app::ColibriApp;
use crate::diagnostics;
use crate::dialogs::{Dialog, primary_button};
use crate::install::{self, InstallContext, InstallPaths, InstallReport};
use crate::shell_integration::{self, SettingsTarget};

/// Lado (px) con el que se dibuja el logo en el diálogo.
const LOGO_HEIGHT: f32 = 64.0;
const POLL_INTERVAL: Duration = Duration::from_millis(100);

type InstallResult = Result<InstallReport, String>;

/// Qué se muestra en cada momento.
enum Stage {
    /// Pregunta inicial.
    Ask,
    /// Instalando en segundo plano.
    Installing(Receiver<InstallResult>),
    /// Instalado: instrucciones para la Configuración de Windows.
    Done(Outcome),
    /// La instalación falló; el usuario decide si reintentar.
    Failed(String),
}

struct Outcome {
    report: InstallReport,
    settings: Result<SettingsTarget, String>,
    /// Hay una copia instalada distinta de la que se está ejecutando: conviene relanzarla.
    relaunch: bool,
}

/// Lo que el usuario pidió durante un fotograma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request {
    Install,
    Portable,
    Dismiss,
    Continue,
}

pub struct WelcomeState {
    /// Imagen con la que se abrió el programa; se reabre tras relanzar la copia instalada.
    initial: Option<PathBuf>,
    stage: Stage,
}

impl WelcomeState {
    pub fn new(initial: Option<PathBuf>) -> Self {
        Self {
            initial,
            stage: Stage::Ask,
        }
    }

    fn start_install(&mut self, ctx: &egui::Context) {
        let (sender, receiver) = mpsc::channel();
        let repaint = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("colibri-install".to_owned())
            .spawn(move || {
                // Si la ventana ya se cerró, nadie recibe el resultado; no hay nada que hacer.
                let _ = sender.send(run_install());
                repaint.request_repaint();
            });
        self.stage = match spawned {
            Ok(_) => Stage::Installing(receiver),
            Err(error) => Stage::Failed(format!("No se pudo iniciar la instalación: {error}")),
        };
    }

    /// Recoge el resultado de la instalación cuando llega.
    fn poll_install(&mut self, ctx: &egui::Context) {
        let Stage::Installing(receiver) = &self.stage else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(report)) => {
                let settings = shell_integration::open_default_apps_settings()
                    .map_err(|error| error.to_string());
                let relaunch = std::env::current_exe()
                    .is_ok_and(|current| !install::same_path(&current, &report.exe));
                self.stage = Stage::Done(Outcome {
                    report,
                    settings,
                    relaunch,
                });
            }
            Ok(Err(error)) => {
                self.stage = Stage::Failed(error);
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(POLL_INTERVAL),
            Err(TryRecvError::Disconnected) => {
                self.stage = Stage::Failed("La instalación se interrumpió.".to_owned());
            }
        }
    }
}

fn run_install() -> InstallResult {
    let exe = shell_integration::current_exe().map_err(|error| error.to_string())?;
    let context = InstallContext::live().map_err(|error| error.to_string())?;
    let result = install::install(&context, &exe).map_err(|error| error.to_string());
    match &result {
        Ok(report) => diagnostics::install_log(&format!(
            "Instalación correcta: {} (copiado: {})",
            report.exe.display(),
            report.copied
        )),
        Err(error) => diagnostics::install_log(&format!("Instalación fallida: {error}")),
    }
    result
}

impl ColibriApp {
    pub(crate) fn welcome_dialog(
        &mut self,
        ctx: &egui::Context,
        mut state: Box<WelcomeState>,
    ) -> Dialog {
        state.poll_install(ctx);
        let mut request = None;
        let logo = self.logo.clone();
        let modal = Modal::new(Id::unique("dialog_welcome")).show(ctx, |ui| {
            ui.set_width(480.0);
            welcome_header(ui, logo.as_ref());
            match &state.stage {
                Stage::Ask => ask_body(ui, &mut request),
                Stage::Installing(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Instalando Colibri IMG…");
                    });
                }
                Stage::Done(outcome) => done_body(ui, outcome, &mut request),
                Stage::Failed(error) => failed_body(ui, error, &mut request),
            }
        });
        // Esc o clic fuera solo cierran las pantallas finales: la pregunta inicial exige elegir.
        if modal.should_close() {
            match state.stage {
                Stage::Done(_) => request = Some(Request::Continue),
                Stage::Failed(_) => request = Some(Request::Dismiss),
                Stage::Ask | Stage::Installing(_) => {}
            }
        }
        match request {
            Some(Request::Install) => {
                state.start_install(ctx);
                Dialog::Welcome(state)
            }
            Some(Request::Portable) => {
                self.choose_portable();
                Dialog::None
            }
            Some(Request::Dismiss) => Dialog::None,
            Some(Request::Continue) => {
                self.finish_welcome(ctx, &state);
                Dialog::None
            }
            None => Dialog::Welcome(state),
        }
    }

    /// Guarda «solo portable» para no volver a preguntar.
    fn choose_portable(&mut self) {
        let result = InstallPaths::from_env().and_then(|paths| install::mark_portable(&paths));
        if let Err(error) = result {
            self.toasts.error(error.to_string());
        }
    }

    /// Tras instalar: relanza la copia instalada (con la imagen inicial) y cierra esta.
    fn finish_welcome(&mut self, ctx: &egui::Context, state: &WelcomeState) {
        let Stage::Done(outcome) = &state.stage else {
            return;
        };
        if !outcome.relaunch {
            return;
        }
        match install::launch(&outcome.report.exe, state.initial.as_deref()) {
            Ok(()) => self.close_now(ctx),
            Err(error) => self.toasts.error(format!(
                "No se pudo abrir la copia instalada ({error}). Puedes seguir con esta."
            )),
        }
    }
}

fn welcome_header(ui: &mut Ui, logo: Option<&egui::TextureHandle>) {
    ui.vertical_centered(|ui| {
        if let Some(logo) = logo {
            let size = logo.resolution_vec2();
            let scale = LOGO_HEIGHT / size.y.max(1.0);
            ui.add(egui::Image::new((logo.id(), size * scale)).corner_radius(12));
            ui.add_space(8.0);
        }
        ui.heading("Bienvenido a Colibri IMG");
    });
    ui.add_space(10.0);
}

fn ask_body(ui: &mut Ui, request: &mut Option<Request>) {
    ui.label(
        "Colibri IMG se instalará solo para tu usuario de Windows. No necesita permisos de administrador.",
    );
    ui.add_space(8.0);
    for line in [
        "Se copia a tu carpeta de usuario (no se toca «Archivos de programa»).",
        "Se crea un acceso directo en el menú Inicio.",
        "Se añade a «Abrir con» y se asocia a tus imágenes (más de 50 formatos: PNG, JPG, WebP, GIF, TIFF, SVG, PSD, RAW, AVIF, HEIC…).",
    ] {
        ui.horizontal_top(|ui| {
            ui.label("•");
            ui.label(line);
        });
    }
    ui.add_space(8.0);
    ui.label(
        RichText::new("Después se abrirá la Configuración de Windows para que confirmes Colibri IMG como aplicación predeterminada.")
            .weak(),
    );
    ui.add_space(14.0);
    let width = ui.available_width();
    let primary = egui::Button::new(
        RichText::new("Instalar y establecer como predeterminada")
            .color(ui.visuals().selection.stroke.color),
    )
    .fill(ui.visuals().selection.bg_fill)
    .min_size(Vec2::new(width, 34.0));
    if ui.add(primary).clicked() {
        *request = Some(Request::Install);
    }
    ui.add_space(6.0);
    if ui
        .add(egui::Button::new("Solo usar portable").min_size(Vec2::new(width, 28.0)))
        .on_hover_text("No se instala nada y no se vuelve a preguntar.")
        .clicked()
    {
        *request = Some(Request::Portable);
    }
}

fn done_body(ui: &mut Ui, outcome: &Outcome, request: &mut Option<Request>) {
    ui.label("Colibri IMG ya está instalado para tu usuario.");
    for warning in &outcome.report.warnings {
        ui.colored_label(ui.visuals().warn_fg_color, warning);
    }
    ui.add_space(8.0);
    match &outcome.settings {
        Ok(target) => {
            ui.label(target.instruction());
        }
        Err(error) => {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }
    if outcome.relaunch {
        ui.add_space(6.0);
        ui.label(RichText::new("Al continuar se abrirá la copia instalada.").weak());
    }
    ui.add_space(14.0);
    if primary_button(ui, "Continuar").clicked() {
        *request = Some(Request::Continue);
    }
}

fn failed_body(ui: &mut Ui, error: &str, request: &mut Option<Request>) {
    ui.colored_label(ui.visuals().error_fg_color, error);
    ui.add_space(6.0);
    ui.label(
        RichText::new("Puedes seguir usando Colibri IMG sin instalar y reintentarlo desde «Integración con Windows».")
            .weak(),
    );
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        if primary_button(ui, "Reintentar").clicked() {
            *request = Some(Request::Install);
        }
        if ui.button("Seguir sin instalar").clicked() {
            *request = Some(Request::Dismiss);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_state_starts_by_asking_and_keeps_the_initial_image() {
        let state = WelcomeState::new(Some(PathBuf::from(r"C:\Imágenes\foto 1.png")));
        assert!(matches!(state.stage, Stage::Ask));
        assert_eq!(
            state.initial,
            Some(PathBuf::from(r"C:\Imágenes\foto 1.png"))
        );
    }

    #[test]
    fn polling_outside_installing_does_nothing() {
        let ctx = egui::Context::default();
        let mut state = WelcomeState::new(None);
        state.poll_install(&ctx);
        assert!(matches!(state.stage, Stage::Ask));
    }

    #[test]
    fn dropped_worker_turns_into_a_failure_message() {
        let ctx = egui::Context::default();
        let (sender, receiver) = mpsc::channel::<InstallResult>();
        drop(sender);
        let mut state = WelcomeState::new(None);
        state.stage = Stage::Installing(receiver);
        state.poll_install(&ctx);
        assert!(matches!(state.stage, Stage::Failed(_)));
    }

    #[test]
    fn worker_error_is_shown_to_the_user() {
        let ctx = egui::Context::default();
        let (sender, receiver) = mpsc::channel::<InstallResult>();
        sender.send(Err("sin permiso".to_owned())).expect("enviar");
        let mut state = WelcomeState::new(None);
        state.stage = Stage::Installing(receiver);
        state.poll_install(&ctx);
        assert!(matches!(&state.stage, Stage::Failed(text) if text == "sin permiso"));
    }
}
