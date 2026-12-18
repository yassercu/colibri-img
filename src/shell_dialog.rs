//! Diálogo «Integración con Windows»: menú contextual, «Abrir con» y aplicación predeterminada.

use std::path::PathBuf;

use egui::{Align, Id, Layout, Modal, RichText, Ui};

use crate::app::ColibriApp;
use crate::dialogs::{Dialog, primary_button};
use crate::install::{self, InstallContext, InstallMarker, InstallPaths};
use crate::shell_integration::{self, IntegrationState, LocationWarning};

/// Resultado de la última operación, mostrado dentro del diálogo.
struct Message {
    is_error: bool,
    text: String,
}

/// Lo que el usuario pidió en el diálogo durante un fotograma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request {
    SetInstalled(bool),
    UpdatePaths,
    MakeDefault,
    /// Copia el programa a la carpeta del usuario y crea el acceso directo.
    InstallForUser,
    UninstallForUser,
}

pub struct ShellDialogState {
    exe: Result<PathBuf, String>,
    state: Result<IntegrationState, String>,
    warning: Option<LocationWarning>,
    /// Instalación hecha por Colibri IMG (installed.json), si existe.
    marker: Option<InstallMarker>,
    message: Option<Message>,
}

impl ShellDialogState {
    /// Lee el ejecutable actual y el estado real del registro.
    pub fn open() -> Self {
        let exe = shell_integration::current_exe().map_err(|error| error.to_string());
        let warning = exe
            .as_ref()
            .ok()
            .and_then(|path| shell_integration::location_warning(path, &std::env::temp_dir()));
        let mut dialog = Self {
            exe,
            state: Ok(IntegrationState::NotInstalled),
            warning,
            marker: None,
            message: None,
        };
        dialog.refresh();
        dialog
    }

    fn refresh(&mut self) {
        self.state = match &self.exe {
            Ok(exe) => shell_integration::detect_state(exe).map_err(|error| error.to_string()),
            Err(error) => Err(error.clone()),
        };
        self.marker = InstallPaths::from_env()
            .ok()
            .and_then(|paths| install::read_marker(&paths));
    }

    fn run(&mut self, request: Request) {
        let Ok(exe) = self.exe.clone() else {
            return;
        };
        let result = match request {
            Request::SetInstalled(true) | Request::UpdatePaths => shell_integration::install(&exe)
                .map(|()| INSTALLED_OK.to_owned())
                .map_err(|error| error.to_string()),
            Request::SetInstalled(false) => shell_integration::uninstall()
                .map(|()| UNINSTALLED_OK.to_owned())
                .map_err(|error| error.to_string()),
            Request::InstallForUser => install_for_user(&exe),
            Request::UninstallForUser => uninstall_for_user(&exe),
            Request::MakeDefault => shell_integration::install(&exe)
                .and_then(|()| shell_integration::open_default_apps_settings())
                .map(|target| target.instruction().to_owned())
                .map_err(|error| error.to_string()),
        };
        self.message = Some(match result {
            Ok(text) => Message {
                is_error: false,
                text,
            },
            Err(error) => Message {
                is_error: true,
                text: error,
            },
        });
        self.refresh();
    }
}

/// Añade los avisos no fatales (uno por línea) al mensaje principal.
fn with_warnings(mut text: String, warnings: &[String]) -> String {
    for warning in warnings {
        text.push('\n');
        text.push_str(warning);
    }
    text
}

/// Instala para el usuario y resume el resultado (con los avisos, si los hubo).
fn install_for_user(exe: &std::path::Path) -> Result<String, String> {
    let context = InstallContext::live().map_err(|error| error.to_string())?;
    let report = install::install(&context, exe).map_err(|error| error.to_string())?;
    let text = format!("Instalado en tu usuario: {}", report.exe.display());
    Ok(with_warnings(text, &report.warnings))
}

fn uninstall_for_user(exe: &std::path::Path) -> Result<String, String> {
    let context = InstallContext::live().map_err(|error| error.to_string())?;
    let report = install::uninstall(&context, exe).map_err(|error| error.to_string())?;
    Ok(with_warnings(
        UNINSTALLED_USER_OK.to_owned(),
        &report.warnings,
    ))
}
const UNINSTALLED_USER_OK: &str =
    "Colibri IMG se desinstaló de tu usuario. Tus imágenes y ajustes no se han tocado.";
const INSTALLED_OK: &str =
    "Listo: «Abrir con Colibri IMG» ya aparece al hacer clic derecho en una imagen.";
const UNINSTALLED_OK: &str =
    "Se quitaron las entradas de Colibri IMG. Tus otras asociaciones no se han tocado.";
const DEFAULT_NOTE: &str = "Windows pedirá que confirmes el cambio en su Configuración.";

/// Texto de estado para el usuario según el registro.
fn status_text(state: &IntegrationState) -> String {
    match state {
        IntegrationState::NotInstalled => "Las entradas no están instaladas.".to_owned(),
        IntegrationState::Installed => "Instalado para esta ubicación del programa.".to_owned(),
        IntegrationState::OutdatedPath { registered } => format!(
            "Las entradas apuntan a otra ubicación ({registered}). Pulsa «Actualizar rutas» para usar esta."
        ),
    }
}

impl ColibriApp {
    pub(crate) fn shell_dialog(
        &mut self,
        ctx: &egui::Context,
        mut state: Box<ShellDialogState>,
    ) -> Dialog {
        let mut request = None;
        let mut close = false;
        let modal = Modal::new(Id::unique("dialog_shell")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading("Integración con Windows");
            ui.add_space(6.0);
            ui.label(
                "Añade Colibri IMG al clic derecho de las imágenes y a «Abrir con». No necesita permisos de administrador.",
            );
            ui.add_space(8.0);
            shell_body(ui, &state, &mut request);
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Cerrar").clicked() {
                    close = true;
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if let Some(request) = request {
            state.run(request);
        }
        if close {
            Dialog::None
        } else {
            Dialog::Shell(state)
        }
    }
}

fn shell_body(ui: &mut Ui, state: &ShellDialogState, request: &mut Option<Request>) {
    let usable = state.exe.is_ok() && state.state.is_ok();
    if let Some(warning) = state.warning {
        ui.colored_label(ui.visuals().warn_fg_color, warning.message());
        ui.add_space(6.0);
    }
    let present = state.state.as_ref().is_ok_and(IntegrationState::is_present);
    ui.add_enabled_ui(usable, |ui| {
        let mut checked = present;
        if ui
            .checkbox(&mut checked, "Añadir al menú contextual de imágenes")
            .changed()
        {
            *request = Some(Request::SetInstalled(checked));
        }
    });
    match &state.state {
        Ok(current) => {
            ui.label(RichText::new(status_text(current)).weak());
            if matches!(current, IntegrationState::OutdatedPath { .. })
                && ui.button("Actualizar rutas").clicked()
            {
                *request = Some(Request::UpdatePaths);
            }
        }
        Err(error) => {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }
    ui.separator();
    user_install_section(ui, state, usable, request);
    ui.separator();
    ui.add_enabled_ui(usable, |ui| {
        if primary_button(ui, "Establecer como predeterminada para imágenes").clicked() {
            *request = Some(Request::MakeDefault);
        }
    });
    ui.label(RichText::new(DEFAULT_NOTE).weak().small());
    if let Some(message) = &state.message {
        ui.add_space(8.0);
        let color = if message.is_error {
            ui.visuals().error_fg_color
        } else {
            ui.visuals().text_color()
        };
        ui.colored_label(color, &message.text);
    }
}

/// Instalación completa para el usuario (copia, acceso directo y asociaciones) o su desinstalación.
fn user_install_section(
    ui: &mut Ui,
    state: &ShellDialogState,
    usable: bool,
    request: &mut Option<Request>,
) {
    ui.add_enabled_ui(usable, |ui| match &state.marker {
        Some(marker) => {
            ui.label(RichText::new(format!("Instalado para tu usuario en: {}", marker.exe)).weak());
            if ui.button("Desinstalar").clicked() {
                *request = Some(Request::UninstallForUser);
            }
        }
        None => {
            if ui.button("Instalar en mi cuenta").clicked() {
                *request = Some(Request::InstallForUser);
            }
            ui.label(
                RichText::new(
                    "Copia el programa a tu carpeta de usuario y crea un acceso directo en Inicio.",
                )
                .weak()
                .small(),
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_text_describes_each_state() {
        assert!(status_text(&IntegrationState::NotInstalled).contains("no están instaladas"));
        assert!(status_text(&IntegrationState::Installed).contains("Instalado"));
        let outdated = IntegrationState::OutdatedPath {
            registered: r"D:\old.exe".into(),
        };
        let text = status_text(&outdated);
        assert!(text.contains(r"D:\old.exe") && text.contains("Actualizar rutas"));
    }

    #[test]
    fn run_without_exe_leaves_state_untouched() {
        let mut dialog = ShellDialogState {
            exe: Err("sin ruta".into()),
            state: Err("sin ruta".into()),
            warning: None,
            marker: None,
            message: None,
        };
        dialog.run(Request::MakeDefault);
        assert!(dialog.message.is_none());
        assert_eq!(
            dialog.state.as_ref().err().map(String::as_str),
            Some("sin ruta")
        );
    }
}
