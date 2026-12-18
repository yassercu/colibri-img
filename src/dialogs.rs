//! Diálogos modales: cambios sin guardar, sobrescritura, redimensionado y ayuda.

use std::path::PathBuf;

use egui::{Align, Id, Key, Layout, Modal, RichText, Ui};

use crate::app::{ColibriApp, PendingAction};
use crate::editor::aspect::AspectPreset;
use crate::editor::resize::{MAX_SIDE_PX, ResizeState, Unit, px_to_cm};
use crate::error::file_label;
use crate::file_info::FileInfo;
use crate::shell_dialog::ShellDialogState;
use crate::strings;
use crate::update::UpdateStatus;
use crate::welcome::WelcomeState;

pub enum Dialog {
    None,
    Unsaved(PendingAction),
    Overwrite {
        target: PathBuf,
        remember: bool,
    },
    Resize(Box<ResizeState>),
    Working(&'static str),
    Help,
    About,
    UpdateAvailable {
        current: String,
        latest: String,
        download_url: String,
    },
    Shell(Box<ShellDialogState>),
    Welcome(Box<WelcomeState>),
    Properties(Box<FileInfo>),
}

impl Dialog {
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    pub fn resize(width: u32, height: u32) -> Self {
        Self::Resize(Box::new(ResizeState::new(width, height)))
    }

    pub fn overwrite(target: PathBuf) -> Self {
        Self::Overwrite {
            target,
            remember: false,
        }
    }
}

/// Atajos de teclado mostrados en la ayuda.
const SHORTCUTS: [(&str, &str); 36] = [
    ("Ctrl+O", "Abrir imagen"),
    ("← / →", "Imagen anterior / siguiente"),
    ("Inicio / Fin", "Primera / última imagen de la carpeta"),
    ("G", "Alternar visor y galería"),
    ("E", "Entrar o salir del modo Edición"),
    ("H", "Ocultar o mostrar la barra flotante (modo Vista)"),
    ("F11", "Pantalla completa"),
    ("Rueda del ratón", "Zoom hacia el cursor"),
    ("Doble clic", "Alternar ajustar a ventana y 100 %"),
    (
        "Clic derecho",
        "Menú contextual de la imagen o la miniatura (señalizar, recortar, girar, abrir con…)",
    ),
    (
        "Arrastrar / doble clic arriba",
        "Mover la ventana / maximizar o restaurar (zona libre superior)",
    ),
    ("Arrastrar / Espacio+arrastrar", "Desplazar la imagen"),
    ("+  /  -", "Acercar / alejar"),
    ("0  /  1", "Ajustar a la ventana / tamaño real"),
    (
        "V A R O L P M T",
        "Edición: seleccionar, flecha, rectángulo, elipse, línea, lápiz, resaltador, texto",
    ),
    ("C", "Recortar (Enter aplica, Esc cancela)"),
    ("Mayús al dibujar", "Ángulos de 45° o formas regulares"),
    ("Supr", "Eliminar la anotación seleccionada"),
    ("Doble clic en texto", "Editar el texto"),
    ("Ctrl+←  /  Ctrl+→", "Girar 90° a la izquierda / derecha"),
    ("Mayús+H  /  Mayús+V", "Voltear horizontal / vertical"),
    (
        "Ctrl+R",
        "Redimensionar (Edición) / girar a la derecha (Vista)",
    ),
    ("Ctrl+Z", "Deshacer"),
    ("Ctrl+Y  /  Ctrl+Mayús+Z", "Rehacer"),
    ("Ctrl+C", "Copiar la imagen con anotaciones"),
    ("Ctrl+Mayús+C", "Copiar la ruta del archivo"),
    ("Ctrl+E", "Abrir con… (selector de Windows)"),
    ("Ctrl+S", "Guardar"),
    ("Ctrl+Mayús+S", "Guardar como…"),
    (
        "Esc",
        "Cerrar menú o diálogo; cancelar; galería/Edición → Vista; en Vista cierra la ventana",
    ),
    ("F1", "Mostrar u ocultar esta ayuda"),
    ("Galería: flechas", "Mover la selección"),
    ("Galería: Enter / doble clic", "Abrir en grande"),
    ("Galería: deslizador", "Tamaño de las miniaturas"),
    ("Arrastrar y soltar", "Abrir una imagen desde el Explorador"),
    (
        "Formatos",
        "PNG, JPG, WebP, BMP, GIF, TIFF, ICO, TGA, PNM, QOI, Farbfeld, HDR, EXR, DDS, JXL, SVG, PSD, RAW, AVIF, HEIC, JPEG XR, WMF/EMF y CUR",
    ),
];

enum Choice {
    Primary,
    Secondary,
    Cancel,
}

pub(crate) fn primary_button(ui: &mut Ui, text: &str) -> egui::Response {
    let selection = ui.visuals().selection;
    ui.add(
        egui::Button::new(RichText::new(text).color(selection.stroke.color))
            .fill(selection.bg_fill),
    )
}

impl ColibriApp {
    /// Dibuja el diálogo activo (si lo hay) y aplica su resultado.
    pub(crate) fn show_dialog(&mut self, ctx: &egui::Context) {
        let dialog = std::mem::replace(&mut self.dialog, Dialog::None);
        let next = match dialog {
            Dialog::None => Dialog::None,
            Dialog::Unsaved(action) => self.unsaved_dialog(ctx, action),
            Dialog::Overwrite { target, remember } => self.overwrite_dialog(ctx, target, remember),
            Dialog::Resize(state) => self.resize_dialog(ctx, state),
            Dialog::Working(text) => {
                working_dialog(ctx, text);
                Dialog::Working(text)
            }
            Dialog::Help => help_window(ctx),
            Dialog::About => about_window(ctx, self),
            Dialog::UpdateAvailable {
                current,
                latest,
                download_url,
            } => self.update_available_dialog(ctx, current, latest, download_url),
            Dialog::Shell(state) => self.shell_dialog(ctx, state),
            Dialog::Welcome(state) => self.welcome_dialog(ctx, state),
            Dialog::Properties(info) => properties_dialog(ctx, info),
        };
        // Si el manejador abrió otro diálogo por su cuenta, ese tiene prioridad.
        if self.dialog.is_none() {
            self.dialog = next;
        }
    }

    /// Propone actualizar cuando hay una versión nueva en GitHub.
    fn update_available_dialog(
        &mut self,
        ctx: &egui::Context,
        current: String,
        latest: String,
        download_url: String,
    ) -> Dialog {
        let mut accept = false;
        let mut dismiss = false;
        Modal::new(Id::unique("dialog_update")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Nueva versión disponible");
            ui.add_space(8.0);
            ui.label("Hay una versión más reciente de Colibri IMG en GitHub:");
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("v{current}  →  v{latest}"))
                    .strong()
                    .size(18.0),
            );
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if primary_button(ui, "Actualizar ahora").clicked() {
                    accept = true;
                }
                if ui.button("Más tarde").clicked() {
                    dismiss = true;
                }
            });
        });
        // Modal::show cierra al pulsar Esc o clic fuera.
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        if accept {
            self.start_update_download(download_url);
            Dialog::None
        } else if dismiss || escape {
            Dialog::None
        } else {
            Dialog::UpdateAvailable {
                current,
                latest,
                download_url,
            }
        }
    }

    fn unsaved_dialog(&mut self, ctx: &egui::Context, action: PendingAction) -> Dialog {
        let name = self.doc.as_ref().map(|doc| doc.name()).unwrap_or_default();
        let mut choice = None;
        let modal = Modal::new(Id::unique("dialog_unsaved")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.heading("Hay cambios sin guardar");
            ui.add_space(6.0);
            ui.label(format!(
                "«{name}» tiene cambios que se perderán si continúas."
            ));
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary_button(ui, "Guardar cambios").clicked() {
                    choice = Some(Choice::Primary);
                }
                if ui.button("Descartar cambios").clicked() {
                    choice = Some(Choice::Secondary);
                }
                if ui.button("Cancelar").clicked() {
                    choice = Some(Choice::Cancel);
                }
            });
        });
        if modal.should_close() && choice.is_none() {
            choice = Some(Choice::Cancel);
        }
        match choice {
            None => Dialog::Unsaved(action),
            Some(Choice::Cancel) => Dialog::None,
            Some(Choice::Secondary) => {
                self.run_pending(ctx, action);
                Dialog::None
            }
            Some(Choice::Primary) => {
                self.after_save = Some(action);
                self.request_save(ctx);
                // `request_save` no hace nada si no hay cambios en disco que escribir.
                if !self.saving
                    && self.dialog.is_none()
                    && let Some(action) = self.after_save.take()
                {
                    self.run_pending(ctx, action);
                }
                Dialog::None
            }
        }
    }

    fn overwrite_dialog(
        &mut self,
        ctx: &egui::Context,
        target: PathBuf,
        mut remember: bool,
    ) -> Dialog {
        let name = file_label(&target);
        let mut choice = None;
        let modal = Modal::new(Id::unique("dialog_overwrite")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading("El archivo ya existe");
            ui.add_space(6.0);
            ui.label(format!(
                "«{name}» ya existe en esa carpeta. ¿Quieres sobrescribirlo?"
            ));
            ui.add_space(8.0);
            ui.checkbox(&mut remember, "No volver a preguntar en esta sesión");
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary_button(ui, "Sobrescribir").clicked() {
                    choice = Some(Choice::Primary);
                }
                if ui.button("Guardar como…").clicked() {
                    choice = Some(Choice::Secondary);
                }
                if ui.button("Cancelar").clicked() {
                    choice = Some(Choice::Cancel);
                }
            });
        });
        if modal.should_close() && choice.is_none() {
            choice = Some(Choice::Cancel);
        }
        match choice {
            None => Dialog::Overwrite { target, remember },
            Some(Choice::Cancel) => {
                self.after_save = None;
                Dialog::None
            }
            Some(Choice::Secondary) => {
                self.request_save_as(ctx);
                Dialog::None
            }
            Some(Choice::Primary) => {
                self.skip_overwrite_prompt |= remember;
                self.start_save(ctx, target);
                Dialog::None
            }
        }
    }

    fn resize_dialog(&mut self, ctx: &egui::Context, mut state: Box<ResizeState>) -> Dialog {
        let mut choice = None;
        let modal = Modal::new(Id::unique("dialog_resize")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading("Redimensionar imagen");
            let (original_w, original_h) = state.original_size();
            ui.label(
                RichText::new(format!(
                    "Original: {}",
                    strings::dimensions(original_w, original_h)
                ))
                .weak(),
            );
            ui.add_space(8.0);
            resize_fields(ui, &mut state);
            ui.add_space(6.0);
            let target = state.target_size();
            match &target {
                Ok((w, h)) => {
                    let cm_w = px_to_cm(f64::from(*w), state.dpi);
                    let cm_h = px_to_cm(f64::from(*h), state.dpi);
                    ui.label(format!(
                        "Resultado: {} ({cm_w:.1} × {cm_h:.1} cm a {:.0} DPI)",
                        strings::dimensions(*w, *h),
                        state.dpi
                    ));
                }
                Err(message) => {
                    ui.colored_label(ui.visuals().error_fg_color, message);
                }
            }
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let apply = ui.add_enabled(
                    target.is_ok(),
                    egui::Button::new("Redimensionar").fill(ui.visuals().selection.bg_fill),
                );
                if apply.clicked() {
                    choice = Some(Choice::Primary);
                }
                if ui.button("Cancelar").clicked() {
                    choice = Some(Choice::Cancel);
                }
            });
        });
        if choice.is_none() && modal.should_close() {
            choice = Some(Choice::Cancel);
        }
        if choice.is_none()
            && ctx.input(|i| i.key_pressed(Key::Enter))
            && state.target_size().is_ok()
        {
            choice = Some(Choice::Primary);
        }
        match choice {
            None => Dialog::Resize(state),
            Some(Choice::Cancel | Choice::Secondary) => Dialog::None,
            Some(Choice::Primary) => match state.target_size() {
                Ok((w, h)) if (w, h) != state.original_size() => {
                    self.start_resize(w, h);
                    Dialog::None
                }
                Ok(_) => Dialog::None,
                Err(_) => Dialog::Resize(state),
            },
        }
    }
}

/// Campos de ancho, alto, DPI, bloqueo y presets.
fn resize_fields(ui: &mut Ui, state: &mut ResizeState) {
    ui.horizontal(|ui| {
        ui.label("Unidad");
        for unit in Unit::ALL {
            if ui
                .selectable_label(state.unit == unit, unit.label())
                .clicked()
            {
                state.set_unit(unit);
            }
        }
    });
    ui.add_space(4.0);
    let (speed, decimals, max) = match state.unit {
        Unit::Px => (1.0, 0, f64::from(MAX_SIDE_PX)),
        Unit::Cm => (0.05, 2, 10_000.0),
        Unit::Percent => (0.5, 1, 5_000.0),
    };
    let min = if state.unit == Unit::Px { 1.0 } else { 0.01 };
    let suffix = format!(" {}", state.unit.label());
    egui::Grid::new("resize_grid")
        .num_columns(2)
        .spacing([14.0, 8.0])
        .show(ui, |ui| {
            ui.label("Ancho");
            let width = ui.add(
                egui::DragValue::new(&mut state.width)
                    .speed(speed)
                    .range(min..=max)
                    .max_decimals(decimals)
                    .suffix(suffix.clone()),
            );
            if width.changed() {
                state.width_edited();
            }
            ui.end_row();

            ui.label("Alto");
            let height = ui.add(
                egui::DragValue::new(&mut state.height)
                    .speed(speed)
                    .range(min..=max)
                    .max_decimals(decimals)
                    .suffix(suffix.clone()),
            );
            if height.changed() {
                state.height_edited();
            }
            ui.end_row();

            ui.label("Resolución");
            let mut dpi = state.dpi;
            if ui
                .add(
                    egui::DragValue::new(&mut dpi)
                        .speed(1.0)
                        .range(1.0..=4800.0)
                        .max_decimals(0)
                        .suffix(" DPI"),
                )
                .changed()
            {
                state.set_dpi(dpi);
            }
            ui.end_row();
        });
    ui.add_space(4.0);
    let mut lock = state.lock_aspect;
    if ui.checkbox(&mut lock, "Mantener proporción").changed() {
        state.set_lock(lock);
    }
    ui.horizontal_wrapped(|ui| {
        ui.label("Proporción");
        for preset in AspectPreset::ALL
            .into_iter()
            .filter(|preset| preset.ratio().is_some())
        {
            if ui
                .button(preset.label())
                .on_hover_text("Conserva el ancho y ajusta el alto")
                .clicked()
            {
                state.apply_preset(preset);
            }
        }
        if ui.button("Restaurar original").clicked() {
            state.reset();
        }
    });
}

/// Propiedades del archivo: se cierra con Esc, clic fuera o el botón.
fn properties_dialog(ctx: &egui::Context, info: Box<FileInfo>) -> Dialog {
    let mut close = false;
    let modal = Modal::new(Id::unique("dialog_properties")).show(ctx, |ui| {
        ui.set_width(440.0);
        ui.heading("Propiedades");
        ui.add_space(8.0);
        egui::Grid::new("properties_grid")
            .num_columns(2)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                for (label, value) in info.rows() {
                    ui.label(RichText::new(label).weak());
                    ui.add(egui::Label::new(value).wrap());
                    ui.end_row();
                }
            });
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if primary_button(ui, "Cerrar").clicked() {
                close = true;
            }
            if ui.button("Copiar ruta").clicked() {
                ctx.copy_text(info.path.display().to_string());
            }
        });
    });
    if close || modal.should_close() {
        Dialog::None
    } else {
        Dialog::Properties(info)
    }
}

fn working_dialog(ctx: &egui::Context, text: &str) {
    Modal::new(Id::unique("dialog_working")).show(ctx, |ui| {
        ui.set_width(280.0);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(text);
        });
    });
}

fn help_window(ctx: &egui::Context) -> Dialog {
    let mut open = true;
    egui::Window::new("Atajos de teclado")
        .id(Id::unique("window_help"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .open(&mut open)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .max_height(440.0)
                .show(ui, |ui| {
                    egui::Grid::new("help_grid")
                        .num_columns(2)
                        .spacing([18.0, 6.0])
                        .striped(true)
                        .show(ui, |ui| {
                            for (keys, description) in SHORTCUTS {
                                ui.label(RichText::new(keys).monospace().strong());
                                ui.label(description);
                                ui.end_row();
                            }
                        });
                });
        });
    let escape = ctx.input(|i| i.key_pressed(Key::Escape));
    if open && !escape {
        Dialog::Help
    } else {
        Dialog::None
    }
}

fn about_window(ctx: &egui::Context, app: &mut ColibriApp) -> Dialog {
    let mut close = false;
    egui::Window::new(format!(
        "Acerca de Colibri IMG v{}",
        env!("CARGO_PKG_VERSION")
    ))
    .resizable(false)
    .fixed_size(egui::vec2(450.0, 420.0))
    .show(ctx, |ui| {
        ui.vertical(|ui| {
            ui.vertical_centered(|ui| {
                ui.heading("Colibri IMG");
                ui.add_space(8.0);
                ui.label("Visor y editor de imágenes rápido y minimalista para Windows");
                ui.add_space(4.0);
                ui.label("Desarrollado con Rust y egui/eframe");
                ui.add_space(16.0);
                ui.label(format!("Versión: {}", env!("CARGO_PKG_VERSION")));
            });

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);

            // Estado de actualización
            match &app.update_manager.status {
                UpdateStatus::NotChecked => {
                    ui.label("Actualizaciones: nunca se ha verificado.");
                }
                UpdateStatus::Checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Buscando actualizaciones…");
                    });
                }
                UpdateStatus::UpToDate { current } => {
                    ui.label(format!(
                        "Actualizaciones: estás usando la versión más reciente (v{current})."
                    ));
                }
                UpdateStatus::Available { current, latest } => {
                    ui.label(format!("Actualización disponible: v{current} → v{latest}"));
                    ui.add_space(8.0);
                    if ui.button("Descargar e instalar actualización").clicked()
                        && let Some(update) = app.update_manager.available.clone()
                    {
                        app.start_update_download(update.download_url);
                    }
                }
                UpdateStatus::Error(msg) => {
                    ui.label(format!("No se pudo comprobar: {msg}"));
                    ui.add_space(8.0);
                    if ui.button("Reintentar").clicked() {
                        app.check_for_updates_manual();
                    }
                }
                UpdateStatus::Downloading => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Descargando actualización…");
                    });
                }
                UpdateStatus::ReadyToApply => {
                    ui.label("Actualización descargada, pendiente de reiniciar.");
                    ui.add_space(8.0);
                    if ui.button("Aplicar ahora").clicked()
                        && let Err(e) = app.apply_update_now(ctx)
                    {
                        app.toasts.error(format!("No se pudo aplicar: {e}"));
                    }
                }
                UpdateStatus::DownloadError(msg) => {
                    ui.label(format!("No se pudo descargar: {msg}"));
                    ui.add_space(8.0);
                    if ui.button("Reintentar descarga").clicked() {
                        if let Some(update) = app.update_manager.available.clone() {
                            app.start_update_download(update.download_url);
                        } else {
                            app.check_for_updates_manual();
                        }
                    }
                }
            }

            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if ui.button("Buscar actualizaciones").clicked() {
                    app.check_for_updates_manual();
                }
                ui.add_space(8.0);
                if ui.button("Cerrar").clicked() {
                    close = true;
                }
            });
        });
    });
    let escape = ctx.input(|i| i.key_pressed(Key::Escape));
    if close || escape {
        Dialog::None
    } else {
        Dialog::About
    }
}
