//! Núcleo de edición: imagen, anotaciones editables e historial.

pub mod annotations;
pub mod aspect;
pub mod crop;
pub mod font;
pub mod history;
pub mod paint;
pub mod raster;
pub mod resize;
pub mod tools;
pub mod transform;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::Pos2;
use image::RgbaImage;

use annotations::{Annotation, Style};
use history::History;
use transform::{GeoOp, PixelRect};

/// Memoria máxima dedicada a imágenes del historial antes de olvidar los pasos más antiguos.
const HISTORY_IMAGE_BUDGET_BYTES: usize = 1536 * 1024 * 1024;
/// Ediciones de estilo seguidas sobre la misma anotación se agrupan en un solo paso.
const STYLE_COALESCE: Duration = Duration::from_millis(700);

/// Estado completo y barato de clonar (la imagen se comparte con `Arc`).
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub image: Arc<RgbaImage>,
    pub annotations: Vec<Annotation>,
}

pub struct Editor {
    image: Arc<RgbaImage>,
    pub annotations: Vec<Annotation>,
    history: History<Snapshot>,
    next_id: u64,
    version: u64,
    saved_version: u64,
    image_revision: u64,
    has_alpha: bool,
    last_style_edit: Option<(u64, Instant)>,
}

impl Editor {
    pub fn new(image: Arc<RgbaImage>, has_alpha: bool) -> Self {
        Self {
            image,
            annotations: Vec::new(),
            history: History::default(),
            next_id: 1,
            version: 0,
            saved_version: 0,
            image_revision: 0,
            has_alpha,
            last_style_edit: None,
        }
    }

    pub fn image(&self) -> &Arc<RgbaImage> {
        &self.image
    }

    pub fn size(&self) -> (u32, u32) {
        self.image.dimensions()
    }

    pub fn has_alpha(&self) -> bool {
        self.has_alpha
    }

    /// Cambia cada vez que se modifican los píxeles (para refrescar la textura).
    pub fn image_revision(&self) -> u64 {
        self.image_revision
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn is_dirty(&self) -> bool {
        self.version != self.saved_version
    }

    /// Marca como guardada la versión indicada (la que se escribió en disco).
    pub fn mark_saved(&mut self, version: u64) {
        self.saved_version = version;
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn next_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Anchura de trazo por defecto proporcional al tamaño de la imagen.
    pub fn default_stroke_width(&self) -> f32 {
        let longest = self.image.width().max(self.image.height()) as f32;
        (longest / 300.0).round().clamp(2.0, 24.0)
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            image: Arc::clone(&self.image),
            annotations: self.annotations.clone(),
        }
    }

    /// Registra un paso de historial: `before` es el estado previo al cambio ya aplicado.
    pub fn record(&mut self, before: Snapshot) {
        self.history.record(before);
        self.version += 1;
        self.last_style_edit = None;
        self.trim_history();
    }

    /// Reemplaza las anotaciones sin registrar historial (para cancelar ediciones en curso).
    pub fn restore_annotations(&mut self, annotations: Vec<Annotation>) {
        self.annotations = annotations;
    }

    pub fn find(&self, id: u64) -> Option<&Annotation> {
        self.annotations.iter().find(|a| a.id == id)
    }

    pub fn find_mut(&mut self, id: u64) -> Option<&mut Annotation> {
        self.annotations.iter_mut().find(|a| a.id == id)
    }

    /// Añade una anotación como un paso deshacible.
    pub fn add_annotation(&mut self, annotation: Annotation) {
        let before = self.snapshot();
        self.annotations.push(annotation);
        self.record(before);
    }

    pub fn delete_annotation(&mut self, id: u64) -> bool {
        let before = self.snapshot();
        let count = self.annotations.len();
        self.annotations.retain(|a| a.id != id);
        let removed = self.annotations.len() != count;
        if removed {
            self.record(before);
        }
        removed
    }

    /// Cambia el estilo de una anotación; agrupa ajustes seguidos (p. ej. al arrastrar un slider).
    pub fn set_annotation_style(&mut self, id: u64, style: Style) {
        let coalesce = self
            .last_style_edit
            .is_some_and(|(last, at)| last == id && at.elapsed() < STYLE_COALESCE);
        let before = self.snapshot();
        let Some(annotation) = self.find_mut(id) else {
            return;
        };
        if annotation.style == style {
            return;
        }
        annotation.style = style;
        if coalesce {
            self.version += 1;
            self.last_style_edit = Some((id, Instant::now()));
        } else {
            self.record(before);
            self.last_style_edit = Some((id, Instant::now()));
        }
    }

    /// Rota o voltea la imagen, llevando las anotaciones consigo.
    pub fn apply_geo(&mut self, op: GeoOp) {
        let before = self.snapshot();
        let (width, height) = (self.image.width() as f32, self.image.height() as f32);
        self.image = Arc::new(op.apply(&self.image));
        for annotation in &mut self.annotations {
            annotation.map_points(|p| op.map_point(p, width, height));
        }
        self.image_changed(before);
    }

    /// Recorta la imagen y desplaza las anotaciones. Devuelve `false` si el recorte no es válido.
    pub fn apply_crop(&mut self, rect: PixelRect) -> bool {
        let Some(cropped) = transform::crop(&self.image, rect) else {
            return false;
        };
        let before = self.snapshot();
        let offset = Pos2::new(rect.x as f32, rect.y as f32).to_vec2();
        self.image = Arc::new(cropped);
        for annotation in &mut self.annotations {
            annotation.translate(-offset);
        }
        self.image_changed(before);
        true
    }

    /// Sustituye la imagen por una versión redimensionada y escala las anotaciones.
    pub fn apply_resized(&mut self, resized: RgbaImage) {
        let before = self.snapshot();
        let sx = resized.width() as f32 / self.image.width().max(1) as f32;
        let sy = resized.height() as f32 / self.image.height().max(1) as f32;
        self.image = Arc::new(resized);
        for annotation in &mut self.annotations {
            annotation.scale_by(sx, sy);
        }
        self.image_changed(before);
    }

    fn image_changed(&mut self, before: Snapshot) {
        self.image_revision += 1;
        self.has_alpha = crate::loader::image_has_alpha(&self.image);
        self.record(before);
    }

    pub fn undo(&mut self) -> bool {
        let current = self.snapshot();
        match self.history.undo(current) {
            Some(previous) => {
                self.restore(previous);
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        let current = self.snapshot();
        match self.history.redo(current) {
            Some(next) => {
                self.restore(next);
                true
            }
            None => false,
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        if !Arc::ptr_eq(&self.image, &snapshot.image) {
            self.image = snapshot.image;
            self.image_revision += 1;
            self.has_alpha = crate::loader::image_has_alpha(&self.image);
        }
        self.annotations = snapshot.annotations;
        self.version += 1;
        self.last_style_edit = None;
    }

    fn trim_history(&mut self) {
        while self.history_image_bytes() > HISTORY_IMAGE_BUDGET_BYTES && self.history.drop_oldest()
        {
        }
    }

    fn history_image_bytes(&self) -> usize {
        let mut seen: HashSet<*const RgbaImage> = HashSet::new();
        self.history
            .entries()
            .filter(|snapshot| seen.insert(Arc::as_ptr(&snapshot.image)))
            .map(|snapshot| snapshot.image.as_raw().len())
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use annotations::Shape;
    use egui::Color32;
    use image::Rgba;

    fn editor() -> Editor {
        let image = RgbaImage::from_fn(40, 20, |x, y| Rgba([x as u8, y as u8, 0, 255]));
        Editor::new(Arc::new(image), false)
    }

    fn rect_annotation(editor: &mut Editor) -> Annotation {
        let id = editor.next_id();
        Annotation::new(
            id,
            Shape::Rect {
                a: Pos2::new(10.0, 5.0),
                b: Pos2::new(20.0, 10.0),
            },
            Style {
                color: Color32::RED,
                width: 2.0,
                fill: false,
            },
        )
    }

    #[test]
    fn new_editor_is_clean() {
        assert!(!editor().is_dirty());
    }

    #[test]
    fn rotate_changes_dimensions_and_marks_dirty() {
        let mut editor = editor();
        editor.apply_geo(GeoOp::RotateCw);
        assert_eq!((editor.size(), editor.is_dirty()), ((20, 40), true));
    }

    #[test]
    fn undo_restores_image_after_rotation() {
        let mut editor = editor();
        editor.apply_geo(GeoOp::RotateCw);
        editor.undo();
        assert_eq!(editor.size(), (40, 20));
    }

    #[test]
    fn redo_reapplies_rotation() {
        let mut editor = editor();
        editor.apply_geo(GeoOp::RotateCw);
        editor.undo();
        editor.redo();
        assert_eq!(editor.size(), (20, 40));
    }

    #[test]
    fn undo_with_nothing_to_undo_returns_false() {
        assert!(!editor().undo());
    }

    #[test]
    fn rotation_moves_annotations_with_the_image() {
        let mut editor = editor();
        let annotation = rect_annotation(&mut editor);
        editor.add_annotation(annotation);
        editor.apply_geo(GeoOp::RotateCw);
        // (10,5) en 40x20 pasa a (20-5, 10) = (15, 10).
        assert_eq!(
            editor.annotations[0].shape,
            Shape::Rect {
                a: Pos2::new(15.0, 10.0),
                b: Pos2::new(10.0, 20.0)
            }
        );
    }

    #[test]
    fn crop_shifts_annotations_by_the_crop_origin() {
        let mut editor = editor();
        let annotation = rect_annotation(&mut editor);
        editor.add_annotation(annotation);
        let applied = editor.apply_crop(PixelRect {
            x: 5,
            y: 2,
            width: 30,
            height: 15,
        });
        assert!(applied);
        assert_eq!(
            editor.annotations[0].shape,
            Shape::Rect {
                a: Pos2::new(5.0, 3.0),
                b: Pos2::new(15.0, 8.0)
            }
        );
    }

    #[test]
    fn invalid_crop_leaves_image_untouched() {
        let mut editor = editor();
        let applied = editor.apply_crop(PixelRect {
            x: 30,
            y: 0,
            width: 50,
            height: 5,
        });
        assert!(!applied && !editor.is_dirty());
    }

    #[test]
    fn resize_scales_annotations() {
        let mut editor = editor();
        let annotation = rect_annotation(&mut editor);
        editor.add_annotation(annotation);
        editor.apply_resized(RgbaImage::new(80, 40));
        assert_eq!(
            editor.annotations[0].shape,
            Shape::Rect {
                a: Pos2::new(20.0, 10.0),
                b: Pos2::new(40.0, 20.0)
            }
        );
    }

    #[test]
    fn adding_annotation_is_undoable() {
        let mut editor = editor();
        let annotation = rect_annotation(&mut editor);
        editor.add_annotation(annotation);
        editor.undo();
        assert!(editor.annotations.is_empty());
    }

    #[test]
    fn deleting_annotation_is_undoable() {
        let mut editor = editor();
        let annotation = rect_annotation(&mut editor);
        let id = annotation.id;
        editor.add_annotation(annotation);
        editor.delete_annotation(id);
        editor.undo();
        assert_eq!(editor.annotations.len(), 1);
    }

    #[test]
    fn saving_clears_dirty_flag_until_next_edit() {
        let mut editor = editor();
        editor.apply_geo(GeoOp::FlipHorizontal);
        editor.mark_saved(editor.version());
        let clean = !editor.is_dirty();
        editor.apply_geo(GeoOp::FlipVertical);
        assert!(clean && editor.is_dirty());
    }

    #[test]
    fn saving_an_older_version_leaves_editor_dirty() {
        let mut editor = editor();
        editor.apply_geo(GeoOp::FlipHorizontal);
        let saved = editor.version();
        editor.apply_geo(GeoOp::FlipVertical);
        editor.mark_saved(saved);
        assert!(editor.is_dirty());
    }

    #[test]
    fn annotation_only_edits_share_the_image_buffer() {
        let mut editor = editor();
        let before = Arc::as_ptr(editor.image());
        let annotation = rect_annotation(&mut editor);
        editor.add_annotation(annotation);
        assert_eq!(Arc::as_ptr(editor.image()), before);
    }

    #[test]
    fn consecutive_style_edits_are_coalesced_into_one_undo_step() {
        let mut editor = editor();
        let annotation = rect_annotation(&mut editor);
        let id = annotation.id;
        let mut style = annotation.style;
        editor.add_annotation(annotation);
        for width in [3.0, 4.0, 5.0] {
            style.width = width;
            editor.set_annotation_style(id, style);
        }
        editor.undo();
        // Un solo deshacer vuelve al grosor original (2.0), no a 4.0.
        assert_eq!(editor.annotations[0].style.width, 2.0);
    }

    #[test]
    fn flattened_image_contains_annotation_pixels() {
        let mut editor = editor();
        let mut annotation = rect_annotation(&mut editor);
        annotation.style.fill = true;
        editor.add_annotation(annotation);
        assert_eq!(
            raster::flatten(editor.image(), &editor.annotations).get_pixel(15, 7),
            &Rgba([255, 0, 0, 255])
        );
    }
}
