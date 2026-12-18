//! Carga y decodificación de imágenes en hilos de fondo: vista previa rápida, imagen completa,
//! precarga de vecinas y miniaturas.
//!
//! Cada imagen se decodifica una sola vez; justo después se reduce a la vista previa (RGBA
//! premultiplicado, lista para la GPU) y se envía antes que la imagen completa.
//!
//! Hilos y prioridades:
//! - `colibri-urgent`: solo la petición actual (nunca espera a una precarga).
//! - `colibri-preload-N`: precarga de vecinas (vista previa y, si es razonable, la completa).
//!
//! Una petición urgente sustituye a las anteriores aún no iniciadas y fija el conjunto de rutas
//! «deseadas»: el trabajo de una ruta que ya no lo es se abandona antes de empezar.

use std::collections::{HashSet, VecDeque};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;

use egui::ColorImage;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};

use crate::decoders;
use crate::error::{AppError, AppResult};
use crate::formats::{self, Decoder, FormatSpec};
use crate::jpeg_fast;
use crate::lru::ByteLru;
use crate::pixels;
use crate::thumb_cache;
use crate::trace::{self, Stopwatch, ms};
#[cfg(windows)]
use crate::wic;

/// Memoria máxima de decodificación permitida por imagen.
const MAX_DECODE_ALLOC: u64 = 4 * 1024 * 1024 * 1024;
/// Límite más estricto para formatos de coma flotante (HDR/EXR), que pueden pedir mucha memoria.
const MAX_FLOAT_ALLOC: u64 = 512 * 1024 * 1024;
/// No se precargan archivos mayores que esto (evita gastar memoria en vano).
const MAX_PRELOAD_BYTES: u64 = 64 * 1024 * 1024;
/// Presupuesto de píxeles de las imágenes completas en caché (RGBA8).
const FULL_CACHE_BYTES: usize = 384 * 1024 * 1024;
/// Máximo de imágenes completas en caché.
const FULL_CACHE_ENTRIES: usize = 8;
/// Hilos de precarga.
const PRELOAD_WORKERS: usize = 2;
/// Lado máximo de las miniaturas generadas.
pub const THUMB_SIDE: u32 = 256;

/// Imagen decodificada lista para editar o exportar.
#[derive(Debug)]
pub struct LoadedImage {
    pub path: PathBuf,
    pub image: Arc<RgbaImage>,
    pub has_alpha: bool,
    pub format_label: String,
    pub file_size: u64,
}

impl LoadedImage {
    /// Bytes que ocupa en memoria (RGBA8).
    pub fn byte_weight(&self) -> usize {
        self.image.width() as usize * self.image.height() as usize * 4
    }
}

/// Vista previa reducida y lista para subir a la GPU (alfa ya premultiplicado).
pub struct PreviewImage {
    pub path: PathBuf,
    /// Dimensiones de la imagen completa (con la orientación aplicada).
    pub source_size: (u32, u32),
    pub has_alpha: bool,
    pub color: ColorImage,
}

/// ¿Hay algún píxel no totalmente opaco?
pub fn image_has_alpha(image: &RgbaImage) -> bool {
    image
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[3] < 255)
}

fn format_label(format: Option<ImageFormat>) -> String {
    format.map_or_else(
        || "Desconocido".to_owned(),
        |format| formats::label_for_image_format(format).to_owned(),
    )
}

fn format_error(path: &Path, message: impl Into<String>) -> AppError {
    AppError::DecodeFormat {
        path: path.to_path_buf(),
        message: message.into(),
    }
}

/// Ejecuta un decodificador externo y convierte un pánico en un error legible.
fn guarded<T>(format: &str, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|_| {
        Err(format!(
            "el decodificador de {format} falló inesperadamente con este archivo."
        ))
    })
}

fn read_file(path: &Path) -> AppResult<Vec<u8>> {
    std::fs::read(path).map_err(|source| AppError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// Aplica la orientación EXIF (sin copiar si no hay nada que hacer).
fn oriented(image: RgbaImage, orientation: Orientation) -> RgbaImage {
    if orientation == Orientation::NoTransforms {
        return image;
    }
    let mut dynamic = DynamicImage::ImageRgba8(image);
    dynamic.apply_orientation(orientation);
    dynamic.into_rgba8()
}

fn extra_loaded(path: &Path, bytes: &[u8], rgba: RgbaImage, label: &str) -> LoadedImage {
    LoadedImage {
        path: path.to_path_buf(),
        has_alpha: image_has_alpha(&rgba),
        image: Arc::new(rgba),
        format_label: label.to_owned(),
        file_size: bytes.len() as u64,
    }
}

#[cfg(windows)]
fn wic_decode(path: &Path) -> Result<RgbaImage, String> {
    guarded("WIC", || wic::decode(path))
}

#[cfg(not(windows))]
fn wic_decode(_path: &Path) -> Result<RgbaImage, String> {
    Err("Windows Imaging Component solo está disponible en Windows.".to_owned())
}

/// Decodifica un archivo completo aplicando la orientación EXIF.
pub fn decode_file(path: &Path) -> AppResult<LoadedImage> {
    let bytes = read_file(path)?;
    decode_bytes(path, &bytes)
}

/// Decodificación completa desde memoria, detectando por firma y extensión:
/// JPEG → ruta rápida `zune-jpeg`; SVG/PSD/JXL/RAW/AVIF → decodificadores propios; resto →
/// crate `image`; y respaldo final con Windows Imaging Component cuando el decodificador interno
/// falla o el formato solo lo entiende Windows.
fn decode_bytes(path: &Path, bytes: &[u8]) -> AppResult<LoadedImage> {
    if jpeg_fast::is_jpeg(bytes) {
        let fast = jpeg_fast::read_header(bytes)
            .and_then(|header| jpeg_fast::decode_rgba(bytes, None).map(|image| (header, image)));
        match fast {
            Ok((header, image)) => {
                return Ok(LoadedImage {
                    path: path.to_path_buf(),
                    image: Arc::new(oriented(image, header.orientation)),
                    has_alpha: false,
                    format_label: "JPEG".to_owned(),
                    file_size: bytes.len() as u64,
                });
            }
            Err(reason) => trace::log("jpeg-general", path, &reason),
        }
    }
    let spec = formats::spec_for_path(path);
    match spec.map(|spec| spec.decoder) {
        Some(Decoder::Svg) => match guarded("SVG", || decoders::decode_svg(bytes)) {
            Ok(rgba) => Ok(extra_loaded(path, bytes, rgba, "SVG")),
            Err(message) => Err(format_error(path, message)),
        },
        Some(Decoder::Psd) => match guarded("PSD", || decoders::decode_psd(bytes)) {
            Ok(rgba) => Ok(extra_loaded(path, bytes, rgba, "PSD")),
            Err(message) => Err(format_error(path, message)),
        },
        Some(Decoder::Jxl) => match guarded("JPEG XL", || decoders::decode_jxl(bytes)) {
            Ok(rgba) => Ok(extra_loaded(path, bytes, rgba, "JPEG XL")),
            Err(message) => match wic_decode(path) {
                Ok(rgba) => Ok(extra_loaded(path, bytes, rgba, "JPEG XL")),
                Err(wic_error) => Err(format_error(
                    path,
                    format!("{message} Tampoco se pudo abrir con Windows: {wic_error}"),
                )),
            },
        },
        Some(Decoder::Avif) => match guarded("AVIF", || decoders::decode_avif(bytes)) {
            Ok(rgba) => Ok(extra_loaded(path, bytes, rgba, "AVIF")),
            Err(message) => match wic_decode(path) {
                Ok(rgba) => Ok(extra_loaded(path, bytes, rgba, "AVIF")),
                Err(wic_error) => Err(format_error(
                    path,
                    format!("{message} Tampoco se pudo abrir con Windows: {wic_error}"),
                )),
            },
        },
        Some(Decoder::Metafile) => {
            match guarded("metarchivo WMF/EMF", || decoders::decode_metafile(bytes)) {
                Ok(rgba) => Ok(extra_loaded(
                    path,
                    bytes,
                    rgba,
                    spec.map_or("Metarchivo", |spec| spec.label),
                )),
                Err(message) => Err(format_error(path, message)),
            }
        }
        Some(Decoder::Raw) => decode_raw_or_fallback(path, bytes),
        Some(Decoder::Wic) => {
            let label = spec.map_or("Imagen", |spec| spec.label);
            wic_decode(path)
                .map(|rgba| extra_loaded(path, bytes, rgba, label))
                .map_err(|message| format_error(path, message))
        }
        Some(Decoder::Image) | None => decode_image_or_wic(path, bytes, spec),
    }
}

/// RAW: `rawloader` primero; si no reconoce la cámara se intenta WIC (p. ej. CR3 con la extensión
/// RAW de Windows) y, por último, la vista previa JPEG embebida más grande del archivo.
fn decode_raw_or_fallback(path: &Path, bytes: &[u8]) -> AppResult<LoadedImage> {
    match guarded("RAW", || decoders::decode_raw(bytes)) {
        Ok(rgba) => Ok(extra_loaded(path, bytes, rgba, "RAW")),
        Err(raw_error) => {
            trace::log("raw-general", path, &raw_error);
            if let Ok(rgba) = wic_decode(path) {
                return Ok(extra_loaded(path, bytes, rgba, "RAW"));
            }
            if let Some(jpeg) = decoders::find_embedded_jpeg(bytes)
                && let Ok(header) = jpeg_fast::read_header(jpeg)
                && let Ok(preview) = jpeg_fast::decode_rgba(jpeg, None)
            {
                trace::log("raw-preview", path, "se usa la vista previa JPEG embebida");
                let loaded =
                    extra_loaded(path, bytes, oriented(preview, header.orientation), "RAW");
                return Ok(LoadedImage {
                    has_alpha: false,
                    ..loaded
                });
            }
            Err(format_error(
                path,
                format!(
                    "no se pudo decodificar el RAW ({raw_error}). Windows no pudo abrirlo y el archivo no incluye una vista previa JPEG utilizable."
                ),
            ))
        }
    }
}

/// Formatos de la crate `image` (y extensiones desconocidas por contenido) con respaldo WIC.
fn decode_image_or_wic(
    path: &Path,
    bytes: &[u8],
    spec: Option<&'static FormatSpec>,
) -> AppResult<LoadedImage> {
    match decode_with_image(path, bytes) {
        Ok(loaded) => Ok(loaded),
        Err(image_error) => {
            let label = spec.map_or("Imagen", |spec| spec.label);
            match wic_decode(path) {
                Ok(rgba) => Ok(extra_loaded(path, bytes, rgba, label)),
                Err(wic_error) => {
                    trace::log("wic-fallback", path, &wic_error);
                    Err(image_error)
                }
            }
        }
    }
}

/// Ruta general con la crate `image`: incluye TGA por extensión, límites de memoria para
/// HDR/EXR, orientación EXIF y etiqueta de formato.
fn decode_with_image(path: &Path, bytes: &[u8]) -> AppResult<LoadedImage> {
    let io_err = |source| AppError::Io {
        path: path.to_path_buf(),
        source,
    };
    let decode_err = |source| AppError::Decode {
        path: path.to_path_buf(),
        source,
    };
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(io_err)?;
    if reader.format().is_none()
        && let Some(format) =
            formats::extension_of(path).and_then(|extension| formats::image_format_hint(&extension))
    {
        reader.set_format(format);
    }
    let format = reader.format();
    let float_format = matches!(format, Some(ImageFormat::Hdr | ImageFormat::OpenExr));
    let mut decoder = reader.into_decoder().map_err(decode_err)?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(if float_format {
        MAX_FLOAT_ALLOC
    } else {
        MAX_DECODE_ALLOC
    });
    decoder.set_limits(limits).map_err(decode_err)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let source_has_alpha = decoder.color_type().has_alpha();
    let mut dynamic = DynamicImage::from_decoder(decoder).map_err(decode_err)?;
    dynamic.apply_orientation(orientation);
    let rgba = dynamic.into_rgba8();
    Ok(LoadedImage {
        path: path.to_path_buf(),
        // Si el formato de origen no tiene canal alfa no hace falta recorrer los píxeles.
        has_alpha: source_has_alpha && image_has_alpha(&rgba),
        image: Arc::new(rgba),
        format_label: format_label(format),
        file_size: bytes.len() as u64,
    })
}

/// Vista previa a partir de una imagen ya decodificada completa.
fn preview_from_loaded(loaded: &LoadedImage, side: u32) -> PreviewImage {
    PreviewImage {
        path: loaded.path.clone(),
        source_size: loaded.image.dimensions(),
        has_alpha: loaded.has_alpha,
        color: pixels::color_image_from_rgba(&loaded.image, side, loaded.has_alpha),
    }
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

    #[cfg(test)]
    fn push_front(&self, item: T) {
        self.lock().items.push_front(item);
        self.wake.notify_one();
    }

    #[cfg(test)]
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
// Estado compartido con los hilos de trabajo
// ---------------------------------------------------------------------------

struct Shared {
    /// Sube cada vez que cambia el conjunto de rutas deseadas.
    generation: AtomicU64,
    wanted: Mutex<Vec<PathBuf>>,
    claims: Mutex<HashSet<PathBuf>>,
    preview_side: AtomicU32,
}

/// Reserva de una ruta: se libera al soltarla.
struct Claim<'a> {
    shared: &'a Shared,
    path: PathBuf,
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        let mut claims = self
            .shared
            .claims
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        claims.remove(&self.path);
    }
}

impl Shared {
    fn new(preview_side: u32) -> Self {
        Self {
            generation: AtomicU64::new(0),
            wanted: Mutex::new(Vec::new()),
            claims: Mutex::new(HashSet::new()),
            preview_side: AtomicU32::new(preview_side),
        }
    }

    /// Fija las rutas deseadas y devuelve la nueva generación.
    fn set_wanted(&self, paths: Vec<PathBuf>) -> u64 {
        *self
            .wanted
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = paths;
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    #[cfg(test)]
    fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    fn is_wanted(&self, path: &Path) -> bool {
        is_wanted(
            &self
                .wanted
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            path,
        )
    }

    /// Reserva `path` para este hilo; `None` si otro ya la está decodificando.
    fn claim(&self, path: &Path) -> Option<Claim<'_>> {
        let mut claims = self
            .claims
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        claims.insert(path.to_path_buf()).then(|| Claim {
            shared: self,
            path: path.to_path_buf(),
        })
    }
}

/// Una ruta es obsoleta cuando ya no está entre las deseadas.
fn is_wanted(wanted: &[PathBuf], path: &Path) -> bool {
    wanted.iter().any(|candidate| candidate == path)
}

/// Trabajo para un hilo de carga.
#[derive(Debug, Clone)]
struct Job {
    path: PathBuf,
    want_preview: bool,
    want_full: bool,
    /// Buscar antes una miniatura en la caché de disco como marcador.
    placeholder: bool,
}

pub enum LoadEvent {
    /// Miniatura de la caché de disco, para pintar algo mientras llega la vista previa.
    Placeholder {
        path: PathBuf,
        thumb: RgbaImage,
    },
    Preview(Box<PreviewImage>),
    Loaded(Arc<LoadedImage>),
    Failed {
        path: PathBuf,
        error: AppError,
    },
}

/// Ejecuta un trabajo enviando cada resultado en cuanto está listo.
fn process(job: &Job, shared: &Shared, emit: &mut dyn FnMut(LoadEvent)) {
    if !shared.is_wanted(&job.path) {
        trace::log("skip-stale", &job.path, "ya no se necesita");
        return;
    }
    if let Err(error) = process_inner(job, shared, emit) {
        emit(LoadEvent::Failed {
            path: job.path.clone(),
            error,
        });
    }
}

fn process_inner(job: &Job, shared: &Shared, emit: &mut dyn FnMut(LoadEvent)) -> AppResult<()> {
    let path = job.path.as_path();
    if job.placeholder
        && let Some(dir) = thumb_cache::cache_dir()
        && let Some(thumb) = thumb_cache::read(&dir, path)
    {
        emit(LoadEvent::Placeholder {
            path: path.to_path_buf(),
            thumb,
        });
    }
    let mut watch = Stopwatch::start();
    let bytes = read_file(path)?;
    let read = watch.lap();
    let side = shared.preview_side.load(Ordering::Relaxed);
    trace::log("read", path, &format!("{:.1} ms", ms(read)));
    whole_decode(job, shared, &bytes, side, emit)
}

/// Decodifica la imagen entera una sola vez y emite vista previa y (si procede) completa.
fn whole_decode(
    job: &Job,
    shared: &Shared,
    bytes: &[u8],
    side: u32,
    emit: &mut dyn FnMut(LoadEvent),
) -> AppResult<()> {
    let path = job.path.as_path();
    let Some(_claim) = shared.claim(path) else {
        return Ok(());
    };
    let mut watch = Stopwatch::start();
    let loaded = decode_bytes(path, bytes)?;
    let decode = watch.lap();
    if job.want_preview {
        let preview = preview_from_loaded(&loaded, side);
        trace::log(
            "preview",
            path,
            &format!(
                "decode {:.1} ms · reducir+premultiplicar {:.1} ms · {}x{}",
                ms(decode),
                ms(watch.lap()),
                preview.color.resolution()[0],
                preview.color.resolution()[1]
            ),
        );
        emit(LoadEvent::Preview(Box::new(preview)));
    }
    if job.want_full {
        emit(LoadEvent::Loaded(Arc::new(loaded)));
    }
    Ok(())
}

fn spawn_worker(
    name: String,
    queue: &Arc<WorkQueue<Job>>,
    shared: &Arc<Shared>,
    tx: &Sender<LoadEvent>,
    ctx: &egui::Context,
) {
    let queue = Arc::clone(queue);
    let shared = Arc::clone(shared);
    let tx = tx.clone();
    let ctx = ctx.clone();
    let spawned = thread::Builder::new().name(name).spawn(move || {
        while let Some(job) = queue.pop_blocking() {
            let mut open = true;
            process(&job, &shared, &mut |event| {
                open &= tx.send(event).is_ok();
                ctx.request_repaint();
            });
            if !open {
                break;
            }
        }
    });
    if let Err(error) = spawned {
        eprintln!("No se pudo crear un hilo de carga: {error}");
    }
}

// ---------------------------------------------------------------------------
// Cargador (lado de la interfaz)
// ---------------------------------------------------------------------------

/// Vecina que hay que precargar.
#[derive(Debug, Clone)]
pub struct Neighbour {
    pub path: PathBuf,
    /// Falta la vista previa (no hay textura en caché).
    pub want_preview: bool,
}

/// Cargador asíncrono con caché de imágenes completas acotada por memoria.
pub struct ImageLoader {
    shared: Arc<Shared>,
    urgent: Arc<WorkQueue<Job>>,
    background: Arc<WorkQueue<Job>>,
    results: Receiver<LoadEvent>,
    // La caché solo se toca desde el hilo de la interfaz.
    fulls: ByteLru<PathBuf, Arc<LoadedImage>>,
}

impl ImageLoader {
    pub fn new(ctx: &egui::Context) -> Self {
        let shared = Arc::new(Shared::new(pixels::MIN_PREVIEW_SIDE));
        let urgent = Arc::new(WorkQueue::new());
        let background = Arc::new(WorkQueue::new());
        let (tx, results) = mpsc::channel();
        spawn_worker("colibri-urgent".to_owned(), &urgent, &shared, &tx, ctx);
        for index in 0..PRELOAD_WORKERS {
            spawn_worker(
                format!("colibri-preload-{index}"),
                &background,
                &shared,
                &tx,
                ctx,
            );
        }
        Self {
            shared,
            urgent,
            background,
            results,
            fulls: ByteLru::new(FULL_CACHE_BYTES, FULL_CACHE_ENTRIES),
        }
    }

    /// Lado largo (px físicos) de las vistas previas que se generan a partir de ahora.
    pub fn set_preview_side(&self, side: u32) {
        self.shared.preview_side.store(side, Ordering::Relaxed);
    }

    pub fn preview_side(&self) -> u32 {
        self.shared.preview_side.load(Ordering::Relaxed)
    }

    /// Imagen completa ya decodificada, si sigue en la caché.
    pub fn cached(&mut self, path: &Path) -> Option<Arc<LoadedImage>> {
        self.fulls.get(&path.to_path_buf()).cloned()
    }

    /// Petición urgente: descarta las precargas pendientes y fija `path` como única ruta deseada.
    pub fn request(&mut self, path: &Path, want_preview: bool, want_full: bool) {
        self.shared.set_wanted(vec![path.to_path_buf()]);
        self.background.replace(Vec::new());
        self.urgent.replace(if want_preview || want_full {
            vec![Job {
                path: path.to_path_buf(),
                want_preview,
                want_full,
                placeholder: want_preview,
            }]
        } else {
            Vec::new()
        });
    }

    /// Precarga las vecinas de `current` (que sigue siendo deseada) y descarta las anteriores.
    pub fn set_preload(&mut self, current: &Path, neighbours: &[Neighbour]) {
        let mut wanted = vec![current.to_path_buf()];
        wanted.extend(neighbours.iter().map(|n| n.path.clone()));
        self.shared.set_wanted(wanted);
        let jobs: Vec<Job> = neighbours
            .iter()
            .filter_map(|neighbour| {
                let want_full = !self.fulls.contains(&neighbour.path)
                    && std::fs::metadata(&neighbour.path)
                        .is_ok_and(|meta| meta.len() <= MAX_PRELOAD_BYTES);
                (neighbour.want_preview || want_full).then(|| Job {
                    path: neighbour.path.clone(),
                    want_preview: neighbour.want_preview,
                    want_full,
                    placeholder: false,
                })
            })
            .collect();
        self.background.replace(jobs);
    }

    /// Recoge resultados terminados; las imágenes completas pasan a la caché.
    pub fn poll(&mut self) -> Vec<LoadEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.results.try_recv() {
            if let LoadEvent::Loaded(loaded) = &event {
                self.fulls.insert(
                    loaded.path.clone(),
                    Arc::clone(loaded),
                    loaded.byte_weight(),
                );
            }
            events.push(event);
        }
        events
    }

    /// Olvida una imagen (por ejemplo, tras sobrescribirla).
    pub fn invalidate(&mut self, path: &Path) {
        self.fulls.remove(&path.to_path_buf());
    }
}

impl Drop for ImageLoader {
    fn drop(&mut self) {
        self.urgent.close();
        self.background.close();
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
        if let Some(dir) = thumb_cache::cache_dir() {
            // Limpieza de la caché en disco fuera del hilo de la interfaz.
            let _ = thread::Builder::new()
                .name("colibri-thumb-prune".to_owned())
                .spawn(move || thumb_cache::prune(&dir));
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
    let cache_dir = thumb_cache::cache_dir();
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
                let image =
                    make_thumbnail(&path, cache_dir.as_deref()).map_err(|error| error.to_string());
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

/// Miniatura de caché de disco o recién generada (y guardada).
fn make_thumbnail(path: &Path, cache_dir: Option<&Path>) -> AppResult<RgbaImage> {
    if let Some(dir) = cache_dir
        && let Some(cached) = thumb_cache::read(dir, path)
    {
        return Ok(cached);
    }
    let mut watch = Stopwatch::start();
    let thumb = render_thumbnail(&read_file(path)?, path)?;
    trace::log("thumb", path, &format!("{:.1} ms", ms(watch.lap())));
    if let Some(dir) = cache_dir
        && let Err(error) = thumb_cache::write(dir, path, &thumb)
    {
        // La caché es opcional: solo se anota para poder diagnosticarla.
        trace::log("thumb-cache", path, &error.to_string());
    }
    Ok(thumb)
}

/// Genera la miniatura desde los bytes del archivo (JPEG con IDCT reducida).
pub fn render_thumbnail(bytes: &[u8], path: &Path) -> AppResult<RgbaImage> {
    if jpeg_fast::is_jpeg(bytes)
        && let Ok(header) = jpeg_fast::read_header(bytes)
    {
        let scale = pixels::pick_jpeg_scale(header.width, header.height, THUMB_SIDE);
        match jpeg_fast::decode_rgba(bytes, scale) {
            Ok(reduced) => {
                return Ok(shrink_to_thumb(
                    oriented(reduced, header.orientation),
                    false,
                ));
            }
            Err(reason) => trace::log("jpeg-general", path, &reason),
        }
    }
    let loaded = decode_bytes(path, bytes)?;
    let image = Arc::try_unwrap(loaded.image).unwrap_or_else(|shared| (*shared).clone());
    Ok(shrink_to_thumb(image, loaded.has_alpha))
}

fn shrink_to_thumb(image: RgbaImage, has_alpha: bool) -> RgbaImage {
    let size = scaled_dimension(image.width(), image.height(), THUMB_SIDE);
    if size == image.dimensions() {
        image
    } else {
        pixels::resize_rgba(&image, size, has_alpha)
    }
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
#[path = "bench.rs"]
mod bench;

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use image::codecs::jpeg::JpegEncoder;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("colibri-loader-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("crear carpeta temporal");
        dir
    }

    fn write_jpeg(path: &Path, width: u32, height: u32) {
        let image = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 251) as u8, (y % 241) as u8, 90])
        });
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, 85)
            .encode(
                image.as_raw(),
                width,
                height,
                image::ExtendedColorType::Rgb8,
            )
            .expect("codificar JPEG");
        std::fs::write(path, bytes).expect("escribir JPEG");
    }

    fn shared_wanting(paths: &[&Path], side: u32) -> Shared {
        let shared = Shared::new(side);
        shared.set_wanted(paths.iter().map(|p| p.to_path_buf()).collect());
        shared
    }

    fn collect(job: &Job, shared: &Shared) -> Vec<LoadEvent> {
        let mut events = Vec::new();
        process(job, shared, &mut |event| events.push(event));
        events
    }

    fn job(path: &Path, want_preview: bool, want_full: bool) -> Job {
        Job {
            path: path.to_path_buf(),
            want_preview,
            want_full,
            placeholder: false,
        }
    }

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

    #[test]
    fn wanted_set_defines_which_results_are_obsolete() {
        let (a, b) = (Path::new("a.png"), Path::new("b.png"));
        let shared = shared_wanting(&[a], 1600);
        assert!(shared.is_wanted(a));
        assert!(!shared.is_wanted(b));
    }

    #[test]
    fn every_change_of_the_wanted_set_bumps_the_generation() {
        let shared = Shared::new(1600);
        let first = shared.set_wanted(vec![PathBuf::from("a")]);
        let second = shared.set_wanted(vec![PathBuf::from("b")]);
        assert!(second > first);
        assert_eq!(shared.generation(), second);
    }

    #[test]
    fn claims_are_exclusive_until_released() {
        let shared = Shared::new(1600);
        let path = Path::new("x.png");
        let first = shared.claim(path);
        assert!(first.is_some());
        assert!(shared.claim(path).is_none());
        assert!(shared.claim(Path::new("y.png")).is_some());
        drop(first);
        assert!(shared.claim(path).is_some());
    }

    #[test]
    fn stale_job_produces_no_events() {
        let dir = temp_dir("stale");
        let path = dir.join("a.png");
        RgbaImage::from_pixel(4, 4, Rgba([1, 2, 3, 255]))
            .save(&path)
            .expect("guardar png");
        let shared = shared_wanting(&[Path::new("otra.png")], 1600);
        let events = collect(&job(&path, true, true), &shared);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(events.is_empty());
    }

    #[test]
    fn png_job_emits_preview_then_full() {
        let dir = temp_dir("png");
        let path = dir.join("a.png");
        RgbaImage::from_pixel(3000, 2000, Rgba([10, 20, 30, 255]))
            .save(&path)
            .expect("guardar png");
        let shared = shared_wanting(&[&path], 1600);
        let events = collect(&job(&path, true, true), &shared);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(events.len(), 2);
        match (&events[0], &events[1]) {
            (LoadEvent::Preview(preview), LoadEvent::Loaded(full)) => {
                assert_eq!(preview.color.resolution(), [1600, 1067]);
                assert_eq!(preview.source_size, (3000, 2000));
                assert_eq!(full.image.dimensions(), (3000, 2000));
            }
            _ => panic!("se esperaba Preview y luego Loaded"),
        }
    }

    #[test]
    fn preview_only_job_does_not_keep_the_full_image() {
        let dir = temp_dir("previewonly");
        let path = dir.join("a.png");
        RgbaImage::from_pixel(64, 64, Rgba([1, 1, 1, 255]))
            .save(&path)
            .expect("guardar png");
        let shared = shared_wanting(&[&path], 1600);
        let events = collect(&job(&path, true, false), &shared);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(events.len(), 1);
        assert!(matches!(events[0], LoadEvent::Preview(_)));
    }

    #[test]
    fn big_jpeg_gets_a_reduced_preview_and_a_full_image() {
        let dir = temp_dir("jpeg");
        let path = dir.join("a.jpg");
        write_jpeg(&path, 4000, 3000);
        let shared = shared_wanting(&[&path], 1600);
        let events = collect(&job(&path, true, true), &shared);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(events.len(), 2);
        match (&events[0], &events[1]) {
            (LoadEvent::Preview(preview), LoadEvent::Loaded(full)) => {
                assert_eq!(preview.color.resolution(), [1600, 1200]);
                assert_eq!(preview.source_size, (4000, 3000));
                assert_eq!(full.image.dimensions(), (4000, 3000));
                assert!(!full.has_alpha);
            }
            _ => panic!("se esperaba Preview y luego Loaded"),
        }
    }

    #[test]
    fn small_jpeg_is_decoded_only_once() {
        let dir = temp_dir("smalljpeg");
        let path = dir.join("a.jpg");
        write_jpeg(&path, 400, 300);
        let shared = shared_wanting(&[&path], 1600);
        let events = collect(&job(&path, true, true), &shared);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn corrupt_file_reports_a_failure_event() {
        let dir = temp_dir("corrupt");
        let path = dir.join("a.png");
        std::fs::write(&path, b"no es una imagen").expect("escribir");
        let shared = shared_wanting(&[&path], 1600);
        let events = collect(&job(&path, true, true), &shared);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(matches!(events.as_slice(), [LoadEvent::Failed { .. }]));
    }

    #[test]
    fn thumbnail_of_a_jpeg_fits_the_thumb_side() {
        let dir = temp_dir("thumb");
        let path = dir.join("a.jpg");
        write_jpeg(&path, 2000, 1000);
        let bytes = std::fs::read(&path).expect("leer");
        let thumb = render_thumbnail(&bytes, &path).expect("miniatura");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(thumb.dimensions(), (THUMB_SIDE, THUMB_SIDE / 2));
    }

    #[test]
    fn full_cache_is_bounded_by_pixel_budget() {
        let mut cache: ByteLru<PathBuf, usize> = ByteLru::new(FULL_CACHE_BYTES, FULL_CACHE_ENTRIES);
        for index in 0..4 {
            cache.insert(PathBuf::from(format!("{index}")), index, 200 * 1024 * 1024);
        }
        assert_eq!(cache.len(), 1);
    }
}
