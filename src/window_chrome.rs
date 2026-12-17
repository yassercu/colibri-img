//! Ventana sin barra de título nativa: título y botones flotantes, arrastre y redimensionado.

use egui::viewport::ResizeDirection;
use egui::{
    Align2, Area, Color32, CornerRadius, CursorIcon, Frame, Id, Margin, Order, PointerButton, Pos2,
    Rect, Response, RichText, Sense, Stroke, TextureHandle, Ui, Vec2, ViewportCommand, vec2,
};

use crate::app::{Action, ColibriApp};
use crate::bar::BarPosition;
use crate::branding;

/// Alto de la zona superior libre que arrastra la ventana.
const DRAG_STRIP_HEIGHT: f32 = 34.0;
/// Grosor de los bordes sensibles al redimensionado (puntos).
const EDGE_THICKNESS: f32 = 5.0;
/// Lado de las esquinas sensibles al redimensionado (puntos).
const CORNER_SIZE: f32 = 12.0;
const BUTTON_SIZE: Vec2 = vec2(38.0, 28.0);
const LOGO_SIDE: f32 = 16.0;
/// Rojo de «Cerrar» al pasar el ratón (convención de Windows, igual en ambos temas).
const CLOSE_HOVER: Color32 = Color32::from_rgb(0xC4, 0x2B, 0x1C);
/// Espacio (px) que ocupa el centro de la barra flotante superior, para no pisarla con el título.
const TOP_BAR_RESERVED: f32 = 470.0;
const TITLE_SEPARATOR: &str = "  ·  ";

/// Zonas sensibles al redimensionado: esquinas primero, bordes sin las esquinas.
pub fn resize_zones(screen: Rect) -> [(ResizeDirection, Rect); 8] {
    let corner = Vec2::splat(CORNER_SIZE);
    let (min, max) = (screen.min, screen.max);
    let horizontal = |y: f32| {
        Rect::from_min_max(
            Pos2::new(min.x + CORNER_SIZE, y),
            Pos2::new(max.x - CORNER_SIZE, y + EDGE_THICKNESS),
        )
    };
    let vertical = |x: f32| {
        Rect::from_min_max(
            Pos2::new(x, min.y + CORNER_SIZE),
            Pos2::new(x + EDGE_THICKNESS, max.y - CORNER_SIZE),
        )
    };
    [
        (ResizeDirection::NorthWest, Rect::from_min_size(min, corner)),
        (
            ResizeDirection::NorthEast,
            Rect::from_min_size(Pos2::new(max.x - CORNER_SIZE, min.y), corner),
        ),
        (
            ResizeDirection::SouthWest,
            Rect::from_min_size(Pos2::new(min.x, max.y - CORNER_SIZE), corner),
        ),
        (
            ResizeDirection::SouthEast,
            Rect::from_min_size(max - corner, corner),
        ),
        (ResizeDirection::North, horizontal(min.y)),
        (ResizeDirection::South, horizontal(max.y - EDGE_THICKNESS)),
        (ResizeDirection::West, vertical(min.x)),
        (ResizeDirection::East, vertical(max.x - EDGE_THICKNESS)),
    ]
}

/// Dirección de redimensionado bajo el puntero, si está en un borde o una esquina.
pub fn zone_at(screen: Rect, pos: Pos2) -> Option<ResizeDirection> {
    resize_zones(screen)
        .into_iter()
        .find(|(_, rect)| rect.contains(pos))
        .map(|(direction, _)| direction)
}

pub fn resize_cursor(direction: ResizeDirection) -> CursorIcon {
    match direction {
        ResizeDirection::North => CursorIcon::ResizeNorth,
        ResizeDirection::South => CursorIcon::ResizeSouth,
        ResizeDirection::East => CursorIcon::ResizeEast,
        ResizeDirection::West => CursorIcon::ResizeWest,
        ResizeDirection::NorthEast => CursorIcon::ResizeNorthEast,
        ResizeDirection::NorthWest => CursorIcon::ResizeNorthWest,
        ResizeDirection::SouthEast => CursorIcon::ResizeSouthEast,
        ResizeDirection::SouthWest => CursorIcon::ResizeSouthWest,
    }
}

/// Texto del título flotante: nombre de la app y, si hay imagen, su nombre de archivo.
pub fn title_text(file_name: Option<&str>) -> String {
    match file_name {
        Some(name) => format!("{}{TITLE_SEPARATOR}{name}", branding::APP_NAME),
        None => branding::APP_NAME.to_owned(),
    }
}

/// Ancho máximo del título para no pisar la barra flotante cuando está arriba.
pub fn max_title_width(screen_width: f32, bar_on_top: bool) -> f32 {
    if bar_on_top {
        ((screen_width - TOP_BAR_RESERVED) / 2.0 - 24.0).clamp(30.0, 420.0)
    } else {
        420.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowButton {
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl WindowButton {
    /// Botones visibles, de izquierda a derecha: maximizar alterna con restaurar.
    pub fn set(maximized: bool) -> [Self; 3] {
        [
            Self::Minimize,
            if maximized {
                Self::Restore
            } else {
                Self::Maximize
            },
            Self::Close,
        ]
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            Self::Minimize => "Minimizar",
            Self::Maximize => "Maximizar",
            Self::Restore => "Restaurar",
            Self::Close => "Cerrar (Esc)",
        }
    }

    pub fn action(self) -> Action {
        match self {
            Self::Minimize => Action::Minimize,
            Self::Maximize | Self::Restore => Action::ToggleMaximize,
            Self::Close => Action::CloseWindow,
        }
    }
}

/// Icono fino del botón de ventana.
fn paint_window_icon(ui: &Ui, rect: Rect, button: WindowButton, color: Color32) {
    let painter = ui.painter();
    let stroke = Stroke::new(1.2, color);
    let center = rect.center();
    let half = 5.0;
    match button {
        WindowButton::Minimize => {
            painter.line_segment(
                [
                    Pos2::new(center.x - half, center.y + 2.0),
                    Pos2::new(center.x + half, center.y + 2.0),
                ],
                stroke,
            );
        }
        WindowButton::Maximize => {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::splat(half * 2.0)),
                CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Middle,
            );
        }
        WindowButton::Restore => {
            let size = Vec2::splat(half * 2.0 - 2.0);
            let front = Rect::from_min_size(center + vec2(-half, -half + 2.0), size);
            let back = Rect::from_min_size(center + vec2(-half + 2.0, -half), size);
            painter.rect_stroke(
                front,
                CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Middle,
            );
            painter.line_segment([back.left_top(), back.right_top()], stroke);
            painter.line_segment([back.right_top(), back.right_bottom()], stroke);
            painter.line_segment(
                [
                    back.right_bottom(),
                    Pos2::new(back.right_bottom().x, front.top()),
                ],
                stroke,
            );
            painter.line_segment(
                [back.left_top(), Pos2::new(front.left(), back.top())],
                stroke,
            );
        }
        WindowButton::Close => {
            painter.line_segment(
                [center + vec2(-half, -half), center + vec2(half, half)],
                stroke,
            );
            painter.line_segment(
                [center + vec2(-half, half), center + vec2(half, -half)],
                stroke,
            );
        }
    }
}

fn window_button(ui: &mut Ui, button: WindowButton) -> Response {
    let (rect, response) = ui.allocate_exact_size(BUTTON_SIZE, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, button.tooltip()));
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let is_close = button == WindowButton::Close;
        let active = response.hovered() || response.has_focus();
        let (fill, color) = if is_close && active {
            (CLOSE_HOVER, Color32::WHITE)
        } else if active {
            (
                visuals.widgets.hovered.weak_bg_fill,
                visuals.strong_text_color(),
            )
        } else {
            (
                Color32::TRANSPARENT,
                visuals.widgets.inactive.fg_stroke.color,
            )
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(crate::theme::CORNER), fill);
        paint_window_icon(ui, rect, button, color);
    }
    response.on_hover_text(button.tooltip())
}

/// Minimizar, maximizar/restaurar y cerrar. Con `right_to_left` se añaden de derecha a izquierda.
pub fn window_buttons(
    ui: &mut Ui,
    maximized: bool,
    right_to_left: bool,
    actions: &mut Vec<Action>,
) {
    let mut set = WindowButton::set(maximized);
    if right_to_left {
        set.reverse();
    }
    for button in set {
        if window_button(ui, button).clicked() {
            actions.push(button.action());
        }
    }
}

/// Logo pequeño para el título.
pub fn logo_image(logo: &TextureHandle) -> egui::Image<'_> {
    egui::Image::new((logo.id(), Vec2::splat(LOGO_SIDE))).corner_radius(3)
}

/// Arrastre y doble clic sobre una zona de título: mover y maximizar/restaurar la ventana.
pub fn handle_title_response(ctx: &egui::Context, response: &Response, actions: &mut Vec<Action>) {
    if response.double_clicked_by(PointerButton::Primary) {
        actions.push(Action::ToggleMaximize);
    } else if response.drag_started_by(PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

/// Sombra nativa de DWM para la ventana sin decoración (Windows 10/11).
#[cfg(windows)]
mod native {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
    use windows_sys::Win32::UI::Controls::MARGINS;

    pub fn enable_shadow(window: &impl HasWindowHandle) -> Result<(), String> {
        let handle = window.window_handle().map_err(|error| error.to_string())?;
        let RawWindowHandle::Win32(win) = handle.as_raw() else {
            return Err("el identificador de ventana no es de Win32".to_owned());
        };
        let margins = MARGINS {
            cxLeftWidth: 1,
            cxRightWidth: 1,
            cyTopHeight: 1,
            cyBottomHeight: 1,
        };
        // SAFETY: `hwnd` pertenece a la ventana viva de eframe y `margins` vive durante la llamada.
        let result = unsafe { DwmExtendFrameIntoClientArea(win.hwnd.get() as _, &margins) };
        if result < 0 {
            Err(format!("DwmExtendFrameIntoClientArea devolvió {result:#x}"))
        } else {
            Ok(())
        }
    }
}

impl ColibriApp {
    /// Activa una sola vez la sombra nativa (sin ella, una ventana sin decoración se ve plana).
    pub(crate) fn apply_native_shadow(&mut self, frame: &eframe::Frame) {
        if self.shadow_applied {
            return;
        }
        self.shadow_applied = true;
        #[cfg(windows)]
        if let Err(error) = native::enable_shadow(frame) {
            // Es solo estético: la ventana funciona igual, pero se deja constancia.
            eprintln!("No se pudo activar la sombra de la ventana: {error}");
        }
        #[cfg(not(windows))]
        let _ = frame;
    }

    /// Lee de la ventana si está maximizada (el sistema puede cambiarlo sin avisar a la app).
    pub(crate) fn sync_window_state(&mut self, ctx: &egui::Context) {
        self.maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    }

    /// Bordes y esquinas para redimensionar, y contorno fino de la ventana.
    pub(crate) fn show_resize_borders(&self, ctx: &egui::Context) {
        if self.fullscreen || self.maximized {
            return;
        }
        let screen = ctx.content_rect();
        let color = if self.dark() {
            Color32::from_white_alpha(26)
        } else {
            Color32::from_black_alpha(60)
        };
        ctx.layer_painter(egui::LayerId::new(
            Order::Foreground,
            Id::unique("colibri_window_outline"),
        ))
        .rect_stroke(
            screen,
            CornerRadius::ZERO,
            Stroke::new(1.0, color),
            egui::StrokeKind::Inside,
        );
        let (pointer, pressed) = ctx.input(|i| {
            (
                i.pointer.hover_pos(),
                i.pointer.button_pressed(PointerButton::Primary),
            )
        });
        let Some(direction) = pointer.and_then(|pos| zone_at(screen, pos)) else {
            return;
        };
        ctx.set_cursor_icon(resize_cursor(direction));
        if pressed {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }

    /// Título y botones flotantes (modo Vista y galería). En Edición van dentro de la barra.
    pub(crate) fn show_window_chrome(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if self.fullscreen {
            self.chrome_hovered = false;
            return;
        }
        let screen = ctx.content_rect();
        self.show_drag_strip(ctx, screen, actions);

        let opacity = self.chrome_opacity(ctx);
        if opacity <= 0.01 {
            self.chrome_hovered = false;
            return;
        }
        let fill = ctx.global_style().visuals.window_fill.gamma_multiply(0.62);
        let capsule = |opacity: f32| {
            Frame::NONE
                .fill(fill.gamma_multiply(opacity))
                .corner_radius(CornerRadius::same(255))
                .inner_margin(Margin::symmetric(8, 3))
        };

        let bar_on_top = self.settings.bar_position == BarPosition::Top && self.show_bars;
        let title = title_text(self.doc.as_ref().map(|doc| doc.name()).as_deref());
        let max_width = max_title_width(screen.width(), bar_on_top);
        let logo = self.logo.clone();
        let title_area = Area::new(Id::unique("colibri_window_title"))
            .order(Order::Foreground)
            .anchor(Align2::LEFT_TOP, vec2(10.0, 8.0))
            .show(ctx, |ui| {
                ui.set_opacity(opacity);
                let inner = capsule(1.0).show(ui, |ui| {
                    ui.set_max_width(max_width);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if let Some(logo) = &logo {
                            ui.add(logo_image(logo));
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(title)
                                    .size(12.5)
                                    .color(ui.visuals().widgets.inactive.fg_stroke.color),
                            )
                            .truncate()
                            .selectable(false),
                        );
                    });
                });
                ui.interact(
                    inner.response.rect,
                    Id::unique("colibri_window_title_drag"),
                    Sense::click_and_drag(),
                )
            });
        handle_title_response(ctx, &title_area.inner, actions);

        let maximized = self.maximized;
        let buttons_area = Area::new(Id::unique("colibri_window_buttons"))
            .order(Order::Foreground)
            .anchor(Align2::RIGHT_TOP, vec2(-8.0, 6.0))
            .show(ctx, |ui| {
                ui.set_opacity(opacity);
                capsule(1.0)
                    .inner_margin(Margin::symmetric(3, 1))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 1.0;
                        ui.horizontal(|ui| window_buttons(ui, maximized, false, actions));
                    });
            });
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        self.chrome_hovered = pointer.is_some_and(|pos| {
            title_area.response.rect.expand(8.0).contains(pos)
                || buttons_area.response.rect.expand(8.0).contains(pos)
        });
    }

    /// Franja superior invisible: arrastrarla mueve la ventana y el doble clic la maximiza.
    fn show_drag_strip(&self, ctx: &egui::Context, screen: Rect, actions: &mut Vec<Action>) {
        let strip = Rect::from_min_size(screen.min, vec2(screen.width(), DRAG_STRIP_HEIGHT));
        let area = Area::new(Id::unique("colibri_drag_strip"))
            .order(Order::Middle)
            .fixed_pos(strip.min)
            .show(ctx, |ui| {
                let (_, response) = ui.allocate_exact_size(strip.size(), Sense::click_and_drag());
                response
            });
        handle_title_response(ctx, &area.inner, actions);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))
    }

    #[test]
    fn corners_resize_diagonally() {
        assert_eq!(
            zone_at(screen(), Pos2::new(2.0, 2.0)),
            Some(ResizeDirection::NorthWest)
        );
        assert_eq!(
            zone_at(screen(), Pos2::new(998.0, 698.0)),
            Some(ResizeDirection::SouthEast)
        );
        assert_eq!(
            zone_at(screen(), Pos2::new(998.0, 2.0)),
            Some(ResizeDirection::NorthEast)
        );
        assert_eq!(
            zone_at(screen(), Pos2::new(2.0, 698.0)),
            Some(ResizeDirection::SouthWest)
        );
    }

    #[test]
    fn edges_resize_in_one_axis() {
        assert_eq!(
            zone_at(screen(), Pos2::new(500.0, 1.0)),
            Some(ResizeDirection::North)
        );
        assert_eq!(
            zone_at(screen(), Pos2::new(500.0, 699.0)),
            Some(ResizeDirection::South)
        );
        assert_eq!(
            zone_at(screen(), Pos2::new(1.0, 350.0)),
            Some(ResizeDirection::West)
        );
        assert_eq!(
            zone_at(screen(), Pos2::new(999.0, 350.0)),
            Some(ResizeDirection::East)
        );
    }

    #[test]
    fn the_interior_is_not_a_resize_zone() {
        assert_eq!(zone_at(screen(), Pos2::new(500.0, 350.0)), None);
        assert_eq!(
            zone_at(screen(), Pos2::new(EDGE_THICKNESS + 1.0, 350.0)),
            None
        );
    }

    #[test]
    fn zones_stay_inside_the_window_and_do_not_overlap() {
        let zones = resize_zones(screen());
        for (index, (_, rect)) in zones.iter().enumerate() {
            assert!(screen().contains_rect(*rect));
            for (_, other) in zones.iter().skip(index + 1) {
                // Tocarse en el borde es válido; lo que no puede haber es área compartida.
                assert!(
                    !rect.intersect(*other).is_positive(),
                    "{rect:?} pisa a {other:?}"
                );
            }
        }
    }

    #[test]
    fn every_direction_has_its_own_cursor() {
        let cursors: Vec<CursorIcon> = resize_zones(screen())
            .into_iter()
            .map(|(direction, _)| resize_cursor(direction))
            .collect();
        for (index, cursor) in cursors.iter().enumerate() {
            assert!(!cursors[index + 1..].contains(cursor));
        }
    }

    #[test]
    fn maximize_button_toggles_with_restore() {
        assert_eq!(
            WindowButton::set(false),
            [
                WindowButton::Minimize,
                WindowButton::Maximize,
                WindowButton::Close
            ]
        );
        assert_eq!(
            WindowButton::set(true),
            [
                WindowButton::Minimize,
                WindowButton::Restore,
                WindowButton::Close
            ]
        );
    }

    #[test]
    fn window_buttons_map_to_actions() {
        assert_eq!(WindowButton::Minimize.action(), Action::Minimize);
        assert_eq!(WindowButton::Maximize.action(), Action::ToggleMaximize);
        assert_eq!(WindowButton::Restore.action(), Action::ToggleMaximize);
        assert_eq!(WindowButton::Close.action(), Action::CloseWindow);
    }

    #[test]
    fn title_includes_the_file_name_when_there_is_one() {
        assert_eq!(title_text(None), "Colibri IMG");
        assert_eq!(title_text(Some("a.png")), "Colibri IMG  ·  a.png");
    }

    #[test]
    fn title_shrinks_next_to_a_top_bar_in_small_windows() {
        assert!(max_title_width(720.0, true) < max_title_width(720.0, false));
        assert!(max_title_width(100.0, true) >= 30.0);
    }
}
