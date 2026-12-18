//! Modo Vista: barra flotante en forma de píldora, ajustes (⚙) e información efímera.

use std::time::Duration;

use egui::{
    Area, Color32, CornerRadius, Frame, Id, LayerId, Margin, Order, Popup, PopupCloseBehavior,
    RichText, Sense, Shadow, Stroke, StrokeKind, Ui, Vec2, vec2,
};

use crate::app::{Action, ColibriApp, Mode};
use crate::bar::{self, BarPosition};
use crate::icons::{self, Icon, icon_button, icon_button_enabled};
use crate::{strings, theme};

/// Segundos sin actividad tras los que la barra se atenúa.
const AUTO_HIDE_AFTER: Duration = Duration::from_secs(3);
const FADE_SECONDS: f32 = 0.25;
/// Opacidad del fondo de la píldora (0-255) cuando está totalmente visible.
const PILL_ALPHA: f32 = 0.88;

impl ColibriApp {
    /// Anota la actividad del usuario (movimiento, clics, teclas) para el autoocultado.
    pub(crate) fn note_activity(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| !i.events.is_empty() || i.pointer.delta() != Vec2::ZERO) {
            self.last_activity = std::time::Instant::now();
        }
    }

    fn bar_wanted(&self, ctx: &egui::Context) -> bool {
        self.show_bars && self.controls_wanted(ctx)
    }

    /// Opacidad (0-1) del título y los botones de ventana: se atenúan junto con la barra.
    pub(crate) fn chrome_opacity(&self, ctx: &egui::Context) -> f32 {
        ctx.animate_bool_with_time(
            Id::unique("colibri_chrome_visibility"),
            self.controls_wanted(ctx),
            FADE_SECONDS,
        )
    }

    /// ¿Deben verse los controles flotantes (barra, título y botones de ventana)?
    fn controls_wanted(&self, ctx: &egui::Context) -> bool {
        let idle = self.last_activity.elapsed();
        let pinned = !self.settings.auto_hide_bar
            || self.doc.is_none()
            || self.bar_hovered
            || self.chrome_hovered
            || self.bar_drag.is_some()
            || Popup::is_any_open(ctx);
        let wanted = pinned || idle < AUTO_HIDE_AFTER;
        if !pinned && wanted {
            ctx.request_repaint_after(AUTO_HIDE_AFTER - idle + Duration::from_millis(40));
        }
        wanted
    }

    /// Dibuja la barra flotante y la información; las acciones se devuelven en `actions`.
    pub(crate) fn show_floating_bar(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let wanted = self.bar_wanted(ctx);
        let opacity =
            ctx.animate_bool_with_time(Id::unique("colibri_bar_visibility"), wanted, FADE_SECONDS);
        if opacity <= 0.01 {
            self.bar_hovered = false;
            return;
        }
        let screen = ctx.content_rect();
        let dragging_pos = self.bar_drag;
        let position = dragging_pos.map_or(self.settings.bar_position, |pos| {
            bar::nearest_edge(pos, screen)
        });
        let vertical = position.is_vertical();
        let dark = self.dark();

        if dragging_pos.is_some() {
            paint_guide(ctx, position, screen, dark);
        }

        let mut area = Area::new(Id::unique("colibri_float_bar"))
            .order(Order::Foreground)
            .interactable(true);
        area = match dragging_pos {
            Some(pos) => area.pivot(egui::Align2::CENTER_CENTER).fixed_pos(pos),
            None => area.anchor(position.align(), position.offset()),
        };

        let mut drag_event = BarDrag::None;
        let mut new_position = None;
        let mut auto_hide = self.settings.auto_hide_bar;
        let mut dark_choice = dark;
        let output = area.show(ctx, |ui| {
            ui.set_opacity(opacity);
            let visuals = ui.visuals();
            let fill = visuals.window_fill.gamma_multiply(PILL_ALPHA);
            let margin = if vertical {
                Margin::symmetric(5, 10)
            } else {
                Margin::symmetric(10, 5)
            };
            Frame::NONE
                .fill(fill)
                .stroke(Stroke::new(
                    1.0,
                    visuals.widgets.noninteractive.bg_stroke.color,
                ))
                .corner_radius(CornerRadius::same(255))
                .inner_margin(margin)
                .shadow(Shadow {
                    offset: [0, 4],
                    blur: 18,
                    spread: 0,
                    color: Color32::from_black_alpha(95),
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = if vertical {
                        vec2(0.0, 3.0)
                    } else {
                        vec2(3.0, 0.0)
                    };
                    let contents = |ui: &mut Ui| {
                        drag_event = grip(ui, position);
                        self.bar_buttons(ui, actions);
                        let settings_button =
                            icon_button(ui, Icon::Settings, false, strings::TIP_SETTINGS);
                        let popup = Popup::menu(&settings_button)
                            .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
                        popup.show(|ui| {
                            let choice = settings_menu(ui, position, dark, auto_hide, actions);
                            new_position = Some(choice.position);
                            dark_choice = choice.dark;
                            auto_hide = choice.auto_hide;
                        });
                    };
                    if vertical {
                        ui.vertical(contents);
                    } else {
                        ui.horizontal(contents);
                    }
                });
        });
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        self.bar_hovered =
            pointer.is_some_and(|pos| output.response.rect.expand(10.0).contains(pos));

        self.handle_bar_drag(ctx, drag_event);
        if let Some(position) = new_position {
            self.settings.bar_position = position;
        }
        if auto_hide != self.settings.auto_hide_bar {
            self.settings.auto_hide_bar = auto_hide;
        }
        if dark_choice != dark {
            self.set_dark(ctx, dark_choice);
        }
    }

    fn handle_bar_drag(&mut self, ctx: &egui::Context, event: BarDrag) {
        let screen = ctx.content_rect();
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        match event {
            BarDrag::Started | BarDrag::Moved => self.bar_drag = pointer.or(self.bar_drag),
            BarDrag::Stopped => {
                if let Some(pos) = pointer.or(self.bar_drag) {
                    self.settings.bar_position = bar::nearest_edge(pos, screen);
                }
                self.bar_drag = None;
            }
            BarDrag::None => {}
        }
        if self.bar_drag.is_some() {
            ctx.request_repaint();
        }
    }

    /// Botones de navegación y vista.
    fn bar_buttons(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let has_doc = self.doc.is_some();
        let many = self.folder.len() > 1;
        let in_viewer = self.mode == Mode::Viewer;
        if icon_button_enabled(ui, Icon::Prev, false, many, strings::TIP_PREV).clicked() {
            actions.push(Action::Previous);
        }
        let counter = if self.folder.is_empty() {
            "–".to_owned()
        } else {
            strings::counter(self.folder.index, self.folder.len())
        };
        ui.label(RichText::new(counter).monospace().small());
        if icon_button_enabled(ui, Icon::Next, false, many, strings::TIP_NEXT).clicked() {
            actions.push(Action::Next);
        }
        ui.separator();
        let fit = self.doc.as_ref().is_none_or(|doc| doc.view.fit);
        let (zoom_icon, zoom_tip, zoom_action) = if fit {
            (Icon::ActualSize, strings::TIP_ACTUAL, Action::ActualSize)
        } else {
            (Icon::Fit, strings::TIP_FIT, Action::FitWindow)
        };
        if icon_button_enabled(ui, zoom_icon, false, has_doc && in_viewer, zoom_tip).clicked() {
            actions.push(zoom_action);
        }
        let (gallery_tip, gallery_icon) = if in_viewer {
            (strings::TIP_GALLERY_ON, Icon::Gallery)
        } else {
            (strings::TIP_GALLERY_OFF, Icon::Viewer)
        };
        if icon_button(ui, gallery_icon, !in_viewer, gallery_tip).clicked() {
            actions.push(Action::ToggleGallery);
        }
        if icon_button_enabled(
            ui,
            Icon::Edit,
            false,
            has_doc && in_viewer,
            strings::TIP_EDIT,
        )
        .clicked()
        {
            actions.push(Action::ToggleEdit);
        }
    }

    /// Datos de la imagen que aparecen junto con la barra (sustituyen a la barra de estado).
    pub(crate) fn show_info_chip(&self, ctx: &egui::Context) {
        let (Some(doc), Mode::Viewer) = (&self.doc, self.mode) else {
            return;
        };
        let opacity = ctx.animate_bool_with_time(
            Id::unique("colibri_bar_visibility"),
            self.bar_wanted(ctx),
            FADE_SECONDS,
        );
        if opacity <= 0.01 {
            return;
        }
        let (w, h) = doc.editor.size();
        let canvas = self
            .last_canvas
            .map_or(vec2(800.0, 600.0), |rect| rect.size());
        let percent = doc.view.percent(canvas, vec2(w as f32, h as f32));
        let text = format!(
            "{}  ·  {}  ·  {}  ·  {percent:.0} %",
            strings::dimensions(w, h),
            strings::format_bytes(doc.file_size),
            doc.format_label,
        );
        Area::new(Id::unique("colibri_info_chip"))
            .order(Order::Foreground)
            .anchor(egui::Align2::LEFT_TOP, vec2(12.0, 44.0))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(opacity);
                Frame::NONE
                    .fill(ui.visuals().window_fill.gamma_multiply(0.8))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.label(RichText::new(text).small());
                    });
            });
    }
}

/// Qué ha pasado con el asa de arrastre en este fotograma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BarDrag {
    None,
    Started,
    Moved,
    Stopped,
}

/// Asa de arrastre (puntos) al principio de la barra.
fn grip(ui: &mut Ui, position: BarPosition) -> BarDrag {
    let size = if position.is_vertical() {
        vec2(30.0, 20.0)
    } else {
        vec2(20.0, 30.0)
    };
    let (rect, response) = ui.allocate_exact_size(size, Sense::drag());
    let color = if response.hovered() || response.dragged() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    icons::paint(ui.painter(), rect.shrink(3.0), Icon::Grip, color);
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(if response.dragged() {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::Grab
        });
    }
    response.clone().on_hover_text(strings::TIP_GRIP);
    if response.drag_started() {
        BarDrag::Started
    } else if response.drag_stopped() {
        BarDrag::Stopped
    } else if response.dragged() {
        BarDrag::Moved
    } else {
        BarDrag::None
    }
}

/// Franja que muestra dónde se anclará la barra al soltarla.
fn paint_guide(ctx: &egui::Context, position: BarPosition, screen: egui::Rect, dark: bool) {
    let painter = ctx.layer_painter(LayerId::new(Order::Middle, Id::unique("colibri_bar_guide")));
    let rect = position.guide_rect(screen).shrink(6.0);
    let accent = theme::accent_text(dark);
    painter.rect_filled(rect, CornerRadius::same(18), accent.gamma_multiply(0.18));
    painter.rect_stroke(
        rect,
        CornerRadius::same(18),
        Stroke::new(2.0, accent),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        format!("Anclar {}", position.label().to_lowercase()),
        egui::FontId::proportional(13.0),
        accent,
    );
}

/// Cambios pedidos desde el menú de ajustes.
struct SettingsChoice {
    position: BarPosition,
    dark: bool,
    auto_hide: bool,
}

/// Contenido del menú ⚙: posición de la barra, tema, autoocultado y accesos directos.
fn settings_menu(
    ui: &mut Ui,
    mut position: BarPosition,
    mut dark: bool,
    mut auto_hide: bool,
    actions: &mut Vec<Action>,
) -> SettingsChoice {
    ui.set_min_width(230.0);
    ui.label(RichText::new("Posición de la barra").strong());
    ui.add_space(2.0);
    position_picker(ui, &mut position);
    ui.separator();
    ui.label(RichText::new("Tema").strong());
    ui.horizontal(|ui| {
        ui.selectable_value(&mut dark, true, "Oscuro");
        ui.selectable_value(&mut dark, false, "Claro");
    });
    ui.separator();
    ui.checkbox(&mut auto_hide, "Ocultar la barra si no hay actividad");
    ui.separator();
    if ui.button("Abrir imagen… (Ctrl+O)").clicked() {
        actions.push(Action::OpenDialog);
    }
    if ui.button("Pantalla completa (F11)").clicked() {
        actions.push(Action::ToggleFullscreen);
    }
    if ui.button("Atajos de teclado (F1)").clicked() {
        actions.push(Action::ToggleHelp);
    }
    if ui.button("Acerca de (F2)").clicked() {
        actions.push(Action::ToggleAbout);
    }
    if ui.button("Buscar actualizaciones").clicked() {
        actions.push(Action::CheckForUpdates);
    }
    if cfg!(windows) && ui.button("Integración con Windows…").clicked() {
        actions.push(Action::ToggleShellIntegration);
    }
    SettingsChoice {
        position,
        dark,
        auto_hide,
    }
}

/// Selector de las cuatro posiciones, dispuesto como una ventana en miniatura.
fn position_picker(ui: &mut Ui, current: &mut BarPosition) {
    Frame::group(ui.style()).show(ui, |ui| {
        egui::Grid::new("bar_position_picker")
            .num_columns(3)
            .spacing([6.0, 6.0])
            .show(ui, |ui| {
                ui.label("");
                position_button(ui, current, BarPosition::Top);
                ui.label("");
                ui.end_row();
                position_button(ui, current, BarPosition::Left);
                ui.label(RichText::new("Imagen").weak().small());
                position_button(ui, current, BarPosition::Right);
                ui.end_row();
                ui.label("");
                position_button(ui, current, BarPosition::Bottom);
                ui.label("");
                ui.end_row();
            });
    });
}

fn position_button(ui: &mut Ui, current: &mut BarPosition, position: BarPosition) {
    let response = ui.selectable_label(*current == position, position.label());
    if response.clicked() {
        *current = position;
    }
}
