//! Modo Edición: barra de herramientas superior, panel de propiedades y barra de acciones.

use egui::{Color32, Margin, Panel, Rect, RichText, Sense, Stroke, Ui, Vec2, vec2};

use crate::app::{Action, ColibriApp};
use crate::editor::annotations::Shape;
use crate::editor::aspect::AspectPreset;
use crate::editor::tools::{Tool, ToolState};
use crate::editor::transform::GeoOp;
use crate::export::ExportFormat;
use crate::icons::{Icon, icon_button, icon_button_enabled};
use crate::strings;
use crate::theme;
use crate::window_chrome;

const SWATCH_SIZE: f32 = 20.0;
const SIDE_PANEL_WIDTH: f32 = 224.0;

fn bar_frame(ui: &Ui) -> egui::Frame {
    egui::Frame::NONE
        .fill(ui.visuals().panel_fill)
        .inner_margin(Margin::symmetric(theme::PANEL_MARGIN, 4))
}

/// Punto de color con el texto al lado (el color nunca va solo).
fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

fn primary_button(ui: &mut Ui, text: &str, tooltip: &str) -> egui::Response {
    let selection = ui.visuals().selection;
    ui.add(
        egui::Button::new(RichText::new(text).color(selection.stroke.color))
            .fill(selection.bg_fill),
    )
    .on_hover_text(tooltip)
}

impl ColibriApp {
    /// Barra superior: herramientas de anotación, recorte, giro y redimensionado.
    pub(crate) fn show_edit_top_bar(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let dark = self.dark();
        let Some(doc) = &self.doc else {
            return;
        };
        let current = self.tools.tool;
        let name = doc.name();
        let dirty = doc.editor.is_dirty();
        let panel_open = self.side_panel_open;
        let maximized = self.maximized;
        let fullscreen = self.fullscreen;
        let logo = self.logo.clone();
        let mut toggle_panel = false;
        let mut window_actions = Vec::new();
        Panel::top("edit_top_bar")
            .frame(bar_frame(ui))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                // Sin barra de título nativa: la franja libre de esta barra mueve la ventana.
                // Se registra antes que los botones para que estos tengan prioridad.
                let row = Rect::from_min_size(
                    ui.cursor().min,
                    vec2(ui.available_width(), crate::icons::BUTTON_SIDE),
                );
                let drag = ui.interact(
                    row,
                    egui::Id::unique("edit_window_drag"),
                    Sense::click_and_drag(),
                );
                window_chrome::handle_title_response(ui.ctx(), &drag, actions);
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        if let Some(logo) = &logo {
                            ui.add(window_chrome::logo_image(logo));
                            ui.add_space(4.0);
                        }
                        let mut tool_button = |ui: &mut Ui, tool: Tool| {
                            if icon_button(ui, tool.icon(), current == tool, tool.label()).clicked()
                            {
                                actions.push(Action::SetTool(tool));
                            }
                        };
                        tool_button(ui, Tool::Select);
                        ui.separator();
                        for tool in Tool::ANNOTATION {
                            tool_button(ui, tool);
                        }
                        ui.separator();
                        tool_button(ui, Tool::Crop);
                        let geo = [
                            (Icon::RotateLeft, strings::TIP_ROTATE_LEFT, GeoOp::RotateCcw),
                            (
                                Icon::RotateRight,
                                strings::TIP_ROTATE_RIGHT,
                                GeoOp::RotateCw,
                            ),
                            (
                                Icon::FlipHorizontal,
                                strings::TIP_FLIP_H,
                                GeoOp::FlipHorizontal,
                            ),
                            (Icon::FlipVertical, strings::TIP_FLIP_V, GeoOp::FlipVertical),
                        ];
                        for (icon, tip, op) in geo {
                            if icon_button(ui, icon, false, tip).clicked() {
                                actions.push(Action::Geo(op));
                            }
                        }
                        if icon_button(ui, Icon::Resize, false, strings::TIP_RESIZE).clicked() {
                            actions.push(Action::OpenResize);
                        }
                    },
                    |ui| {
                        if !fullscreen {
                            window_chrome::window_buttons(ui, maximized, true, &mut window_actions);
                            ui.separator();
                        }
                        if icon_button(ui, Icon::Sliders, panel_open, strings::TIP_TOGGLE_PANEL)
                            .clicked()
                        {
                            toggle_panel = true;
                        }
                        if dirty {
                            ui.label(RichText::new("Sin guardar").color(theme::warning_text(dark)));
                            status_dot(ui, theme::warning_text(dark));
                        }
                        ui.add(egui::Label::new(RichText::new(name).strong()).truncate());
                    },
                );
            });
        actions.extend(window_actions);
        if toggle_panel {
            self.side_panel_open = !self.side_panel_open;
        }
    }

    /// Barra inferior: deshacer, rehacer, copiar, formato y guardado.
    pub(crate) fn show_edit_bottom_bar(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let Some(doc) = &self.doc else {
            return;
        };
        let (can_undo, can_redo) = (doc.editor.can_undo(), doc.editor.can_redo());
        let busy = self.saving;
        let dark = self.dark();
        let mut left_actions = Vec::new();
        let mut right_actions = Vec::new();
        Panel::bottom("edit_bottom_bar")
            .frame(bar_frame(ui))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        if icon_button_enabled(ui, Icon::Undo, false, can_undo, strings::TIP_UNDO)
                            .clicked()
                        {
                            left_actions.push(Action::Undo);
                        }
                        if icon_button_enabled(ui, Icon::Redo, false, can_redo, strings::TIP_REDO)
                            .clicked()
                        {
                            left_actions.push(Action::Redo);
                        }
                        ui.separator();
                        if icon_button(ui, Icon::Copy, false, strings::TIP_COPY).clicked() {
                            left_actions.push(Action::Copy);
                        }
                        if busy {
                            ui.spinner();
                            ui.label(
                                RichText::new("Guardando…")
                                    .small()
                                    .color(theme::warning_text(dark)),
                            );
                        }
                    },
                    |ui| {
                        if ui
                            .button("Cancelar")
                            .on_hover_text(strings::TIP_EXIT_EDIT)
                            .clicked()
                        {
                            right_actions.push(Action::ToggleEdit);
                        }
                        if ui
                            .button("Guardar como…")
                            .on_hover_text(strings::TIP_SAVE_AS)
                            .clicked()
                        {
                            right_actions.push(Action::SaveAs);
                        }
                        if primary_button(ui, "Guardar", strings::TIP_SAVE).clicked() {
                            right_actions.push(Action::Save);
                        }
                        ui.separator();
                        if self.export.format.supports_quality() {
                            ui.spacing_mut().slider_width = 110.0;
                            ui.add(
                                egui::Slider::new(&mut self.export.jpeg_quality, 1..=100)
                                    .text("Calidad"),
                            );
                        }
                        egui::ComboBox::from_id_salt("export_format")
                            .selected_text(self.export.format.label())
                            .width(72.0)
                            .show_ui(ui, |ui| {
                                for format in ExportFormat::ALL {
                                    ui.selectable_value(
                                        &mut self.export.format,
                                        format,
                                        format.label(),
                                    );
                                }
                            })
                            .response
                            .on_hover_text("Formato al guardar con Ctrl+S");
                        ui.label(RichText::new("Formato").small());
                    },
                );
            });
        actions.extend(left_actions);
        actions.extend(right_actions);
    }

    /// Panel lateral compacto y colapsable con las propiedades de la herramienta.
    pub(crate) fn show_edit_side_panel(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        if !self.side_panel_open {
            return;
        }
        let Some(doc) = &mut self.doc else {
            return;
        };
        let tool = self.tools.tool;
        let selected_shape = self
            .tools
            .selected
            .and_then(|id| doc.editor.find(id))
            .map(|annotation| annotation.shape.clone());
        let (width_px, height_px) = doc.editor.size();
        let longest = width_px.max(height_px) as f32;
        Panel::right("edit_side_panel")
            .resizable(false)
            .exact_size(SIDE_PANEL_WIDTH)
            .frame(bar_frame(ui).inner_margin(Margin::same(10)))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 8.0);
                ui.label(RichText::new(tool.label()).strong());
                let editing_style = tool.is_annotation() || (tool == Tool::Select && selected_shape.is_some());
                if tool == Tool::Crop {
                    Self::crop_properties(&mut self.tools, &doc.editor, ui, actions);
                } else if editing_style {
                    let is_text = tool == Tool::Text || matches!(selected_shape, Some(Shape::Text { .. }));
                    let can_fill = tool.supports_fill()
                        || matches!(selected_shape, Some(Shape::Rect { .. } | Shape::Ellipse { .. }));
                    let max_width = (longest / 10.0).clamp(10.0, 200.0);
                    let mut style = self.tools.style;
                    let changed = style_properties(ui, &mut style, is_text, can_fill, max_width);
                    if selected_shape.is_some() && ui.button("Eliminar anotación").on_hover_text(strings::TIP_DELETE).clicked() {
                        actions.push(Action::DeleteSelected);
                    }
                    if changed {
                        self.tools.style = style;
                        self.tools.apply_style_to_selection(&mut doc.editor);
                    }
                } else {
                    ui.label(
                        RichText::new("Elige una herramienta o selecciona una anotación para ver sus propiedades.")
                            .weak(),
                    );
                }
                ui.separator();
                ui.label(RichText::new("Imagen").strong());
                ui.label(strings::dimensions(width_px, height_px));
                if ui.button("Redimensionar…").on_hover_text(strings::TIP_RESIZE).clicked() {
                    actions.push(Action::OpenResize);
                }
                ui.label(RichText::new("Unidades px, cm o % y DPI en el diálogo.").weak().small());
            });
    }

    fn crop_properties(
        tools: &mut ToolState,
        editor: &crate::editor::Editor,
        ui: &mut Ui,
        actions: &mut Vec<Action>,
    ) {
        let Some(state) = tools.crop else {
            return;
        };
        let mut chosen = None;
        ui.label("Proporción");
        ui.horizontal_wrapped(|ui| {
            for preset in AspectPreset::ALL {
                if ui
                    .selectable_label(state.preset == preset, preset.label())
                    .clicked()
                {
                    chosen = Some(preset);
                }
            }
        });
        ui.label(format!(
            "{} × {} px",
            state.rect.width().round(),
            state.rect.height().round()
        ));
        if primary_button(ui, "Aplicar recorte (Enter)", "").clicked() {
            actions.push(Action::ApplyCrop);
        }
        if ui.button("Cancelar recorte (Esc)").clicked() {
            actions.push(Action::CancelEdit);
        }
        if let Some(preset) = chosen {
            tools.set_crop_preset(preset, editor);
        }
    }
}

/// Color, grosor y relleno de la anotación; devuelve `true` si algo cambió.
fn style_properties(
    ui: &mut Ui,
    style: &mut crate::editor::annotations::Style,
    is_text: bool,
    can_fill: bool,
    max_width: f32,
) -> bool {
    let mut changed = false;
    ui.label("Color");
    ui.horizontal_wrapped(|ui| {
        for color in theme::QUICK_COLORS {
            if swatch(ui, color, style.color == color) {
                style.color = color;
                changed = true;
            }
        }
        changed |= egui::color_picker::color_edit_button_srgba(
            ui,
            &mut style.color,
            egui::color_picker::Alpha::OnlyBlend,
        )
        .changed();
    });
    ui.label(if is_text { "Tamaño" } else { "Grosor" });
    ui.spacing_mut().slider_width = SIDE_PANEL_WIDTH - 90.0;
    changed |= ui
        .add(egui::Slider::new(&mut style.width, 1.0..=max_width).integer())
        .changed();
    if can_fill {
        changed |= ui.checkbox(&mut style.fill, "Relleno").changed();
    }
    changed
}

/// Muestra de color rápida; devuelve `true` si se pulsó.
fn swatch(ui: &mut Ui, color: Color32, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(SWATCH_SIZE), Sense::click());
    ui.painter()
        .circle_filled(rect.center(), SWATCH_SIZE / 2.0 - 2.0, color);
    let ring = if selected {
        Stroke::new(2.5, ui.visuals().selection.bg_fill)
    } else if response.hovered() {
        Stroke::new(1.5, ui.visuals().strong_text_color())
    } else {
        Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color)
    };
    ui.painter()
        .circle_stroke(rect.center(), SWATCH_SIZE / 2.0 - 1.0, ring);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Color rápido"));
    response.on_hover_text("Color rápido").clicked()
}
