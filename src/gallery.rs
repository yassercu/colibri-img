//! Galería: cuadrícula virtualizada de miniaturas con carga perezosa.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use egui::{
    Color32, ColorImage, CornerRadius, Key, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
};

use crate::context_menu::{self, ThumbCommand};
use crate::error::file_label;
use crate::loader::{THUMB_SIDE, ThumbPool};
use crate::theme;

pub const MIN_THUMB: f32 = 80.0;
pub const MAX_THUMB: f32 = THUMB_SIDE as f32;
pub const DEFAULT_THUMB: f32 = 150.0;
const GAP: f32 = 10.0;
const CELL_PADDING: f32 = 6.0;
const LABEL_HEIGHT: f32 = 20.0;
/// Miniaturas máximas en memoria antes de descartar las menos usadas.
const MAX_CACHED_THUMBS: usize = 600;
/// Por debajo de este tamaño de miniatura no se muestra el nombre.
const MIN_THUMB_FOR_LABEL: f32 = 100.0;

enum ThumbEntry {
    Ready {
        texture: TextureHandle,
        size: Vec2,
        last_used: u64,
    },
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryAction {
    None,
    /// Abrir la imagen con este índice en el visor.
    Open(usize),
    /// Orden elegida en el menú del clic derecho de una miniatura.
    Context {
        index: usize,
        command: ThumbCommand,
    },
}

pub struct Gallery {
    pub thumb_size: f32,
    pub selected: usize,
    cache: HashMap<PathBuf, ThumbEntry>,
    pool: ThumbPool,
    frame: u64,
    scroll_to: Option<usize>,
    scroll_y: f32,
}

/// Columnas que caben en `width` para celdas de `cell_width`.
pub fn column_count(width: f32, cell_width: f32) -> usize {
    (((width + GAP) / (cell_width + GAP)).floor() as usize).max(1)
}

/// Nuevo índice seleccionado tras una pulsación de flecha (sin dar la vuelta).
pub fn move_selection(selected: usize, len: usize, columns: usize, key: Key) -> usize {
    if len == 0 {
        return 0;
    }
    let last = len - 1;
    match key {
        Key::ArrowLeft => selected.saturating_sub(1),
        Key::ArrowRight => (selected + 1).min(last),
        Key::ArrowUp => selected.saturating_sub(columns),
        Key::ArrowDown => (selected + columns).min(last),
        Key::Home => 0,
        Key::End => last,
        _ => selected,
    }
}

impl Gallery {
    pub fn new(ctx: &egui::Context, thumb_size: f32) -> Self {
        Self {
            thumb_size: thumb_size.clamp(MIN_THUMB, MAX_THUMB),
            selected: 0,
            cache: HashMap::new(),
            pool: ThumbPool::new(ctx),
            frame: 0,
            scroll_to: None,
            scroll_y: 0.0,
        }
    }

    /// Prepara la galería al abrirse: selecciona la imagen actual y la deja visible.
    pub fn enter(&mut self, current: usize) {
        self.selected = current;
        self.scroll_to = Some(current);
    }

    /// Olvida la miniatura de un archivo que cambió en disco.
    pub fn invalidate(&mut self, path: &Path) {
        self.cache.remove(path);
    }

    /// Olvida todas las miniaturas (cambio de carpeta).
    pub fn clear(&mut self) {
        self.cache.clear();
    }

    fn collect_results(&mut self, ctx: &egui::Context) {
        for result in self.pool.poll() {
            let entry = match result.image {
                Ok(image) => {
                    let size = [image.width() as usize, image.height() as usize];
                    let color = ColorImage::from_rgba_unmultiplied(size, image.as_raw());
                    ThumbEntry::Ready {
                        texture: ctx.load_texture(
                            format!("thumb:{}", result.path.display()),
                            color,
                            TextureOptions::LINEAR,
                        ),
                        size: vec2(size[0] as f32, size[1] as f32),
                        last_used: self.frame,
                    }
                }
                Err(_) => ThumbEntry::Failed,
            };
            self.cache.insert(result.path, entry);
        }
        self.evict_if_needed();
    }

    fn evict_if_needed(&mut self) {
        while self.cache.len() > MAX_CACHED_THUMBS {
            let oldest = self
                .cache
                .iter()
                .filter_map(|(path, entry)| match entry {
                    ThumbEntry::Ready { last_used, .. } => Some((path.clone(), *last_used)),
                    ThumbEntry::Failed => None,
                })
                .min_by_key(|(_, used)| *used)
                .map(|(path, _)| path);
            match oldest {
                Some(path) => {
                    self.cache.remove(&path);
                }
                None => break,
            }
        }
    }

    fn handle_keys(&mut self, ui: &Ui, len: usize, columns: usize) -> GalleryAction {
        if ui.egui_wants_keyboard_input() || len == 0 {
            return GalleryAction::None;
        }
        let before = self.selected;
        for key in [
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowDown,
            Key::Home,
            Key::End,
        ] {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                self.selected = move_selection(self.selected, len, columns, key);
            }
        }
        if self.selected != before {
            self.scroll_to = Some(self.selected);
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)) {
            return GalleryAction::Open(self.selected.min(len - 1));
        }
        GalleryAction::None
    }

    /// Dibuja la galería. `current` es el índice de la imagen abierta en el visor.
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        files: &[PathBuf],
        current: usize,
        dark: bool,
    ) -> GalleryAction {
        self.frame += 1;
        self.collect_results(ui.ctx());
        let mut action = GalleryAction::None;

        ui.horizontal(|ui| {
            ui.label(RichText::new("Galería").heading());
            ui.label(RichText::new(format!("{} imágenes", files.len())).weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(
                    egui::Slider::new(&mut self.thumb_size, MIN_THUMB..=MAX_THUMB)
                        .show_value(false)
                        .text("Tamaño de miniaturas"),
                );
            });
        });
        ui.add_space(2.0);

        if files.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new("Esta carpeta no contiene imágenes compatibles.").weak());
            });
            return action;
        }
        self.selected = self.selected.min(files.len() - 1);

        let show_label = self.thumb_size >= MIN_THUMB_FOR_LABEL;
        let cell = vec2(
            self.thumb_size + CELL_PADDING * 2.0,
            self.thumb_size + CELL_PADDING * 2.0 + if show_label { LABEL_HEIGHT } else { 0.0 },
        );
        let columns = column_count(ui.available_width() - 14.0, cell.x);
        let rows = files.len().div_ceil(columns);
        action = self.handle_keys(ui, files.len(), columns);

        let mut area = ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(target) = self.scroll_to.take() {
            area = area.vertical_scroll_offset(self.offset_to_show(
                target / columns,
                cell.y,
                ui.available_height(),
            ));
        }
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        let mut wanted: Vec<PathBuf> = Vec::new();
        let mut clicked: Option<usize> = None;
        let mut double_clicked: Option<usize> = None;
        let mut right_clicked: Option<usize> = None;
        let mut menu_command: Option<(usize, ThumbCommand)> = None;
        let menu_entries = context_menu::gallery_entries();
        let output = area.show_rows(ui, cell.y, rows, |ui, range| {
            for row in range {
                ui.horizontal(|ui| {
                    for (index, path) in files.iter().enumerate().skip(row * columns).take(columns)
                    {
                        let response = self.paint_cell(
                            ui,
                            path,
                            cell,
                            index == self.selected,
                            index == current,
                            show_label,
                            dark,
                        );
                        if !self.cache.contains_key(path) {
                            wanted.push(path.clone());
                        }
                        if response.clicked() {
                            clicked = Some(index);
                        }
                        if response.double_clicked() {
                            double_clicked = Some(index);
                        }
                        if response.secondary_clicked() {
                            right_clicked = Some(index);
                        }
                        response.context_menu(|ui| {
                            if let Some(command) = context_menu::show_entries(ui, &menu_entries) {
                                menu_command = Some((index, command));
                            }
                        });
                    }
                });
            }
        });
        self.scroll_y = output.state.clamped_offset().y;

        if let Some(index) = clicked {
            self.selected = index;
        }
        if let Some(index) = right_clicked {
            self.selected = index;
        }
        if let Some(index) = double_clicked {
            action = GalleryAction::Open(index);
        }
        if let Some((index, command)) = menu_command {
            action = GalleryAction::Context { index, command };
        }
        self.pool.request(wanted);
        action
    }

    /// Desplazamiento vertical necesario para que `row` quede visible.
    fn offset_to_show(&self, row: usize, cell_height: f32, viewport: f32) -> f32 {
        let top = row as f32 * (cell_height + GAP);
        let bottom = top + cell_height;
        if top < self.scroll_y {
            top
        } else if bottom > self.scroll_y + viewport {
            bottom - viewport
        } else {
            self.scroll_y
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_cell(
        &mut self,
        ui: &mut Ui,
        path: &Path,
        cell: Vec2,
        selected: bool,
        is_current: bool,
        show_label: bool,
        dark: bool,
    ) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(cell, Sense::click());
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let visuals = ui.visuals();
        let fill = if response.hovered() {
            visuals.widgets.hovered.weak_bg_fill
        } else {
            visuals.widgets.inactive.weak_bg_fill
        };
        let painter = ui.painter();
        let rounding = CornerRadius::same(8);
        painter.rect_filled(rect, rounding, fill);

        let thumb_area = Rect::from_min_size(
            rect.min + Vec2::splat(CELL_PADDING),
            Vec2::splat(self.thumb_size),
        );
        match self.cache.get_mut(path) {
            Some(ThumbEntry::Ready {
                texture,
                size,
                last_used,
            }) => {
                *last_used = self.frame;
                let scale = (thumb_area.width() / size.x).min(thumb_area.height() / size.y);
                let drawn = Rect::from_center_size(thumb_area.center(), *size * scale);
                painter.image(
                    texture.id(),
                    drawn,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            Some(ThumbEntry::Failed) => {
                painter.text(
                    thumb_area.center(),
                    egui::Align2::CENTER_CENTER,
                    "No se pudo leer",
                    egui::FontId::proportional(12.0),
                    visuals.error_fg_color,
                );
            }
            None => {
                painter.rect_filled(
                    thumb_area.shrink(1.0),
                    CornerRadius::same(4),
                    visuals.extreme_bg_color,
                );
            }
        }

        if show_label {
            let label_rect = Rect::from_min_size(
                pos2(rect.min.x + CELL_PADDING, rect.max.y - LABEL_HEIGHT - 2.0),
                vec2(cell.x - CELL_PADDING * 2.0, LABEL_HEIGHT),
            );
            let mut job = egui::text::LayoutJob::simple(
                file_label(path),
                egui::FontId::proportional(12.0),
                visuals.text_color(),
                label_rect.width(),
            );
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            let galley = painter.layout_job(job);
            let pos = pos2(
                label_rect.center().x - galley.size().x / 2.0,
                label_rect.center().y - galley.size().y / 2.0,
            );
            painter.galley(pos, galley, visuals.text_color());
        }

        if selected {
            painter.rect_stroke(
                rect,
                rounding,
                Stroke::new(2.5, theme::accent_text(dark)),
                StrokeKind::Inside,
            );
        }
        if is_current {
            let inner = if selected { rect.shrink(3.5) } else { rect };
            painter.rect_stroke(
                inner,
                rounding,
                Stroke::new(2.0, theme::warning_text(dark)),
                StrokeKind::Inside,
            );
        }
        response.on_hover_text(file_label(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_count_is_at_least_one() {
        assert_eq!(column_count(10.0, 200.0), 1);
    }

    #[test]
    fn column_count_fits_cells_with_gaps() {
        // 3 celdas de 100 + 2 huecos de 10 = 320.
        assert_eq!(column_count(320.0, 100.0), 3);
    }

    #[test]
    fn right_arrow_advances_selection() {
        assert_eq!(move_selection(2, 10, 4, Key::ArrowRight), 3);
    }

    #[test]
    fn right_arrow_stops_at_last_image() {
        assert_eq!(move_selection(9, 10, 4, Key::ArrowRight), 9);
    }

    #[test]
    fn down_arrow_moves_one_row() {
        assert_eq!(move_selection(1, 20, 4, Key::ArrowDown), 5);
    }

    #[test]
    fn down_arrow_is_clamped_to_last_image() {
        assert_eq!(move_selection(8, 10, 4, Key::ArrowDown), 9);
    }

    #[test]
    fn up_arrow_does_not_go_below_zero() {
        assert_eq!(move_selection(2, 20, 4, Key::ArrowUp), 0);
    }

    #[test]
    fn home_and_end_jump_to_the_ends() {
        assert_eq!(
            (
                move_selection(5, 10, 4, Key::Home),
                move_selection(5, 10, 4, Key::End)
            ),
            (0, 9)
        );
    }
}
