//! Herramientas de edición: estado e interacción con el lienzo (dibujar, seleccionar, recortar).

use egui::{
    Color32, CornerRadius, CursorIcon, FontId, Id, Key, Order, Painter, PointerButton, Pos2, Rect,
    Stroke, StrokeKind, Ui, Vec2, vec2,
};

use super::annotations::{Annotation, Shape, Style};
use super::aspect::AspectPreset;
use super::crop::{self, Handle};
use super::paint::{paint_annotation, paint_selection};
use super::{Editor, Snapshot};
use crate::icons::Icon;
use crate::theme;
use crate::viewer::{CanvasFrame, ViewState, ViewTransform};

/// Distancia en pantalla (px) a la que se considera "tocar" una anotación.
const HIT_TOLERANCE_PX: f32 = 6.0;
/// Radio en pantalla (px) para agarrar un asa de recorte.
const HANDLE_GRAB_PX: f32 = 12.0;
/// Separación mínima en pantalla entre puntos del lápiz.
const PEN_MIN_STEP_PX: f32 = 2.0;
/// Tamaño visible de las asas del recorte.
const HANDLE_DRAW_PX: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Select,
    Arrow,
    Rect,
    Ellipse,
    Line,
    Pen,
    Highlight,
    Text,
    Crop,
}

impl Tool {
    /// Herramientas de anotación (las que crean formas).
    pub const ANNOTATION: [Self; 7] = [
        Self::Arrow,
        Self::Rect,
        Self::Ellipse,
        Self::Line,
        Self::Pen,
        Self::Highlight,
        Self::Text,
    ];

    pub fn icon(self) -> Icon {
        match self {
            Self::Select => Icon::Select,
            Self::Arrow => Icon::Arrow,
            Self::Rect => Icon::Rect,
            Self::Ellipse => Icon::Ellipse,
            Self::Line => Icon::Line,
            Self::Pen => Icon::Pen,
            Self::Highlight => Icon::Highlighter,
            Self::Text => Icon::Text,
            Self::Crop => Icon::Crop,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Select => "Seleccionar y mover (V)",
            Self::Arrow => "Flecha (A)",
            Self::Rect => "Rectángulo (R)",
            Self::Ellipse => "Elipse (O)",
            Self::Line => "Línea (L)",
            Self::Pen => "Lápiz libre (P)",
            Self::Highlight => "Resaltador (M)",
            Self::Text => "Texto (T)",
            Self::Crop => "Recortar (C)",
        }
    }

    /// Nombre sin atajo, para menús.
    pub fn menu_label(self) -> &'static str {
        match self {
            Self::Select => "Seleccionar",
            Self::Arrow => "Flecha",
            Self::Rect => "Rectángulo",
            Self::Ellipse => "Elipse",
            Self::Line => "Línea",
            Self::Pen => "Lápiz",
            Self::Highlight => "Resaltador",
            Self::Text => "Texto",
            Self::Crop => "Recortar",
        }
    }

    /// Letra del atajo de la herramienta, para mostrarla en menús.
    pub fn key_hint(self) -> &'static str {
        match self {
            Self::Select => "V",
            Self::Arrow => "A",
            Self::Rect => "R",
            Self::Ellipse => "O",
            Self::Line => "L",
            Self::Pen => "P",
            Self::Highlight => "M",
            Self::Text => "T",
            Self::Crop => "C",
        }
    }

    pub fn key(self) -> Key {
        match self {
            Self::Select => Key::V,
            Self::Arrow => Key::A,
            Self::Rect => Key::R,
            Self::Ellipse => Key::O,
            Self::Line => Key::L,
            Self::Pen => Key::P,
            Self::Highlight => Key::M,
            Self::Text => Key::T,
            Self::Crop => Key::C,
        }
    }

    pub fn is_annotation(self) -> bool {
        Self::ANNOTATION.contains(&self)
    }

    /// ¿Admite relleno opcional?
    pub fn supports_fill(self) -> bool {
        matches!(self, Self::Rect | Self::Ellipse)
    }
}

/// Selección de recorte en píxeles de imagen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropState {
    pub rect: Rect,
    pub preset: AspectPreset,
}

#[derive(Debug)]
enum Drag {
    Move {
        before: Snapshot,
        id: u64,
        start: Pos2,
        original: Box<Annotation>,
    },
    Pan,
    Draw,
    CropHandle(Handle),
    CropMove {
        start: Pos2,
        original: Rect,
    },
    CropNew {
        anchor: Pos2,
    },
}

#[derive(Debug)]
struct TextEditState {
    id: u64,
    before: Snapshot,
    focus_pending: bool,
}

/// Evento que el lienzo pide al resto de la aplicación.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CanvasEvent {
    None,
    /// Doble clic en una zona vacía: alterna entre ajustar y 100 %.
    ToggleZoom(Pos2),
}

pub struct ToolState {
    pub tool: Tool,
    pub style: Style,
    pub selected: Option<u64>,
    draft: Option<Annotation>,
    drag: Option<Drag>,
    pub crop: Option<CropState>,
    text_edit: Option<TextEditState>,
}

impl Default for ToolState {
    fn default() -> Self {
        Self {
            tool: Tool::Select,
            style: Style {
                color: theme::ORANGE,
                width: 4.0,
                fill: false,
            },
            selected: None,
            draft: None,
            drag: None,
            crop: None,
            text_edit: None,
        }
    }
}

fn snap_to_angle(anchor: Pos2, point: Pos2) -> Pos2 {
    let delta = point - anchor;
    let length = delta.length();
    if length < f32::EPSILON {
        return point;
    }
    let step = std::f32::consts::FRAC_PI_4;
    let snapped = (delta.y.atan2(delta.x) / step).round() * step;
    anchor + Vec2::angled(snapped) * length
}

fn snap_to_square(anchor: Pos2, point: Pos2) -> Pos2 {
    let delta = point - anchor;
    let side = delta.x.abs().max(delta.y.abs());
    anchor + vec2(side * delta.x.signum(), side * delta.y.signum())
}

impl ToolState {
    /// Prepara el estado para una imagen recién abierta.
    pub fn reset_for_document(&mut self, editor: &Editor) {
        self.selected = None;
        self.draft = None;
        self.drag = None;
        self.crop = None;
        self.text_edit = None;
        self.tool = Tool::Select;
        self.style.width = editor.default_stroke_width();
    }

    pub fn is_editing_text(&self) -> bool {
        self.text_edit.is_some()
    }

    pub fn set_tool(&mut self, tool: Tool, editor: &mut Editor) {
        if tool == self.tool {
            return;
        }
        self.finish_text_edit(editor, false);
        self.draft = None;
        self.drag = None;
        self.tool = tool;
        if tool == Tool::Crop {
            self.selected = None;
            self.init_crop(editor);
        } else {
            self.crop = None;
        }
    }

    fn init_crop(&mut self, editor: &Editor) {
        let (w, h) = editor.size();
        let full = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32));
        let preset = self.crop.map_or(AspectPreset::Free, |c| c.preset);
        let mut rect = full.shrink(full.width().min(full.height()) * 0.08);
        if let Some(ratio) = preset.ratio() {
            rect = crop::fit_aspect(rect, ratio);
        }
        self.crop = Some(CropState { rect, preset });
    }

    /// Reinicia la selección de recorte (tras cambiar la imagen).
    pub fn refresh_crop(&mut self, editor: &Editor) {
        if self.tool == Tool::Crop {
            self.init_crop(editor);
        }
    }

    pub fn set_crop_preset(&mut self, preset: AspectPreset, editor: &Editor) {
        let (w, h) = editor.size();
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32));
        if let Some(state) = &mut self.crop {
            state.preset = preset;
            if let Some(ratio) = preset.ratio() {
                state.rect = crop::shift_into(crop::fit_aspect(state.rect, ratio), bounds);
            }
        }
    }

    /// Selecciona una anotación y copia su estilo a los controles.
    pub fn select(&mut self, id: Option<u64>, editor: &Editor) {
        self.selected = id;
        if let Some(annotation) = id.and_then(|id| editor.find(id)) {
            self.style = annotation.style;
        }
    }

    /// Aplica a la anotación seleccionada los cambios hechos en los controles de estilo.
    pub fn apply_style_to_selection(&self, editor: &mut Editor) {
        if let Some(id) = self.selected {
            editor.set_annotation_style(id, self.style);
        }
    }

    pub fn delete_selected(&mut self, editor: &mut Editor) -> bool {
        let Some(id) = self.selected.take() else {
            return false;
        };
        editor.delete_annotation(id)
    }

    /// Recorta la imagen con la selección actual.
    pub fn apply_crop(&mut self, editor: &mut Editor) -> bool {
        let Some(state) = self.crop else {
            return false;
        };
        let (w, h) = editor.size();
        let Some(rect) = crop::to_pixel_rect(state.rect, w, h) else {
            return false;
        };
        if !editor.apply_crop(rect) {
            return false;
        }
        self.crop = None;
        self.tool = Tool::Select;
        self.selected = None;
        true
    }

    /// ¿Habría algo que cancelar con Esc? Refleja `cancel` sin modificar nada.
    pub fn can_cancel(&self) -> bool {
        self.text_edit.is_some()
            || self.draft.is_some()
            || self.drag.is_some()
            || self.tool != Tool::Select
            || self.selected.is_some()
    }

    /// Escape: cierra lo último que se abrió. Devuelve `true` si había algo que cancelar.
    pub fn cancel(&mut self, editor: &mut Editor) -> bool {
        if self.text_edit.is_some() {
            self.finish_text_edit(editor, true);
            return true;
        }
        if self.draft.take().is_some() || self.drag.take().is_some() {
            return true;
        }
        if self.tool == Tool::Crop {
            self.set_tool(Tool::Select, editor);
            return true;
        }
        if self.tool != Tool::Select {
            self.tool = Tool::Select;
            return true;
        }
        self.selected.take().is_some()
    }

    // ------------------------------------------------------------------
    // Texto
    // ------------------------------------------------------------------

    fn begin_new_text(&mut self, editor: &mut Editor, position: Pos2) {
        let before = editor.snapshot();
        let id = editor.next_id();
        let annotation = Annotation::new(
            id,
            Shape::Text {
                pos: position,
                text: String::new(),
            },
            self.style,
        );
        editor.annotations.push(annotation);
        self.selected = Some(id);
        self.text_edit = Some(TextEditState {
            id,
            before,
            focus_pending: true,
        });
    }

    fn begin_edit_text(&mut self, editor: &Editor, id: u64) {
        self.selected = Some(id);
        self.text_edit = Some(TextEditState {
            id,
            before: editor.snapshot(),
            focus_pending: true,
        });
    }

    /// Termina la edición de texto: confirma (con historial) o cancela.
    pub fn finish_text_edit(&mut self, editor: &mut Editor, cancel: bool) {
        let Some(edit) = self.text_edit.take() else {
            return;
        };
        if cancel {
            editor.restore_annotations(edit.before.annotations);
            self.selected = None;
            return;
        }
        let blank = editor
            .find(edit.id)
            .is_some_and(|annotation| annotation.is_degenerate());
        if blank {
            editor
                .annotations
                .retain(|annotation| annotation.id != edit.id);
            self.selected = None;
        }
        if editor.annotations != edit.before.annotations {
            editor.record(edit.before);
        }
    }

    /// Caja de texto flotante sobre la anotación que se está escribiendo.
    pub fn show_text_editor(
        &mut self,
        ctx: &egui::Context,
        tf: &ViewTransform,
        editor: &mut Editor,
    ) {
        let Some(edit) = &mut self.text_edit else {
            return;
        };
        let Some(annotation) = editor.find_mut(edit.id) else {
            self.text_edit = None;
            return;
        };
        let font_size = (annotation.text_size() * tf.scale).max(10.0);
        let color = annotation.style.color;
        let Shape::Text { pos, text } = &mut annotation.shape else {
            self.text_edit = None;
            return;
        };
        let screen_pos = tf.to_screen(*pos);
        let backdrop = if color.r() as u16 + color.g() as u16 + color.b() as u16 > 380 {
            Color32::from_black_alpha(150)
        } else {
            Color32::from_white_alpha(190)
        };
        let mut outcome: Option<bool> = None;
        egui::Area::new(Id::unique("colibri_text_editor"))
            .fixed_pos(screen_pos)
            .order(Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(backdrop)
                    .stroke(Stroke::new(1.0, theme::ORANGE))
                    .corner_radius(CornerRadius::same(3))
                    .show(ui, |ui| {
                        let response = ui.add(
                            egui::TextEdit::singleline(text)
                                .font(FontId::proportional(font_size))
                                .text_color(color)
                                .frame(egui::Frame::NONE)
                                .margin(egui::Margin::same(2))
                                .hint_text("Escribe aquí")
                                .desired_width(font_size * 6.0),
                        );
                        if edit.focus_pending {
                            response.request_focus();
                            edit.focus_pending = false;
                        }
                        if ui.input(|i| i.key_pressed(Key::Escape)) {
                            outcome = Some(true);
                        } else if response.lost_focus() {
                            outcome = Some(false);
                        }
                    });
            });
        if let Some(cancel) = outcome {
            self.finish_text_edit(editor, cancel);
        }
    }

    // ------------------------------------------------------------------
    // Interacción con el lienzo
    // ------------------------------------------------------------------

    pub fn interact(
        &mut self,
        ui: &Ui,
        frame: &CanvasFrame,
        editor: &mut Editor,
        view: &mut ViewState,
    ) -> CanvasEvent {
        let response = &frame.response;
        let canvas = frame.canvas_rect.size();

        // Desplazamiento con botón central o Espacio + arrastrar, sea cual sea la herramienta.
        let space = ui.input(|i| i.key_down(Key::Space));
        if response.dragged_by(PointerButton::Middle)
            || (space && response.dragged_by(PointerButton::Primary))
        {
            view.pan_by(response.drag_delta(), canvas, frame.image_size);
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            return CanvasEvent::None;
        }
        if self.text_edit.is_some() {
            return CanvasEvent::None;
        }

        match self.tool {
            Tool::Select => self.interact_select(ui, frame, editor, view),
            Tool::Text => {
                self.interact_text(ui, frame, editor);
                CanvasEvent::None
            }
            Tool::Crop => {
                self.interact_crop(ui, frame, editor);
                CanvasEvent::None
            }
            _ => {
                self.interact_draw(ui, frame, editor);
                CanvasEvent::None
            }
        }
    }

    /// Dónde se pulsó el botón. `drag_started` llega tras mover el puntero unos píxeles,
    /// así que la posición actual ya no es el origen del gesto.
    fn press_pos(ui: &Ui, response: &egui::Response) -> Option<Pos2> {
        ui.input(|i| i.pointer.press_origin())
            .or_else(|| response.interact_pointer_pos())
    }

    fn image_bounds(editor: &Editor) -> Rect {
        let (w, h) = editor.size();
        Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32))
    }

    fn hit(editor: &Editor, point: Pos2, tolerance: f32) -> Option<u64> {
        editor
            .annotations
            .iter()
            .rev()
            .find(|annotation| annotation.hit_test(point, tolerance))
            .map(|annotation| annotation.id)
    }

    fn interact_select(
        &mut self,
        ui: &Ui,
        frame: &CanvasFrame,
        editor: &mut Editor,
        view: &mut ViewState,
    ) -> CanvasEvent {
        let response = &frame.response;
        let tf = frame.tf;
        let tolerance = HIT_TOLERANCE_PX / tf.scale;
        let image_at = |pos: Pos2| tf.to_image(pos);

        if response.hovered() {
            let over = response
                .hover_pos()
                .and_then(|pos| Self::hit(editor, image_at(pos), tolerance));
            ui.ctx().set_cursor_icon(if over.is_some() {
                CursorIcon::Move
            } else if view.fit {
                CursorIcon::Default
            } else {
                CursorIcon::Grab
            });
        }

        if response.drag_started_by(PointerButton::Primary)
            && let Some(pos) = Self::press_pos(ui, response)
        {
            let point = image_at(pos);
            match Self::hit(editor, point, tolerance) {
                Some(id) => {
                    self.select(Some(id), editor);
                    if let Some(original) = editor.find(id).cloned() {
                        self.drag = Some(Drag::Move {
                            before: editor.snapshot(),
                            id,
                            start: point,
                            original: Box::new(original),
                        });
                    }
                }
                None => {
                    self.select(None, editor);
                    self.drag = Some(Drag::Pan);
                }
            }
        }
        if response.dragged_by(PointerButton::Primary) {
            match &self.drag {
                Some(Drag::Move {
                    id,
                    start,
                    original,
                    ..
                }) => {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let delta = image_at(pos) - *start;
                        if let Some(target) = editor.find_mut(*id) {
                            let mut moved = (**original).clone();
                            moved.translate(delta);
                            *target = moved;
                        }
                    }
                }
                Some(Drag::Pan) => {
                    view.pan_by(
                        response.drag_delta(),
                        frame.canvas_rect.size(),
                        frame.image_size,
                    );
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                }
                _ => {}
            }
        }
        if response.drag_stopped() {
            if let Some(Drag::Move {
                before,
                id,
                original,
                ..
            }) = self.drag.take()
            {
                let changed = editor.find(id).is_some_and(|current| *current != *original);
                if changed {
                    editor.record(before);
                }
            }
            self.drag = None;
        }

        if response.double_clicked_by(PointerButton::Primary) {
            if let Some(pos) = response.interact_pointer_pos() {
                let target = Self::hit(editor, image_at(pos), tolerance);
                let is_text = target
                    .and_then(|id| editor.find(id))
                    .is_some_and(|annotation| matches!(annotation.shape, Shape::Text { .. }));
                match (target, is_text) {
                    (Some(id), true) => self.begin_edit_text(editor, id),
                    (Some(_), false) => {}
                    (None, _) => return CanvasEvent::ToggleZoom(pos),
                }
            }
        } else if response.clicked_by(PointerButton::Primary)
            && let Some(pos) = response.interact_pointer_pos()
        {
            let target = Self::hit(editor, image_at(pos), tolerance);
            self.select(target, editor);
        }
        CanvasEvent::None
    }

    fn interact_text(&mut self, ui: &Ui, frame: &CanvasFrame, editor: &mut Editor) {
        let response = &frame.response;
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Text);
        }
        if !response.clicked_by(PointerButton::Primary) {
            return;
        }
        let Some(pos) = response.interact_pointer_pos() else {
            return;
        };
        let point = frame.tf.to_image(pos);
        let tolerance = HIT_TOLERANCE_PX / frame.tf.scale;
        let existing_text = Self::hit(editor, point, tolerance).filter(|id| {
            editor
                .find(*id)
                .is_some_and(|annotation| matches!(annotation.shape, Shape::Text { .. }))
        });
        match existing_text {
            Some(id) => self.begin_edit_text(editor, id),
            None => {
                let clamped = point.clamp(Pos2::ZERO, Self::image_bounds(editor).max);
                self.begin_new_text(editor, clamped);
            }
        }
    }

    fn new_draft(&self, point: Pos2) -> Annotation {
        let shape = match self.tool {
            Tool::Arrow => Shape::Arrow { a: point, b: point },
            Tool::Rect => Shape::Rect { a: point, b: point },
            Tool::Ellipse => Shape::Ellipse { a: point, b: point },
            Tool::Pen => Shape::Pen {
                points: vec![point],
            },
            Tool::Highlight => Shape::Highlight {
                points: vec![point],
            },
            _ => Shape::Line { a: point, b: point },
        };
        Annotation::new(0, shape, self.style)
    }

    fn interact_draw(&mut self, ui: &Ui, frame: &CanvasFrame, editor: &mut Editor) {
        let response = &frame.response;
        let tf = frame.tf;
        let bounds = Self::image_bounds(editor);
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        let shift = ui.input(|i| i.modifiers.shift);

        if response.drag_started_by(PointerButton::Primary)
            && let Some(pos) = Self::press_pos(ui, response)
        {
            let point = tf.to_image(pos).clamp(bounds.min, bounds.max);
            self.draft = Some(self.new_draft(point));
            self.drag = Some(Drag::Draw);
            self.selected = None;
        }
        if response.dragged_by(PointerButton::Primary)
            && matches!(self.drag, Some(Drag::Draw))
            && let (Some(pos), Some(draft)) = (response.interact_pointer_pos(), &mut self.draft)
        {
            let point = tf.to_image(pos).clamp(bounds.min, bounds.max);
            let min_step = PEN_MIN_STEP_PX / tf.scale;
            match &mut draft.shape {
                Shape::Line { a, b } | Shape::Arrow { a, b } => {
                    *b = if shift {
                        snap_to_angle(*a, point)
                    } else {
                        point
                    };
                }
                Shape::Rect { a, b } | Shape::Ellipse { a, b } => {
                    *b = if shift {
                        snap_to_square(*a, point)
                    } else {
                        point
                    };
                }
                Shape::Pen { points } | Shape::Highlight { points } => {
                    if points
                        .last()
                        .is_none_or(|last| last.distance(point) >= min_step)
                    {
                        points.push(point);
                    }
                }
                Shape::Text { .. } => {}
            }
        }
        if response.drag_stopped() && matches!(self.drag, Some(Drag::Draw)) {
            self.drag = None;
            if let Some(mut draft) = self.draft.take()
                && !draft.is_degenerate()
            {
                draft.id = editor.next_id();
                let id = draft.id;
                editor.add_annotation(draft);
                self.selected = Some(id);
            }
        }
    }

    fn interact_crop(&mut self, ui: &Ui, frame: &CanvasFrame, editor: &mut Editor) {
        let response = &frame.response;
        let tf = frame.tf;
        let bounds = Self::image_bounds(editor);
        let Some(state) = self.crop else {
            return;
        };
        let aspect = state.preset.ratio();
        let screen_rect = tf.rect_to_screen(state.rect);

        if response.hovered()
            && let Some(pos) = response.hover_pos()
        {
            let icon = match crop::handle_at(screen_rect, pos, HANDLE_GRAB_PX) {
                Some(Handle::TopLeft | Handle::BottomRight) => CursorIcon::ResizeNwSe,
                Some(Handle::TopRight | Handle::BottomLeft) => CursorIcon::ResizeNeSw,
                Some(Handle::Top | Handle::Bottom) => CursorIcon::ResizeVertical,
                Some(Handle::Left | Handle::Right) => CursorIcon::ResizeHorizontal,
                None if screen_rect.contains(pos) => CursorIcon::Move,
                None => CursorIcon::Crosshair,
            };
            ui.ctx().set_cursor_icon(icon);
        }

        if response.drag_started_by(PointerButton::Primary)
            && let Some(pos) = Self::press_pos(ui, response)
        {
            let point = tf.to_image(pos);
            self.drag = Some(match crop::handle_at(screen_rect, pos, HANDLE_GRAB_PX) {
                Some(handle) => Drag::CropHandle(handle),
                None if screen_rect.contains(pos) => Drag::CropMove {
                    start: point,
                    original: state.rect,
                },
                None => Drag::CropNew {
                    anchor: point.clamp(bounds.min, bounds.max),
                },
            });
        }
        if response.dragged_by(PointerButton::Primary)
            && let (Some(pos), Some(crop_state)) = (response.interact_pointer_pos(), &mut self.crop)
        {
            let point = tf.to_image(pos);
            match &self.drag {
                Some(Drag::CropHandle(handle)) => {
                    crop_state.rect =
                        crop::drag_handle(crop_state.rect, *handle, point, aspect, bounds);
                }
                Some(Drag::CropMove { start, original }) => {
                    crop_state.rect = crop::shift_into(original.translate(point - *start), bounds);
                }
                Some(Drag::CropNew { anchor }) => {
                    crop_state.rect = crop::new_selection(*anchor, point, aspect, bounds);
                }
                _ => {}
            }
        }
        if response.drag_stopped() {
            self.drag = None;
            // Una selección nueva casi vacía (un simple clic) no debe dejar un recorte inservible.
            if let Some(crop_state) = &mut self.crop
                && (crop_state.rect.width() < crop::MIN_CROP_SIDE
                    || crop_state.rect.height() < crop::MIN_CROP_SIDE)
            {
                self.init_crop(editor);
            }
        }
    }

    // ------------------------------------------------------------------
    // Dibujo
    // ------------------------------------------------------------------

    /// Pinta anotaciones, borrador, selección y superposición de recorte.
    pub fn paint_scene(&self, painter: &Painter, tf: &ViewTransform, editor: &Editor, dark: bool) {
        let editing = self.text_edit.as_ref().map(|edit| edit.id);
        for annotation in &editor.annotations {
            if Some(annotation.id) != editing {
                paint_annotation(painter, annotation, tf);
            }
        }
        if let Some(draft) = &self.draft {
            paint_annotation(painter, draft, tf);
        }
        let accent = theme::warning_text(dark);
        if self.tool != Tool::Crop
            && editing.is_none()
            && let Some(annotation) = self.selected.and_then(|id| editor.find(id))
        {
            paint_selection(painter, annotation, tf, accent);
        }
        if let (Tool::Crop, Some(state)) = (self.tool, self.crop) {
            paint_crop_overlay(painter, tf, editor.size(), state.rect);
        }
    }
}

fn paint_crop_overlay(painter: &Painter, tf: &ViewTransform, size: (u32, u32), selection: Rect) {
    let image = tf.rect_to_screen(Rect::from_min_size(
        Pos2::ZERO,
        vec2(size.0 as f32, size.1 as f32),
    ));
    let sel = tf.rect_to_screen(selection);
    let dim = Color32::from_black_alpha(150);
    let bands = [
        Rect::from_min_max(image.min, Pos2::new(image.max.x, sel.min.y)),
        Rect::from_min_max(Pos2::new(image.min.x, sel.max.y), image.max),
        Rect::from_min_max(
            Pos2::new(image.min.x, sel.min.y),
            Pos2::new(sel.min.x, sel.max.y),
        ),
        Rect::from_min_max(
            Pos2::new(sel.max.x, sel.min.y),
            Pos2::new(image.max.x, sel.max.y),
        ),
    ];
    for band in bands {
        painter.rect_filled(band, CornerRadius::ZERO, dim);
    }
    painter.rect_stroke(
        sel,
        CornerRadius::ZERO,
        Stroke::new(1.5, Color32::WHITE),
        StrokeKind::Outside,
    );
    let thirds = Stroke::new(1.0, Color32::from_white_alpha(70));
    for i in 1..3 {
        let t = i as f32 / 3.0;
        let x = sel.min.x + sel.width() * t;
        let y = sel.min.y + sel.height() * t;
        painter.line_segment([Pos2::new(x, sel.min.y), Pos2::new(x, sel.max.y)], thirds);
        painter.line_segment([Pos2::new(sel.min.x, y), Pos2::new(sel.max.x, y)], thirds);
    }
    for handle in Handle::ALL {
        let square = Rect::from_center_size(handle.position(sel), Vec2::splat(HANDLE_DRAW_PX));
        painter.rect_filled(square, CornerRadius::same(2), theme::ORANGE);
        painter.rect_stroke(
            square,
            CornerRadius::same(2),
            Stroke::new(1.0, Color32::WHITE),
            StrokeKind::Middle,
        );
    }
    let label = format!(
        "{} × {} px",
        selection.width().round(),
        selection.height().round()
    );
    let galley = painter.layout_no_wrap(label, FontId::proportional(13.0), Color32::WHITE);
    let pill = Rect::from_min_size(
        Pos2::new(
            sel.min.x,
            (sel.min.y - galley.size().y - 12.0).max(image.min.y + 2.0),
        ),
        galley.size() + vec2(12.0, 6.0),
    );
    painter.rect_filled(pill, CornerRadius::same(5), Color32::from_black_alpha(190));
    painter.galley(pill.min + vec2(6.0, 3.0), galley, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbaImage;
    use std::sync::Arc;

    fn editor() -> Editor {
        Editor::new(Arc::new(RgbaImage::new(200, 100)), false)
    }

    #[test]
    fn snap_to_angle_makes_near_horizontal_lines_horizontal() {
        let snapped = snap_to_angle(Pos2::ZERO, Pos2::new(100.0, 8.0));
        assert!(snapped.y.abs() < 1e-3);
    }

    #[test]
    fn snap_to_angle_preserves_length() {
        let snapped = snap_to_angle(Pos2::ZERO, Pos2::new(30.0, 40.0));
        assert!((snapped.to_vec2().length() - 50.0).abs() < 1e-3);
    }

    #[test]
    fn snap_to_square_equalizes_sides() {
        let snapped = snap_to_square(Pos2::ZERO, Pos2::new(40.0, -10.0));
        assert_eq!((snapped.x, snapped.y), (40.0, -40.0));
    }

    #[test]
    fn switching_to_crop_creates_a_selection_inside_the_image() {
        let mut editor = editor();
        let mut tools = ToolState::default();
        tools.set_tool(Tool::Crop, &mut editor);
        let rect = tools.crop.map(|c| c.rect).unwrap_or(Rect::NOTHING);
        assert!(ToolState::image_bounds(&editor).contains_rect(rect));
    }

    #[test]
    fn leaving_crop_discards_the_selection() {
        let mut editor = editor();
        let mut tools = ToolState::default();
        tools.set_tool(Tool::Crop, &mut editor);
        tools.set_tool(Tool::Select, &mut editor);
        assert!(tools.crop.is_none());
    }

    #[test]
    fn apply_crop_shrinks_the_image_and_returns_to_select() {
        let mut editor = editor();
        let mut tools = ToolState::default();
        tools.set_tool(Tool::Crop, &mut editor);
        assert!(tools.apply_crop(&mut editor));
        assert!(editor.size().0 < 200 && tools.tool == Tool::Select);
    }

    #[test]
    fn crop_preset_forces_the_aspect_ratio() {
        let mut editor = editor();
        let mut tools = ToolState::default();
        tools.set_tool(Tool::Crop, &mut editor);
        tools.set_crop_preset(AspectPreset::Square, &editor);
        let rect = tools.crop.map(|c| c.rect).unwrap_or(Rect::NOTHING);
        assert!((rect.width() - rect.height()).abs() < 1e-3);
    }

    #[test]
    fn text_edit_with_content_is_recorded_once() {
        let mut editor = editor();
        let mut tools = ToolState::default();
        tools.begin_new_text(&mut editor, Pos2::new(10.0, 10.0));
        if let Some(Shape::Text { text, .. }) = editor.annotations.first_mut().map(|a| &mut a.shape)
        {
            text.push_str("Hola");
        }
        tools.finish_text_edit(&mut editor, false);
        editor.undo();
        assert!(editor.annotations.is_empty());
    }

    #[test]
    fn blank_text_edit_leaves_no_annotation_and_no_history() {
        let mut editor = editor();
        let mut tools = ToolState::default();
        tools.begin_new_text(&mut editor, Pos2::new(10.0, 10.0));
        tools.finish_text_edit(&mut editor, false);
        assert!(editor.annotations.is_empty() && !editor.can_undo());
    }

    #[test]
    fn cancelled_text_edit_restores_previous_annotations() {
        let mut editor = editor();
        let mut tools = ToolState::default();
        tools.begin_new_text(&mut editor, Pos2::new(10.0, 10.0));
        tools.finish_text_edit(&mut editor, true);
        assert!(editor.annotations.is_empty());
    }

    #[test]
    fn escape_returns_to_select_tool_before_deselecting() {
        let mut editor = editor();
        let mut tools = ToolState::default();
        tools.set_tool(Tool::Rect, &mut editor);
        assert!(tools.cancel(&mut editor));
        assert_eq!(tools.tool, Tool::Select);
    }

    #[test]
    fn can_cancel_matches_what_cancel_would_do() {
        let mut editor = editor();
        let mut tools = ToolState::default();
        assert!(!tools.can_cancel());
        tools.set_tool(Tool::Arrow, &mut editor);
        assert!(tools.can_cancel());
        assert!(tools.cancel(&mut editor));
        assert!(!tools.can_cancel());
    }

    #[test]
    fn escape_with_nothing_to_cancel_returns_false() {
        let mut editor = editor();
        let mut tools = ToolState::default();
        assert!(!tools.cancel(&mut editor));
    }

    #[test]
    fn delete_selected_removes_the_annotation() {
        let mut editor = editor();
        let mut tools = ToolState::default();
        let id = editor.next_id();
        editor.add_annotation(Annotation::new(
            id,
            Shape::Line {
                a: Pos2::ZERO,
                b: Pos2::new(50.0, 50.0),
            },
            tools.style,
        ));
        tools.select(Some(id), &editor);
        assert!(tools.delete_selected(&mut editor) && editor.annotations.is_empty());
    }
}
