//! Texturas de vista previa en caché, marcador de miniatura y cola de subidas a la GPU.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Instant;

use egui::{TextureHandle, TextureOptions};

use crate::loader::PreviewImage;
use crate::lru::ByteLru;
use crate::viewer::ViewState;

/// Texturas de vista previa conservadas (volver a una imagen reciente es instantáneo).
const TEXTURE_CACHE_ENTRIES: usize = 8;
/// Presupuesto de memoria de GPU de esas texturas (RGBA8).
const TEXTURE_CACHE_BYTES: usize = 256 * 1024 * 1024;
/// Vistas previas de vecinas esperando a subirse (la más antigua se descarta).
const MAX_PENDING_UPLOADS: usize = 4;

/// Textura de una imagen del disco sin editar, con los datos para pintarla sin la imagen completa.
#[derive(Clone)]
pub struct TexEntry {
    pub handle: TextureHandle,
    /// Resolución de la textura.
    pub size: [usize; 2],
    /// Dimensiones de la imagen completa (con la orientación aplicada).
    pub source_size: (u32, u32),
    pub has_alpha: bool,
}

/// Sube una vista previa a la GPU. En la interfaz solo queda esta llamada: los píxeles ya vienen
/// reducidos y premultiplicados desde un hilo de trabajo.
pub fn upload(ctx: &egui::Context, preview: PreviewImage) -> (PathBuf, TexEntry) {
    let PreviewImage {
        path,
        source_size,
        has_alpha,
        color,
        ..
    } = preview;
    let size = color.resolution();
    let handle = ctx.load_texture(
        format!("img:{}", path.display()),
        color,
        TextureOptions::LINEAR,
    );
    let entry = TexEntry {
        handle,
        size,
        source_size,
        has_alpha,
    };
    (path, entry)
}

impl TexEntry {
    pub fn weight(&self) -> usize {
        self.size[0] * self.size[1] * 4
    }

    /// Lado largo de la textura en píxeles.
    pub fn long_side(&self) -> u32 {
        self.size[0].max(self.size[1]) as u32
    }
}

/// Caché LRU de texturas por ruta.
pub struct TextureCache {
    entries: ByteLru<PathBuf, TexEntry>,
}

impl Default for TextureCache {
    fn default() -> Self {
        Self {
            entries: ByteLru::new(TEXTURE_CACHE_BYTES, TEXTURE_CACHE_ENTRIES),
        }
    }
}

impl TextureCache {
    pub fn get(&mut self, path: &Path) -> Option<TexEntry> {
        self.entries.get(&path.to_path_buf()).cloned()
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.entries.contains(&path.to_path_buf())
    }

    pub fn insert(&mut self, path: PathBuf, entry: TexEntry) {
        let weight = entry.weight();
        self.entries.insert(path, entry, weight);
    }

    pub fn remove(&mut self, path: &Path) {
        self.entries.remove(&path.to_path_buf());
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Vista previa que se muestra mientras llega la imagen completa.
pub struct PreviewView {
    pub path: PathBuf,
    pub entry: TexEntry,
    pub view: ViewState,
    /// Cuándo empezó la carga (para avisar solo si la completa tarda).
    pub since: Instant,
}

/// Miniatura estirada que se pinta antes de que llegue la vista previa.
pub struct Placeholder {
    pub path: PathBuf,
    pub texture: TextureHandle,
    pub size: (u32, u32),
}

/// Vistas previas de vecinas pendientes de subir: se sube una por fotograma para no tirar de la UI.
#[derive(Default)]
pub struct UploadQueue {
    pending: VecDeque<PreviewImage>,
}

impl UploadQueue {
    pub fn push(&mut self, preview: PreviewImage) {
        self.pending.retain(|queued| queued.path != preview.path);
        self.pending.push_back(preview);
        while self.pending.len() > MAX_PENDING_UPLOADS {
            self.pending.pop_front();
        }
    }

    pub fn pop(&mut self) -> Option<PreviewImage> {
        self.pending.pop_front()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Descarta las que ya no interesan (no están entre `keep`).
    pub fn retain_wanted(&mut self, keep: &[PathBuf]) {
        self.pending.retain(|queued| keep.contains(&queued.path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, ColorImage};

    fn preview(name: &str) -> PreviewImage {
        PreviewImage {
            path: PathBuf::from(name),
            source_size: (10, 10),
            has_alpha: false,
            color: ColorImage::filled([2, 2], Color32::WHITE),
        }
    }

    fn entry(ctx: &egui::Context, name: &str) -> TexEntry {
        upload(ctx, preview(name)).1
    }

    #[test]
    fn cache_keeps_at_most_eight_textures() {
        let ctx = egui::Context::default();
        let mut cache = TextureCache::default();
        for index in 0..10 {
            let name = format!("{index}.png");
            cache.insert(PathBuf::from(&name), entry(&ctx, &name));
        }
        assert_eq!(cache.len(), TEXTURE_CACHE_ENTRIES);
        assert!(!cache.contains(Path::new("0.png")));
        assert!(cache.contains(Path::new("9.png")));
    }

    #[test]
    fn reading_a_texture_protects_it_from_eviction() {
        let ctx = egui::Context::default();
        let mut cache = TextureCache::default();
        for index in 0..8 {
            let name = format!("{index}.png");
            cache.insert(PathBuf::from(&name), entry(&ctx, &name));
        }
        assert!(cache.get(Path::new("0.png")).is_some());
        cache.insert(PathBuf::from("n.png"), entry(&ctx, "n.png"));
        assert!(cache.contains(Path::new("0.png")));
        assert!(!cache.contains(Path::new("1.png")));
    }

    #[test]
    fn upload_queue_dedupes_by_path_and_is_bounded() {
        let mut queue = UploadQueue::default();
        queue.push(preview("a"));
        queue.push(preview("a"));
        assert_eq!(queue.pending.len(), 1);
        for name in ["b", "c", "d", "e", "f"] {
            queue.push(preview(name));
        }
        assert_eq!(queue.pending.len(), MAX_PENDING_UPLOADS);
        assert_eq!(queue.pop().map(|p| p.path), Some(PathBuf::from("c")));
    }

    #[test]
    fn upload_queue_drops_images_nobody_wants() {
        let mut queue = UploadQueue::default();
        queue.push(preview("a"));
        queue.push(preview("b"));
        queue.retain_wanted(&[PathBuf::from("b")]);
        assert_eq!(queue.pop().map(|p| p.path), Some(PathBuf::from("b")));
        assert!(queue.is_empty());
    }
}
