//! Atajos de teclado: se traducen a `Action` y se ejecutan con el mismo código que los botones.

use egui::{Key, Modifiers, Popup};

use crate::app::{Action, ColibriApp, Mode};
use crate::editor::tools::Tool;
use crate::editor::transform::GeoOp;

const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = Modifiers {
    alt: false,
    ctrl: false,
    shift: true,
    mac_cmd: false,
    command: true,
};

const TOOL_KEYS: [Tool; 9] = [
    Tool::Select,
    Tool::Arrow,
    Tool::Rect,
    Tool::Ellipse,
    Tool::Line,
    Tool::Pen,
    Tool::Highlight,
    Tool::Text,
    Tool::Crop,
];

impl ColibriApp {
    /// Lee el teclado y devuelve las acciones pedidas en este fotograma.
    pub(crate) fn collect_shortcuts(&mut self, ctx: &egui::Context) -> Vec<Action> {
        let mut actions = Vec::new();
        // Con un diálogo abierto o un selector de archivos nativo, el teclado no es del visor.
        if !self.dialog.is_none() || self.is_busy() {
            return actions;
        }
        let typing = ctx.egui_wants_keyboard_input() || self.tools.is_editing_text();
        let viewer = self.mode == Mode::Viewer;
        let has_doc = self.doc.is_some();
        let viewing = viewer && has_doc;
        let editing = self.in_edit_mode();
        let crop_active = self.tools.tool == Tool::Crop;
        // Con un menú abierto, Esc es suyo: no se consume para que el menú se cierre solo.
        let menu_open = Popup::is_any_open(ctx);

        ctx.input_mut(|input| {
            let mut pressed = |modifiers: Modifiers, key: Key| input.consume_key(modifiers, key);

            if pressed(Modifiers::NONE, Key::F11) {
                actions.push(Action::ToggleFullscreen);
            }
            if pressed(Modifiers::NONE, Key::F1) {
                actions.push(Action::ToggleHelp);
            }
            if pressed(Modifiers::NONE, Key::F2) {
                actions.push(Action::ToggleAbout);
            }
            if typing {
                return;
            }
            if pressed(CTRL_SHIFT, Key::S) {
                actions.push(Action::SaveAs);
            }
            if pressed(CTRL, Key::S) {
                actions.push(Action::Save);
            }
            if pressed(CTRL, Key::O) {
                actions.push(Action::OpenDialog);
            }
            if pressed(Modifiers::NONE, Key::G) && !editing {
                actions.push(Action::ToggleGallery);
            }
            if pressed(Modifiers::SHIFT, Key::H) && editing {
                actions.push(Action::Geo(GeoOp::FlipHorizontal));
            }
            if pressed(Modifiers::NONE, Key::H) && !editing {
                actions.push(Action::ToggleBars);
            }
            if !menu_open && pressed(Modifiers::NONE, Key::Escape) {
                actions.push(Action::Escape);
            }
            if !viewing {
                return;
            }
            if pressed(CTRL, Key::E) {
                actions.push(Action::OpenWith);
            }
            if pressed(Modifiers::NONE, Key::E) {
                actions.push(Action::ToggleEdit);
            }
            let copy_event = input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Copy));
            // Ctrl+Mayús+C también puede llegar como `Event::Copy`: se mira antes que Ctrl+C.
            if input.consume_key(CTRL_SHIFT, Key::C) || (copy_event && input.modifiers.shift) {
                input
                    .events
                    .retain(|event| !matches!(event, egui::Event::Copy));
                actions.push(Action::CopyPath);
            } else if input.consume_key(CTRL, Key::C) || copy_event {
                actions.push(Action::Copy);
            }
            let mut pressed = |modifiers: Modifiers, key: Key| input.consume_key(modifiers, key);
            if !editing && pressed(CTRL, Key::R) {
                actions.push(Action::EditGeo(GeoOp::RotateCw));
            }
            if editing {
                if pressed(CTRL_SHIFT, Key::Z) || pressed(CTRL, Key::Y) {
                    actions.push(Action::Redo);
                }
                if pressed(CTRL, Key::Z) {
                    actions.push(Action::Undo);
                }
                if pressed(CTRL, Key::R) {
                    actions.push(Action::OpenResize);
                }
                if pressed(CTRL, Key::ArrowLeft) {
                    actions.push(Action::Geo(GeoOp::RotateCcw));
                }
                if pressed(CTRL, Key::ArrowRight) {
                    actions.push(Action::Geo(GeoOp::RotateCw));
                }
                if pressed(Modifiers::SHIFT, Key::V) {
                    actions.push(Action::Geo(GeoOp::FlipVertical));
                }
                for tool in TOOL_KEYS {
                    if pressed(Modifiers::NONE, tool.key()) {
                        actions.push(Action::SetTool(tool));
                    }
                }
                if pressed(Modifiers::NONE, Key::Delete) || pressed(Modifiers::NONE, Key::Backspace)
                {
                    actions.push(Action::DeleteSelected);
                }
                if crop_active && pressed(Modifiers::NONE, Key::Enter) {
                    actions.push(Action::ApplyCrop);
                }
            }
            if pressed(Modifiers::NONE, Key::ArrowLeft) {
                actions.push(Action::Previous);
            }
            if pressed(Modifiers::NONE, Key::ArrowRight) {
                actions.push(Action::Next);
            }
            if pressed(Modifiers::NONE, Key::Home) {
                actions.push(Action::First);
            }
            if pressed(Modifiers::NONE, Key::End) {
                actions.push(Action::Last);
            }
            if pressed(Modifiers::NONE, Key::Plus) || pressed(Modifiers::NONE, Key::Equals) {
                actions.push(Action::ZoomIn);
            }
            if pressed(Modifiers::NONE, Key::Minus) {
                actions.push(Action::ZoomOut);
            }
            if pressed(Modifiers::NONE, Key::Num0) {
                actions.push(Action::FitWindow);
            }
            if pressed(Modifiers::NONE, Key::Num1) {
                actions.push(Action::ActualSize);
            }
        });
        actions
    }
}
