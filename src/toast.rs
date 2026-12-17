//! Avisos temporales (toasts). Los errores nunca se silencian: se muestran aquí.

use std::time::{Duration, Instant};

use egui::{Align2, CornerRadius, Frame, Margin, RichText, Sense, Stroke, Vec2};

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Debug)]
struct Toast {
    id: u64,
    kind: ToastKind,
    text: String,
    created: Instant,
}

impl Toast {
    fn lifetime(&self) -> Duration {
        match self.kind {
            ToastKind::Error => Duration::from_secs(9),
            _ => Duration::from_secs(4),
        }
    }

    fn expired(&self) -> bool {
        self.created.elapsed() >= self.lifetime()
    }
}

#[derive(Debug, Default)]
pub struct Toasts {
    items: Vec<Toast>,
    next_id: u64,
}

const MAX_TOASTS: usize = 4;

impl Toasts {
    pub fn push(&mut self, kind: ToastKind, text: impl Into<String>) {
        self.next_id += 1;
        self.items.push(Toast {
            id: self.next_id,
            kind,
            text: text.into(),
            created: Instant::now(),
        });
        if self.items.len() > MAX_TOASTS {
            self.items.remove(0);
        }
    }

    pub fn info(&mut self, text: impl Into<String>) {
        self.push(ToastKind::Info, text);
    }

    pub fn success(&mut self, text: impl Into<String>) {
        self.push(ToastKind::Success, text);
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.push(ToastKind::Error, text);
    }

    /// Pinta los avisos; `bottom_offset` deja libre la barra de estado.
    pub fn show(&mut self, ctx: &egui::Context, bottom_offset: f32, dark: bool) {
        self.items.retain(|toast| !toast.expired());
        if self.items.is_empty() {
            return;
        }
        let mut dismissed = None;
        let mut next_expiry = Duration::from_secs(60);
        egui::Area::new(egui::Id::unique("colibri_toasts"))
            .anchor(
                Align2::CENTER_BOTTOM,
                Vec2::new(0.0, -(bottom_offset + 12.0)),
            )
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                ui.set_max_width(520.0);
                for toast in &self.items {
                    let (accent, label) = match toast.kind {
                        ToastKind::Info => (theme::accent_text(dark), "Aviso"),
                        ToastKind::Success => (theme::MINT, "Hecho"),
                        ToastKind::Error => (ctx.global_style().visuals.error_fg_color, "Error"),
                    };
                    let response = Frame::NONE
                        .fill(ui.visuals().window_fill)
                        .stroke(Stroke::new(1.5, accent))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 9))
                        .shadow(ui.visuals().popup_shadow)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(label).color(accent).strong());
                                ui.label(&toast.text);
                            });
                        })
                        .response
                        .interact(Sense::click())
                        .on_hover_text("Haz clic para cerrar");
                    if response.clicked() {
                        dismissed = Some(toast.id);
                    }
                    ui.add_space(6.0);
                    next_expiry =
                        next_expiry.min(toast.lifetime().saturating_sub(toast.created.elapsed()));
                }
            });
        if let Some(id) = dismissed {
            self.items.retain(|toast| toast.id != id);
        }
        ctx.request_repaint_after(next_expiry + Duration::from_millis(30));
    }
}
