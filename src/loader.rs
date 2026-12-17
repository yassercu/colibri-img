//! Carga y decodificación de imágenes en hilos de fondo, con precarga y miniaturas.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, RgbaImage};

use crate::error::{AppError, AppResult};

/// Memoria máxima de decodificación permitida por imagen.
const MAX_DECODE_ALLOC: u64 = 4 * 1024 * 1024 * 1024;
/// No se precargan archivos mayores que esto (evita gastar memoria en vano).
const MAX_PRELOAD_BYTES: u64 = 64 * 1024 * 1024;
/// Lado máximo de las miniaturas generadas.
pub const THUMB_SIDE: u32 = 256;

/// Imagen decodificada lista para mostrar o editar.
#[derive(Debug)]
pub struct LoadedImage {
    pub path: PathBuf,
    pub image: Arc<RgbaImage>,
    pub has_alpha: bool,
    pub format_label: String,
    pub file_size: u64,
}

/// ¿Hay algún píxel no totalmente opaco?
pub fn image_has_alpha(image: &RgbaImage) -> bool {
    image.pixels().any(|pixel| pixel[3] < 255)
}

fn format_label(format: Option<image::ImageFormat>) -> String {
    match format {
        Some(image::ImageFormat::Png) => "PNG",
        Some(image::ImageFormat::Jpeg) => "JPEG",
        Some(image::ImageFormat::WebP) => "WebP",
        Some(image::ImageFormat::Bmp) => "BMP",
        Some(image::ImageFormat::Gif) => "GIF",
        Some(image::ImageFormat::Tiff) => "TIFF",
        Some(image::ImageFormat::Ico) => "ICO",
        _ => "Desconocido",
    }
    .to_owned()
}

/// Decodifica un archivo aplicando la orientación EXIF.
pub fn decode_file(path: &Path) -> AppResult<LoadedImage> {
    let io_err = |source| AppError::Io {
        path: path.to_path_buf(),
        source,
    };
    let decode_err = |source| AppError::Decode {
        path: path.to_path_buf(),
        source,
    };
    let file_size = std::fs::metadata(path).map_err(io_err)?.len();
    let reader = ImageReader::open(path)
        .map_err(io_err)?
        .with_guessed_format()
        .map_err(io_err)?;
    let format = reader.format();
    let mut decoder = reader.into_decoder().map_err(decode_err)?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    decoder.set_limits(limits).map_err(decode_err)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut dynamic = DynamicImage::from_decoder(decoder).map_err(decode_err)?;
    dynamic.apply_orientation(orientation);
    let rgba = dynamic.into_rgba8();
    Ok(LoadedImage {
        path: path.to_path_buf(),
        has_alpha: image_has_alpha(&rgba),
        image: Arc::new(rgba),
        format_label: format_label(format),
        file_size,
    })
}

// ---------------------------------------------------------------------------
// Cola de trabajo compartida
// ---------------------------------------------------------------------------

struct QueueState<T> {
    items: VecDeque<T>,
    closed: bool,
}

/// Cola bloqueante multi-consumidor con prioridad (delante/detrás) y sustitución.
struct WorkQueue<T> {
    state: Mutex<QueueState<T>>,
    wake: Condvar,
}

impl<T> WorkQueue<T> {
    fn new() -> Self {
        Self {
            state: Mutex::new(QueueState {
                items: VecDeque::new(),
                closed: false,
            }),
            wake: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, QueueState<T>> {
        // Un hilo que haya entrado en pánico no debe dejar la cola inutilizable.
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn push_front(&self, item: T) {
        self.lock().items.push_front(item);
        self.wake.notify_one();
    }

    fn push_back(&self, item: T) {
        self.lock().items.push_back(item);
        self.wake.notify_one();
    }

    fn replace(&self, items: Vec<T>) {
        self.lock().items = items.into();
        self.wake.notify_all();
    }

    fn close(&self) {
        self.lock().closed = true;
        self.wake.notify_all();
    }

    /// Espera el siguiente elemento; `None` cuando la cola se cierra.
    fn pop_blocking(&self) -> Option<T> {
        let mut state = self.lock();
        loop {
            if state.closed {
                return None;
            }
            if let Some(item) = state.items.pop_front() {
                return Some(item);
            }
            state = self
                .wake
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

// ---------------------------------------------------------------------------
// Carga de imágenes completas
// ---------------------------------------------------------------------------

pub enum LoadEvent {
    Loaded(Arc<LoadedImage>),
    Failed { path: PathBuf, error: AppError },
}

/// Cargador asíncrono con caché de vecinas precargadas.
pub struct ImageLoader {
    queue: Arc<WorkQueue<PathBuf>>,
    results: Receiver<LoadEvent>,
    // `cache` e `in_flight` solo se tocan desde el hilo de la interfaz.
    cache: HashMap<PathBuf, Arc<LoadedImage>>,
    in_flight: HashSet<PathBuf>,
}

impl ImageLoader {
    pub fn new(ctx: &egui::Context) -> Self {
        let queue = Arc::new(WorkQueue::<PathBuf>::new());
        let (tx, results) = mpsc::channel();
        for index in 0..2 {
            let queue = Arc::clone(&queue);
            let tx = tx.clone();
            let ctx = ctx.clone();
            let spawned = thread::Builder::new()
                .name(format!("colibri-loader-{index}"))
                .spawn(move || {
                    while let Some(path) = queue.pop_blocking() {
                        let event = match decode_file(&path) {
                            Ok(loaded) => LoadEvent::Loaded(Arc::new(loaded)),
                            Err(error) => LoadEvent::Failed { path, error },
                        };
                        if tx.send(event).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                });
            if let Err(error) = spawned {
                eprintln!("No se pudo crear el hilo de carga: {error}");
            }
        }
        Self {
            queue,
            results,
            cache: HashMap::new(),
            in_flight: HashSet::new(),
        }
    }

    /// Imagen ya decodificada, si estaba precargada.
    pub fn cached(&self, path: &Path) -> Option<Arc<LoadedImage>> {
        self.cache.get(path).cloned()
    }

    /// Pide la imagen con prioridad alta.
    pub fn request(&mut self, path: &Path) {
        if self.cache.contains_key(path) {
            return;
        }
        if self.in_flight.insert(path.to_path_buf()) {
            self.queue.push_front(path.to_path_buf());
        }
    }

    /// Precarga con prioridad baja si el archivo no es enorme.
    pub fn preload(&mut self, path: &Path) {
        if self.cache.contains_key(path) || self.in_flight.contains(path) {
            return;
        }
        let small_enough =
            std::fs::metadata(path).is_ok_and(|meta| meta.len() <= MAX_PRELOAD_BYTES);
        if small_enough && self.in_flight.insert(path.to_path_buf()) {
            self.queue.push_back(path.to_path_buf());
        }
    }

    /// Recoge resultados terminados y los guarda en la caché.
    pub fn poll(&mut self) -> Vec<LoadEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.results.try_recv() {
            match &event {
                LoadEvent::Loaded(loaded) => {
                    self.in_flight.remove(&loaded.path);
                    self.cache.insert(loaded.path.clone(), Arc::clone(loaded));
                }
                LoadEvent::Failed { path, .. } => {
                    self.in_flight.remove(path);
                }
            }
            events.push(event);
        }
        events
    }

    /// Conserva en caché solo las rutas indicadas.
    pub fn retain_only(&mut self, keep: &[&Path]) {
        self.cache.retain(|path, _| keep.contains(&path.as_path()));
    }

    /// Olvida una imagen (por ejemplo, tras sobrescribirla).
    pub fn invalidate(&mut self, path: &Path) {
        self.cache.remove(path);
    }
}

impl Drop for ImageLoader {
    fn drop(&mut self) {
        self.queue.close();
    }
}

// ---------------------------------------------------------------------------
// Miniaturas
// ---------------------------------------------------------------------------

pub struct ThumbResult {
    pub path: PathBuf,
    pub image: Result<RgbaImage, String>,
}

/// Pool de hilos que genera miniaturas bajo demanda.
pub struct ThumbPool {
    queue: Arc<WorkQueue<PathBuf>>,
    results: Receiver<ThumbResult>,
    in_flight: Arc<Mutex<HashSet<PathBuf>>>,
}

impl ThumbPool {
    pub fn new(ctx: &egui::Context) -> Self {
        let workers = thread::available_parallelism()
            .map_or(2, |n| n.get().saturating_sub(1))
            .clamp(2, 6);
        let queue = Arc::new(WorkQueue::<PathBuf>::new());
        let in_flight = Arc::new(Mutex::new(HashSet::new()));
        let (tx, results) = mpsc::channel();
        for index in 0..workers {
            spawn_thumb_worker(index, &queue, &in_flight, &tx, ctx);
        }
        Self {
            queue,
            results,
            in_flight,
        }
    }

    /// Declara qué miniaturas se necesitan ahora (sustituye la cola anterior).
    pub fn request(&self, wanted: Vec<PathBuf>) {
        let busy = self
            .in_flight
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let pending: Vec<PathBuf> = wanted
            .into_iter()
            .filter(|path| !busy.contains(path))
            .collect();
        drop(busy);
        self.queue.replace(pending);
    }

    pub fn poll(&self) -> Vec<ThumbResult> {
        self.results.try_iter().collect()
    }
}

impl Drop for ThumbPool {
    fn drop(&mut self) {
        self.queue.close();
    }
}

fn spawn_thumb_worker(
    index: usize,
    queue: &Arc<WorkQueue<PathBuf>>,
    in_flight: &Arc<Mutex<HashSet<PathBuf>>>,
    tx: &Sender<ThumbResult>,
    ctx: &egui::Context,
) {
    let queue = Arc::clone(queue);
    let in_flight = Arc::clone(in_flight);
    let tx = tx.clone();
    let ctx = ctx.clone();
    let spawned = thread::Builder::new()
        .name(format!("colibri-thumb-{index}"))
        .spawn(move || {
            while let Some(path) = queue.pop_blocking() {
                let claimed = in_flight
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .insert(path.clone());
                if !claimed {
                    continue;
                }
                let image = make_thumbnail(&path).map_err(|error| error.to_string());
                in_flight
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .remove(&path);
                if tx.send(ThumbResult { path, image }).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
    if let Err(error) = spawned {
        eprintln!("No se pudo crear el hilo de miniaturas: {error}");
    }
}

fn make_thumbnail(path: &Path) -> AppResult<RgbaImage> {
    let loaded = decode_file(path)?;
    Ok(image::imageops::thumbnail(
        loaded.image.as_ref(),
        scaled_dimension(loaded.image.width(), loaded.image.height(), THUMB_SIDE).0,
        scaled_dimension(loaded.image.width(), loaded.image.height(), THUMB_SIDE).1,
    ))
}

/// Tamaño que cabe en `side` x `side` conservando proporción (nunca amplía).
pub fn scaled_dimension(width: u32, height: u32, side: u32) -> (u32, u32) {
    let longest = width.max(height).max(1);
    if longest <= side {
        return (width.max(1), height.max(1));
    }
    let scale = side as f32 / longest as f32;
    (
        ((width as f32 * scale).round() as u32).max(1),
        ((height as f32 * scale).round() as u32).max(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn scaled_dimension_keeps_aspect_ratio() {
        assert_eq!(scaled_dimension(1000, 500, 250), (250, 125));
    }

    #[test]
    fn scaled_dimension_never_upscales() {
        assert_eq!(scaled_dimension(100, 50, 250), (100, 50));
    }

    #[test]
    fn opaque_image_has_no_alpha() {
        let image = RgbaImage::from_pixel(4, 4, Rgba([1, 2, 3, 255]));
        assert!(!image_has_alpha(&image));
    }

    #[test]
    fn translucent_pixel_is_detected() {
        let mut image = RgbaImage::from_pixel(4, 4, Rgba([1, 2, 3, 255]));
        image.put_pixel(2, 2, Rgba([1, 2, 3, 10]));
        assert!(image_has_alpha(&image));
    }

    #[test]
    fn work_queue_replace_discards_previous_items() {
        let queue = WorkQueue::new();
        queue.push_back(1);
        queue.replace(vec![7, 8]);
        assert_eq!(queue.pop_blocking(), Some(7));
    }

    #[test]
    fn work_queue_push_front_has_priority() {
        let queue = WorkQueue::new();
        queue.push_back(1);
        queue.push_front(2);
        assert_eq!(queue.pop_blocking(), Some(2));
    }

    #[test]
    fn closed_queue_returns_none() {
        let queue: WorkQueue<i32> = WorkQueue::new();
        queue.close();
        assert_eq!(queue.pop_blocking(), None);
    }

    #[test]
    fn decode_missing_file_reports_io_error() {
        let result = decode_file(Path::new("no-existe-colibri.png"));
        assert!(matches!(result, Err(AppError::Io { .. })));
    }

    #[test]
    fn decode_garbage_file_reports_decode_error() {
        let path = std::env::temp_dir().join(format!("colibri-garbage-{}.png", std::process::id()));
        std::fs::write(&path, b"esto no es una imagen").expect("escribir archivo de prueba");
        let result = decode_file(&path);
        let _ = std::fs::remove_file(&path);
        assert!(matches!(result, Err(AppError::Decode { .. })));
    }

    #[test]
    fn decode_png_round_trip_preserves_pixels() {
        let path = std::env::temp_dir().join(format!("colibri-decode-{}.png", std::process::id()));
        let source = RgbaImage::from_fn(5, 3, |x, y| Rgba([x as u8 * 40, y as u8 * 60, 9, 255]));
        source.save(&path).expect("guardar png de prueba");
        let loaded = decode_file(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(loaded.map(|l| (*l.image).clone()).ok(), Some(source));
    }
}
