//! Aplicación principal: estado, bucle de fotogramas y ejecución de acciones.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Instant;

use egui::{Color32, Pos2, Rect, TextureHandle, TextureOptions, ThemePreference, ViewportCommand};
use image::RgbaImage;

use crate::branding;
use crate::context_menu::{self, ThumbCommand};
use crate::dialogs::Dialog;
use crate::editor::Editor;
use crate::editor::tools::{CanvasEvent, Tool, ToolState};
use crate::editor::transform::GeoOp;
use crate::error::{AppError, file_label};
use crate::escape::{self, EscAction, EscContext};
use crate::export::{self, ExportFormat, ExportOptions};
use crate::file_info::FileInfo;
use crate::folder::{self, FolderState, SUPPORTED_EXTENSIONS};
use crate::gallery::{Gallery, GalleryAction};
use crate::loader::{self, ImageLoader, LoadEvent, LoadedImage, Neighbour, PreviewImage};
use crate::os_actions;
use crate::pixels;
use crate::settings::{self, Settings};
use crate::shell_dialog::ShellDialogState;
use crate::strings;
use crate::tasks::{TaskKind, TaskOutcome, TaskRunner};
use crate::textures::{self, Placeholder, PreviewView, TexEntry, TextureCache, UploadQueue};
use crate::theme;
use crate::toast::Toasts;
use crate::trace;
use crate::update::{UpdateEvent, UpdateManager, UpdateStatus};
use crate::viewer::{self, KEY_ZOOM_STEP, ViewState};
use crate::welcome::WelcomeState;

/// Margen entre la imagen y el borde de la ventana en modo Vista.
const VIEW_MARGIN: i8 = 6;
/// Si la imagen completa tarda más que esto, la vista previa muestra el aviso «Cargando…».
const SLOW_FULL_LOAD: std::time::Duration = std::time::Duration::from_millis(400);
/// Margen superior de la galería, bajo el título y los botones de ventana.
const GALLERY_TOP_MARGIN: i8 = 42;

/// Imagen abierta con su estado de edición.
pub struct Document {
    pub path: PathBuf,
    pub editor: Editor,
    pub texture: Option<TextureHandle>,
    pub texture_revision: u64,
    /// Lado largo (px) de la textura actual: la vista previa o, tras hacer zoom, la nítida.
    pub texture_side: u32,
    pub format_label: String,
    pub file_size: u64,
    pub view: ViewState,
}

impl Document {
    pub fn name(&self) -> String {
        file_label(&self.path)
    }
}

/// Acción que hay que confirmar si hay cambios sin guardar.
#[derive(Debug, Clone)]
pub enum PendingAction {
    OpenPath(PathBuf),
    OpenIndex(usize),
    /// Salir del modo Edición (si hay cambios, se guardan o se descartan antes).
    ExitEdit,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Viewer,
    Gallery,
}

impl Action {
    /// Acciones que necesitan la imagen completa (no sirven sobre la vista previa).
    fn needs_loaded_document(self) -> bool {
        matches!(
            self,
            Self::ToggleEdit
                | Self::SetTool(_)
                | Self::Geo(_)
                | Self::OpenResize
                | Self::ApplyCrop
                | Self::DeleteSelected
                | Self::Undo
                | Self::Redo
                | Self::Copy
                | Self::Save
                | Self::SaveAs
                | Self::ShowProperties
                | Self::EditWith(_)
                | Self::EditGeo(_)
                | Self::EditResize
        )
    }
}

/// Todo lo que el usuario puede pedir desde botones o atajos.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    OpenDialog,
    Previous,
    Next,
    First,
    Last,
    ToggleGallery,
    FitWindow,
    ActualSize,
    ZoomIn,
    ZoomOut,
    ToggleFullscreen,
    ToggleEdit,
    ToggleBars,
    ToggleHelp,
    ToggleAbout,
    CheckForUpdates,
    ToggleShellIntegration,
    SetTool(Tool),
    Geo(GeoOp),
    OpenResize,
    ApplyCrop,
    CancelEdit,
    DeleteSelected,
    Undo,
    Redo,
    Copy,
    Save,
    SaveAs,
    /// Esc: aplica la prioridad de `escape::decide`.
    Escape,
    CloseWindow,
    Minimize,
    ToggleMaximize,
    CopyPath,
    /// Selector «Abrir con…» de Windows.
    OpenWith,
    ShowInExplorer,
    /// Entra en Edición con la herramienta ya elegida.
    EditWith(Tool),
    /// Entra en Edición y aplica el giro o volteo (queda pendiente de guardar).
    EditGeo(GeoOp),
    /// Entra en Edición y abre el diálogo de redimensionado.
    EditResize,
    ShowProperties,
}

pub enum FileDialogResult {
    Open(Option<PathBuf>),
    SaveAs(Option<PathBuf>),
}

pub struct ColibriApp {
    pub(crate) settings: Settings,
    settings_path: Option<PathBuf>,
    saved_settings: Settings,
    pub(crate) mode: Mode,
    pub(crate) doc: Option<Document>,
    pub(crate) loading: Option<PathBuf>,
    pub(crate) folder: FolderState,
    folder_dir: Option<PathBuf>,
    pub(crate) loader: ImageLoader,
    tasks: TaskRunner,
    pub(crate) gallery: Gallery,
    pub(crate) tools: ToolState,
    pub(crate) toasts: Toasts,
    pub(crate) dialog: Dialog,
    pub(crate) show_bars: bool,
    /// Modo Edición (barras de herramientas); falso = modo Vista.
    pub(crate) editing: bool,
    pub(crate) side_panel_open: bool,
    pub(crate) last_activity: Instant,
    pub(crate) bar_hovered: bool,
    pub(crate) bar_drag: Option<Pos2>,
    pub(crate) fullscreen: bool,
    pub(crate) maximized: bool,
    /// El puntero está sobre el título o los botones de ventana flotantes.
    pub(crate) chrome_hovered: bool,
    pub(crate) shadow_applied: bool,
    pub(crate) logo: Option<TextureHandle>,
    pub(crate) export: ExportOptions,
    file_dialog: Option<Receiver<FileDialogResult>>,
    pub(crate) after_save: Option<PendingAction>,
    force_close: bool,
    pub(crate) saving: bool,
    pub(crate) skip_overwrite_prompt: bool,
    pub(crate) last_canvas: Option<Rect>,
    title: String,
    /// Texturas de vista previa recientes (volver atrás es instantáneo).
    textures: TextureCache,
    /// Vista previa mostrada mientras llega la imagen completa de `loading`.
    preview: Option<PreviewView>,
    /// Miniatura estirada mostrada hasta que llega la vista previa.
    placeholder: Option<Placeholder>,
    /// Vistas previas de vecinas pendientes de subir (una por fotograma).
    uploads: UploadQueue,
    /// Textura nítida en construcción: (ruta, revisión del editor).
    texture_pending: Option<(PathBuf, u64)>,
    loading_since: Instant,
    /// Ruta para la que ya se planificó la precarga de vecinas.
    preload_for: Option<PathBuf>,
    /// Sentido de la última navegación: la precarga mira más lejos en esa dirección.
    nav_forward: bool,
    first_frame_traced: bool,
    pub(crate) update_manager: UpdateManager,
    /// Propuesta de actualización en espera de que se cierre el diálogo actual.
    pending_update: Option<(String, String, String)>,
}

impl ColibriApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        initial: Option<PathBuf>,
        first_run: bool,
    ) -> Self {
        let settings_path = settings::default_path();
        let (settings, settings_error) = match settings_path.as_deref().map(Settings::load) {
            Some(Ok(loaded)) => (loaded, None),
            Some(Err(error)) => (Settings::default(), Some(error)),
            None => (Settings::default(), None),
        };
        let ctx = &cc.egui_ctx;
        theme::install(ctx);
        ctx.set_theme(if settings.dark {
            ThemePreference::Dark
        } else {
            ThemePreference::Light
        });
        // Los atajos +/-/0 son del zoom de la imagen, no del zoom de la interfaz.
        ctx.options_mut(|options| options.zoom_with_keyboard = false);

        let logo = branding::logo_image().map(|logo| {
            let size = [logo.width() as usize, logo.height() as usize];
            ctx.load_texture(
                "logo",
                egui::ColorImage::from_rgba_unmultiplied(size, logo.as_raw()),
                TextureOptions::LINEAR,
            )
        });

        let last_update_check = settings.last_update_check;
        let mut update_manager = UpdateManager::new();
        update_manager.seed_last_check(last_update_check);

        let mut app = Self {
            gallery: Gallery::new(ctx, settings.thumb_size),
            export: ExportOptions {
                format: ExportFormat::Png,
                jpeg_quality: settings.jpeg_quality,
            },
            saved_settings: settings.clone(),
            settings,
            settings_path,
            mode: Mode::Viewer,
            doc: None,
            loading: None,
            folder: FolderState::default(),
            folder_dir: None,
            loader: ImageLoader::new(ctx),
            tasks: TaskRunner::new(ctx),
            tools: ToolState::default(),
            toasts: Toasts::default(),
            dialog: Dialog::None,
            show_bars: true,
            editing: false,
            side_panel_open: true,
            last_activity: Instant::now(),
            bar_hovered: false,
            bar_drag: None,
            fullscreen: false,
            maximized: false,
            chrome_hovered: false,
            shadow_applied: false,
            logo,
            file_dialog: None,
            after_save: None,
            force_close: false,
            saving: false,
            skip_overwrite_prompt: false,
            last_canvas: None,
            title: String::new(),
            textures: TextureCache::default(),
            preview: None,
            placeholder: None,
            uploads: UploadQueue::default(),
            texture_pending: None,
            loading_since: Instant::now(),
            preload_for: None,
            nav_forward: true,
            first_frame_traced: false,
            update_manager,
            pending_update: None,
        };
        trace::milestone("aplicación creada");
        app.refresh_preview_side(ctx);
        if let Some(error) = settings_error {
            app.toasts.error(error.to_string());
        }
        if crate::editor::font::annotation_font().is_none() {
            app.toasts.error(strings::FONT_MISSING);
        }
        // Si se ejecuta un exe más nuevo que la copia instalada, actualizarla.
        match crate::install::sync_installed_copy() {
            Ok(Some(message)) => app.toasts.success(message),
            Ok(None) => {}
            Err(error) => app
                .toasts
                .error(format!("No se pudo actualizar la copia instalada: {error}")),
        }
        if first_run {
            app.dialog = Dialog::Welcome(Box::new(WelcomeState::new(initial.clone())));
        }
        if let Some(path) = initial {
            app.open_from_user(ctx, path);
        }
        app
    }

    /// Cierra la ventana sin preguntar (tras relanzar la copia instalada).
    pub(crate) fn close_now(&mut self, ctx: &egui::Context) {
        self.force_close = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Pide una comprobación de actualizaciones sin bloquear la interfaz.
    pub(crate) fn check_for_updates_manual(&mut self) {
        if self.update_manager.is_busy() {
            self.toasts
                .info("Ya hay una comprobación o descarga en curso…");
            return;
        }
        self.toasts.info("Buscando actualizaciones…");
        self.update_manager.start_check();
    }

    /// Lanza la descarga de la actualización disponible sin bloquear la interfaz.
    pub(crate) fn start_update_download(&mut self, download_url: String) {
        if self.update_manager.is_busy() {
            self.toasts.info("Ya hay una descarga en curso…");
            return;
        }
        self.toasts.info("Descargando actualización…");
        self.update_manager.start_download(download_url);
    }

    /// Aplica la actualización descargada: ejecuta el script batch y cierra la app.
    pub(crate) fn apply_update_now(&mut self, ctx: &egui::Context) -> Result<(), String> {
        if !matches!(self.update_manager.status, UpdateStatus::ReadyToApply) {
            return Err("No hay actualización lista para aplicar".to_string());
        }
        let script_path = UpdateManager::create_update_script()?;
        UpdateManager::apply_update(&script_path)?;
        self.close_now(ctx);
        Ok(())
    }

    /// Atiende los resultados de actualización en segundo plano y lanza la comprobación diaria.
    fn poll_updates(&mut self, ctx: &egui::Context) {
        if self.update_manager.should_check() && !self.update_manager.is_busy() {
            self.update_manager.start_check();
        }
        if let Some(event) = self.update_manager.poll() {
            if let Some(last) = self.update_manager.last_check {
                self.settings.last_update_check = last;
            }
            self.handle_update_event(ctx, event);
        }
        if self.dialog.is_none()
            && let Some((current, latest, download_url)) = self.pending_update.take()
        {
            self.dialog = Dialog::UpdateAvailable {
                current,
                latest,
                download_url,
            };
        }
        if self.update_manager.is_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    /// Traduce un evento de actualización en avisos y diálogos visibles para el usuario.
    fn handle_update_event(&mut self, ctx: &egui::Context, event: UpdateEvent) {
        match event {
            UpdateEvent::UpToDate { current } => {
                self.toasts.success(format!(
                    "Estás usando la versión más reciente (v{current})."
                ));
            }
            UpdateEvent::Available {
                current,
                latest,
                download_url,
            } => {
                self.toasts.info(format!(
                    "Nueva versión disponible: v{latest} (tienes v{current})."
                ));
                if self.dialog.is_none() {
                    self.dialog = Dialog::UpdateAvailable {
                        current,
                        latest,
                        download_url,
                    };
                } else if !matches!(self.dialog, Dialog::About) {
                    // Si hay otro diálogo abierto (bienvenida, etc.), se propone al cerrarlo.
                    self.pending_update = Some((current, latest, download_url));
                }
            }
            UpdateEvent::CheckFailed(message) => {
                self.toasts.error(format!(
                    "No se pudo comprobar si hay actualizaciones: {message}"
                ));
            }
            UpdateEvent::DownloadReady => {
                self.toasts
                    .success("Actualización descargada. Reiniciando para aplicarla…");
                if let Err(error) = self.apply_update_now(ctx) {
                    self.toasts
                        .error(format!("No se pudo aplicar la actualización: {error}"));
                }
            }
            UpdateEvent::DownloadFailed(message) => {
                self.toasts
                    .error(format!("No se pudo descargar la actualización: {message}"));
            }
        }
    }

    pub(crate) fn dark(&self) -> bool {
        self.settings.dark
    }

    pub(crate) fn set_dark(&mut self, ctx: &egui::Context, dark: bool) {
        self.settings.dark = dark;
        ctx.set_theme(if dark {
            ThemePreference::Dark
        } else {
            ThemePreference::Light
        });
    }

    /// Modo Edición activo: solo con una imagen abierta en el visor (no en la galería).
    pub(crate) fn in_edit_mode(&self) -> bool {
        self.editing && self.mode == Mode::Viewer && self.doc.is_some()
    }

    /// Entra en Edición o, si ya se está editando, sale (preguntando si hay cambios).
    fn toggle_edit(&mut self, ctx: &egui::Context) {
        if self.in_edit_mode() {
            self.guard(ctx, PendingAction::ExitEdit);
        } else if self.mode == Mode::Viewer && self.doc.is_some() {
            self.editing = true;
            self.last_activity = Instant::now();
            if let Some(doc) = &mut self.doc {
                self.tools.set_tool(Tool::Select, &mut doc.editor);
            }
        }
    }

    /// Vuelve al modo Vista. Si aún hay cambios (descartados), recarga la imagen del disco.
    fn leave_edit(&mut self) {
        self.editing = false;
        self.last_activity = Instant::now();
        let discard_path = match &mut self.doc {
            Some(doc) => {
                self.tools.set_tool(Tool::Select, &mut doc.editor);
                doc.editor.is_dirty().then(|| doc.path.clone())
            }
            None => None,
        };
        if let Some(path) = discard_path {
            self.begin_open(path);
        }
    }

    /// Guarda los ajustes en disco cuando cambian (sin escribir mientras se arrastra un control).
    fn persist_settings(&mut self, ctx: &egui::Context) {
        self.settings.thumb_size = self.gallery.thumb_size;
        self.settings.jpeg_quality = self.export.jpeg_quality;
        if self.settings == self.saved_settings || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        self.saved_settings = self.settings.clone();
        if let Some(path) = &self.settings_path
            && let Err(error) = self.settings.save(path)
        {
            self.toasts.error(error.to_string());
        }
    }

    pub(crate) fn is_dirty(&self) -> bool {
        self.doc.as_ref().is_some_and(|doc| doc.editor.is_dirty())
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.saving || self.file_dialog.is_some()
    }

    // ------------------------------------------------------------------
    // Apertura y navegación
    // ------------------------------------------------------------------

    /// Abre una ruta que viene del usuario (argumento, arrastre, diálogo), validándola.
    pub fn open_from_user(&mut self, ctx: &egui::Context, path: PathBuf) {
        if path.is_dir() {
            self.toasts.error(strings::NOT_A_FILE);
            return;
        }
        if !folder::is_supported_image(&path) {
            self.toasts.error(strings::UNSUPPORTED_FILE);
            return;
        }
        self.guard(ctx, PendingAction::OpenPath(path));
    }

    /// Ejecuta la acción o, si hay cambios sin guardar, pide confirmación antes.
    pub(crate) fn guard(&mut self, ctx: &egui::Context, action: PendingAction) {
        if self.is_dirty() {
            self.dialog = Dialog::Unsaved(action);
        } else {
            self.run_pending(ctx, action);
        }
    }

    pub(crate) fn run_pending(&mut self, ctx: &egui::Context, action: PendingAction) {
        match action {
            PendingAction::OpenPath(path) => self.begin_open(path),
            PendingAction::OpenIndex(index) => {
                if let Some(path) = self.folder.files.get(index).cloned() {
                    self.nav_forward =
                        folder::is_forward(self.folder.index, index, self.folder.len());
                    self.folder.index = index;
                    self.begin_open(path);
                }
            }
            PendingAction::ExitEdit => self.leave_edit(),
            PendingAction::Close => {
                self.force_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    /// Empieza a cargar `path` en segundo plano (o lo instala si ya estaba precargada).
    fn begin_open(&mut self, path: PathBuf) {
        self.mode = Mode::Viewer;
        let in_known_folder = self.folder.files.iter().position(|known| *known == path);
        match in_known_folder {
            Some(index) => self.folder.index = index,
            None => {
                self.folder = FolderState::new(vec![path.clone()], &path);
                self.gallery.clear();
                self.start_folder_scan(&path);
            }
        }
        self.loading = Some(path.clone());
        self.loading_since = Instant::now();
        self.preview = None;
        self.placeholder = None;
        self.texture_pending = None;
        self.preload_for = None;
        trace::mark_open(&path);
        match (self.loader.cached(&path), self.textures.get(&path)) {
            // Imagen y textura ya listas: apertura instantánea.
            (Some(full), texture) => self.install_document(full, texture),
            // Solo la vista previa: se pinta ya y la completa llega en segundo plano.
            (None, Some(entry)) => {
                self.show_preview(path.clone(), entry);
                self.loader.request(&path, false, true);
                self.plan_preload(false);
            }
            (None, None) => self.loader.request(&path, true, true),
        }
    }

    fn show_preview(&mut self, path: PathBuf, entry: TexEntry) {
        self.placeholder = None;
        self.preview = Some(PreviewView {
            path,
            entry,
            view: ViewState::default(),
            since: self.loading_since,
        });
    }

    /// ¿Se está pintando la vista previa de una imagen que aún no se puede editar?
    fn showing_preview(&self) -> bool {
        !self.in_edit_mode()
            && self
                .preview
                .as_ref()
                .is_some_and(|preview| self.loading.as_ref() == Some(&preview.path))
    }

    fn showing_placeholder(&self) -> bool {
        !self.in_edit_mode()
            && !self.showing_preview()
            && self
                .placeholder
                .as_ref()
                .is_some_and(|holder| self.loading.as_ref() == Some(&holder.path))
    }

    /// Calcula el lado de la vista previa según el tamaño de la ventana y avisa al cargador.
    fn refresh_preview_side(&self, ctx: &egui::Context) {
        let (screen, ppp, max_side) = ctx.input(|i| {
            (
                i.content_rect().size(),
                i.pixels_per_point,
                i.max_texture_side as u32,
            )
        });
        let (width, height) = if screen.x > 1.0 && screen.y > 1.0 {
            (screen.x * ppp, screen.y * ppp)
        } else {
            (1180.0 * ppp, 760.0 * ppp)
        };
        self.loader
            .set_preview_side(pixels::preview_side((width, height), max_side));
    }

    fn texture_limit(ctx: &egui::Context) -> u32 {
        ctx.input(|i| i.max_texture_side as u32).max(512)
    }

    fn start_folder_scan(&mut self, path: &Path) {
        let Some(dir) = path.parent().map(Path::to_path_buf) else {
            return;
        };
        if self.folder_dir.as_ref() == Some(&dir) && self.folder.len() > 1 {
            return;
        }
        self.folder_dir = Some(dir.clone());
        let for_path = path.to_path_buf();
        self.tasks.spawn(TaskKind::ScanFolder, move || {
            let files = folder::list_images(&dir)?;
            Ok(TaskOutcome::FolderScanned { for_path, files })
        });
    }

    /// Instala la imagen completa como documento editable, reutilizando la textura de la vista
    /// previa (y su zoom) si existe.
    fn install_document(&mut self, loaded: Arc<LoadedImage>, texture: Option<TexEntry>) {
        self.loading = None;
        self.placeholder = None;
        let view = match self.preview.take() {
            Some(preview) if preview.path == loaded.path => preview.view,
            _ => ViewState::default(),
        };
        // Una textura de otra versión del archivo (cambió en disco) no sirve.
        let texture = texture.filter(|entry| entry.source_size == loaded.image.dimensions());
        let editor = Editor::new(Arc::clone(&loaded.image), loaded.has_alpha);
        self.tools.reset_for_document(&editor);
        self.export.format = ExportFormat::from_path(&loaded.path).unwrap_or(ExportFormat::Png);
        self.doc = Some(Document {
            path: loaded.path.clone(),
            editor,
            texture_side: texture.as_ref().map_or(0, TexEntry::long_side),
            texture: texture.map(|entry| entry.handle),
            texture_revision: 0,
            format_label: loaded.format_label.clone(),
            file_size: loaded.file_size,
            view,
        });
        self.plan_preload(false);
    }

    /// Rutas que se necesitan ahora: la actual (abierta o en carga) y sus vecinas.
    fn neighbour_paths(&self, current: &Path) -> Vec<PathBuf> {
        folder::preload_order(self.folder.index, self.folder.len(), self.nav_forward)
            .into_iter()
            .filter_map(|index| self.folder.files.get(index).cloned())
            .filter(|path| path != current)
            .collect()
    }

    /// Planifica la precarga de las vecinas (vista previa primero). Con `force` se repite aunque
    /// ya se hubiera planificado para esta imagen (por ejemplo, cuando cambia la carpeta).
    fn plan_preload(&mut self, force: bool) {
        let current = self
            .loading
            .clone()
            .or_else(|| self.doc.as_ref().map(|doc| doc.path.clone()));
        let Some(current) = current else {
            return;
        };
        if !force && self.preload_for.as_ref() == Some(&current) {
            return;
        }
        self.preload_for = Some(current.clone());
        let neighbours: Vec<Neighbour> = self
            .neighbour_paths(&current)
            .into_iter()
            .map(|path| Neighbour {
                want_preview: !self.textures.contains(&path),
                path,
            })
            .collect();
        let mut keep: Vec<PathBuf> = neighbours.iter().map(|n| n.path.clone()).collect();
        keep.push(current.clone());
        self.uploads.retain_wanted(&keep);
        self.loader.set_preload(&current, &neighbours);
    }

    fn navigate_to(&mut self, ctx: &egui::Context, index: Option<usize>) {
        if let Some(index) = index {
            self.guard(ctx, PendingAction::OpenIndex(index));
        }
    }

    // ------------------------------------------------------------------
    // Segundo plano
    // ------------------------------------------------------------------

    fn poll_background(&mut self, ctx: &egui::Context) {
        for event in self.loader.poll() {
            match event {
                LoadEvent::Placeholder { path, thumb } => self.on_placeholder(ctx, path, &thumb),
                LoadEvent::Preview(preview) => self.on_preview(ctx, *preview),
                LoadEvent::Loaded(loaded) => {
                    if self.loading.as_ref() == Some(&loaded.path) {
                        let texture = self.textures.get(&loaded.path);
                        self.install_document(loaded, texture);
                    }
                }
                LoadEvent::Failed { path, error } => {
                    if self.loading.as_ref() == Some(&path) {
                        self.loading = None;
                        self.preview = None;
                        self.placeholder = None;
                        self.sync_folder_index_with_document();
                        self.toasts.error(error.to_string());
                    }
                }
            }
        }
        self.drain_uploads(ctx);
        for outcome in self.tasks.poll() {
            self.handle_task(ctx, outcome);
        }
        let results: Vec<FileDialogResult> = self
            .file_dialog
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        if !results.is_empty() {
            self.file_dialog = None;
        }
        for result in results {
            match result {
                FileDialogResult::Open(Some(path)) => self.open_from_user(ctx, path),
                FileDialogResult::SaveAs(Some(path)) => self.save_as_chosen(ctx, path),
                FileDialogResult::Open(None) | FileDialogResult::SaveAs(None) => {}
            }
        }
    }

    /// Marcador: miniatura de la caché de disco mientras llega la vista previa.
    fn on_placeholder(&mut self, ctx: &egui::Context, path: PathBuf, thumb: &RgbaImage) {
        if self.loading.as_ref() != Some(&path) || self.preview.is_some() {
            return;
        }
        let size = [thumb.width() as usize, thumb.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, thumb.as_raw());
        self.placeholder = Some(Placeholder {
            path,
            texture: ctx.load_texture("placeholder", color, TextureOptions::LINEAR),
            size: thumb.dimensions(),
        });
    }

    /// Llega una vista previa: se sube ya si es la que se espera; las de vecinas, de una en una.
    fn on_preview(&mut self, ctx: &egui::Context, preview: PreviewImage) {
        let is_current = self.loading.as_ref() == Some(&preview.path);
        let adopt = self.doc.as_ref().is_some_and(|doc| {
            doc.path == preview.path
                && doc.texture.is_none()
                && doc.editor.image_revision() == 0
                && doc.editor.size() == preview.source_size
        });
        if !is_current && !adopt {
            self.uploads.push(preview);
            return;
        }
        let entry = self.upload_preview(ctx, preview);
        let path = entry.0;
        let entry = entry.1;
        self.textures.insert(path.clone(), entry.clone());
        if is_current {
            self.show_preview(path, entry);
            self.plan_preload(false);
        } else if let Some(doc) = &mut self.doc {
            doc.texture_side = entry.long_side();
            doc.texture = Some(entry.handle);
            doc.texture_revision = 0;
        }
    }

    fn upload_preview(&self, ctx: &egui::Context, preview: PreviewImage) -> (PathBuf, TexEntry) {
        let mut watch = trace::Stopwatch::start();
        let uploaded = textures::upload(ctx, preview);
        trace::log(
            "texture-ui",
            &uploaded.0,
            &format!(
                "load_texture {:.2} ms ({}x{})",
                trace::ms(watch.lap()),
                uploaded.1.size[0],
                uploaded.1.size[1]
            ),
        );
        uploaded
    }

    /// Sube como mucho una vista previa de vecina por fotograma.
    fn drain_uploads(&mut self, ctx: &egui::Context) {
        if let Some(preview) = self.uploads.pop() {
            let (path, entry) = self.upload_preview(ctx, preview);
            self.textures.insert(path, entry);
        }
        if !self.uploads.is_empty() {
            ctx.request_repaint();
        }
    }

    /// Tras un fallo de carga, el índice de la carpeta vuelve a apuntar a la imagen abierta.
    fn sync_folder_index_with_document(&mut self) {
        if let Some(doc) = &self.doc
            && let Some(index) = self.folder.files.iter().position(|path| *path == doc.path)
        {
            self.folder.index = index;
        }
    }

    fn handle_task(&mut self, ctx: &egui::Context, outcome: TaskOutcome) {
        match outcome {
            TaskOutcome::Saved {
                path,
                version,
                bytes,
                format,
            } => self.on_saved(ctx, path, version, bytes, format),
            TaskOutcome::Copied => self.toasts.success(strings::COPIED),
            TaskOutcome::Converted(Some((path, bytes))) => {
                self.loader.invalidate(&path);
                self.textures.remove(&path);
                self.gallery.invalidate(&path);
                self.toasts
                    .success(strings::saved(&file_label(&path), bytes));
            }
            TaskOutcome::Converted(None) => {}
            TaskOutcome::Resized(image) => self.on_resized(image),
            TaskOutcome::Texture {
                path,
                revision,
                color,
            } => self.on_texture_ready(ctx, path, revision, color),
            TaskOutcome::FolderScanned { for_path, files } => {
                let current = self
                    .loading
                    .clone()
                    .or_else(|| self.doc.as_ref().map(|doc| doc.path.clone()));
                if current.as_ref() == Some(&for_path) {
                    self.folder = FolderState::new(files, &for_path);
                    self.gallery.clear();
                    self.plan_preload(true);
                }
            }
            TaskOutcome::Failed { kind, error } => {
                match kind {
                    TaskKind::Save => {
                        self.saving = false;
                        self.after_save = None;
                    }
                    TaskKind::Resize => self.dialog = Dialog::None,
                    TaskKind::Texture => self.texture_pending = None,
                    TaskKind::ScanFolder | TaskKind::Copy | TaskKind::Convert => {}
                }
                self.toasts.error(error.to_string());
            }
        }
    }

    fn on_saved(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        version: u64,
        bytes: u64,
        format: ExportFormat,
    ) {
        self.saving = false;
        self.loader.invalidate(&path);
        self.textures.remove(&path);
        self.gallery.invalidate(&path);
        let mut rescan = false;
        if let Some(doc) = &mut self.doc {
            doc.editor.mark_saved(version);
            if doc.path != path {
                rescan = !self.folder.files.contains(&path);
                doc.path = path.clone();
            }
            doc.file_size = bytes;
            doc.format_label = format.label().to_owned();
        }
        if rescan {
            self.folder_dir = None;
            self.start_folder_scan(&path);
            self.folder.files.push(path.clone());
            folder::sort_natural(&mut self.folder.files);
        }
        self.sync_folder_index_with_document();
        self.toasts
            .success(strings::saved(&file_label(&path), bytes));
        if let Some(action) = self.after_save.take() {
            self.run_pending(ctx, action);
        }
    }

    fn on_resized(&mut self, image: RgbaImage) {
        self.dialog = Dialog::None;
        if let Some(doc) = &mut self.doc {
            doc.editor.apply_resized(image);
            doc.view.fit_to_window();
            self.tools.refresh_crop(&doc.editor);
        }
    }

    // ------------------------------------------------------------------
    // Guardar, copiar, redimensionar
    // ------------------------------------------------------------------

    /// Ctrl+S: guarda sobre el archivo (con la extensión del formato elegido).
    pub(crate) fn request_save(&mut self, ctx: &egui::Context) {
        let Some(doc) = &self.doc else {
            self.toasts.info(strings::NO_IMAGE_TO_EDIT);
            return;
        };
        if self.saving {
            return;
        }
        let target = export::with_format_extension(&doc.path, self.export.format);
        if !doc.editor.is_dirty() && target == doc.path {
            self.toasts.info(strings::NOTHING_TO_SAVE);
            return;
        }
        if target.exists() && !self.skip_overwrite_prompt {
            self.dialog = Dialog::overwrite(target);
        } else {
            self.start_save(ctx, target);
        }
    }

    pub(crate) fn start_save(&mut self, _ctx: &egui::Context, target: PathBuf) {
        let Some(doc) = &self.doc else {
            return;
        };
        let format = ExportFormat::from_path(&target).unwrap_or(self.export.format);
        let options = ExportOptions {
            format,
            jpeg_quality: self.export.jpeg_quality,
        };
        let image = Arc::clone(doc.editor.image());
        let annotations = doc.editor.annotations.clone();
        let version = doc.editor.version();
        self.saving = true;
        self.tasks.spawn(TaskKind::Save, move || {
            let flattened = crate::editor::raster::flatten(&image, &annotations);
            let bytes = export::save_image(&flattened, &target, &options)?;
            Ok(TaskOutcome::Saved {
                path: target,
                version,
                bytes,
                format,
            })
        });
    }

    pub(crate) fn request_save_as(&mut self, ctx: &egui::Context) {
        let Some(doc) = &self.doc else {
            self.toasts.info(strings::NO_IMAGE_TO_EDIT);
            return;
        };
        if self.file_dialog.is_some() {
            return;
        }
        let current_format = self.export.format;
        let suggested = export::with_format_extension(&doc.path, current_format);
        let (tx, rx) = mpsc::channel();
        self.file_dialog = Some(rx);
        let ctx = ctx.clone();
        let spawned = thread::Builder::new()
            .name("colibri-save-dialog".to_owned())
            .spawn(move || {
                let dialog = save_dialog(&suggested, current_format);
                // Si la ventana ya se cerró, nadie recibirá el resultado.
                let _ = tx.send(FileDialogResult::SaveAs(dialog.save_file()));
                ctx.request_repaint();
            });
        if let Err(error) = spawned {
            self.file_dialog = None;
            self.toasts
                .error(format!("No se pudo abrir el diálogo de guardado: {error}."));
        }
    }

    fn save_as_chosen(&mut self, ctx: &egui::Context, picked: PathBuf) {
        let path = if ExportFormat::from_path(&picked).is_some() {
            picked.clone()
        } else {
            export::with_format_extension(&picked, self.export.format)
        };
        // El diálogo nativo ya preguntó por `picked`; solo preguntamos si añadimos la extensión.
        if path != picked && path.exists() {
            self.dialog = Dialog::overwrite(path);
            return;
        }
        if let Some(format) = ExportFormat::from_path(&path) {
            self.export.format = format;
        }
        self.start_save(ctx, path);
    }

    fn request_open_dialog(&mut self, ctx: &egui::Context) {
        if self.file_dialog.is_some() {
            return;
        }
        let directory = self
            .doc
            .as_ref()
            .and_then(|doc| doc.path.parent().map(Path::to_path_buf));
        let (tx, rx) = mpsc::channel();
        self.file_dialog = Some(rx);
        let ctx = ctx.clone();
        let spawned = thread::Builder::new()
            .name("colibri-open-dialog".to_owned())
            .spawn(move || {
                let mut dialog = rfd::FileDialog::new()
                    .set_title("Abrir imagen")
                    .add_filter("Imágenes", SUPPORTED_EXTENSIONS.as_slice());
                if let Some(directory) = directory {
                    dialog = dialog.set_directory(directory);
                }
                // Si la ventana ya se cerró, nadie recibirá el resultado.
                let _ = tx.send(FileDialogResult::Open(dialog.pick_file()));
                ctx.request_repaint();
            });
        if let Err(error) = spawned {
            self.file_dialog = None;
            self.toasts
                .error(format!("No se pudo abrir el diálogo de archivos: {error}."));
        }
    }

    fn copy_to_clipboard(&mut self) {
        let Some(doc) = &self.doc else {
            self.toasts.info(strings::NO_IMAGE_TO_EDIT);
            return;
        };
        let image = Arc::clone(doc.editor.image());
        let annotations = doc.editor.annotations.clone();
        self.tasks.spawn(TaskKind::Copy, move || {
            let flattened = crate::editor::raster::flatten(&image, &annotations);
            set_clipboard_image(flattened)
        });
    }

    /// Copia al portapapeles una imagen del disco sin abrirla (menú de la galería).
    fn copy_file_to_clipboard(&mut self, path: PathBuf) {
        self.tasks.spawn(TaskKind::Copy, move || {
            let loaded = loader::decode_file(&path)?;
            set_clipboard_image(loaded.image.as_ref().clone())
        });
    }

    /// Copia la ruta del archivo como texto.
    fn copy_path(&mut self, ctx: &egui::Context, path: &Path) {
        ctx.copy_text(path.display().to_string());
        self.toasts.success(strings::PATH_COPIED);
    }

    /// Resultado de una acción del sistema: los errores se muestran como aviso.
    fn report(&mut self, result: Result<(), AppError>) {
        if let Err(error) = result {
            self.toasts.error(error.to_string());
        }
    }

    /// Ruta del documento abierto, o aviso si no hay imagen.
    fn current_path(&mut self) -> Option<PathBuf> {
        let path = if self.showing_preview() {
            self.preview.as_ref().map(|preview| preview.path.clone())
        } else {
            self.doc.as_ref().map(|doc| doc.path.clone())
        };
        if path.is_none() {
            self.toasts.info(strings::NO_IMAGE_TO_EDIT);
        }
        path
    }

    /// «Guardar como / Convertir» para una imagen del disco que no está abierta.
    fn request_convert(&mut self, source: PathBuf) {
        let format = ExportFormat::from_path(&source).unwrap_or(ExportFormat::Png);
        let quality = self.export.jpeg_quality;
        self.tasks.spawn(TaskKind::Convert, move || {
            let suggested = export::with_format_extension(&source, format);
            let Some(picked) = save_dialog(&suggested, format).save_file() else {
                return Ok(TaskOutcome::Converted(None));
            };
            let target = if ExportFormat::from_path(&picked).is_some() {
                picked
            } else {
                export::with_format_extension(&picked, format)
            };
            let options = ExportOptions {
                format: ExportFormat::from_path(&target).unwrap_or(format),
                jpeg_quality: quality,
            };
            let loaded = loader::decode_file(&source)?;
            let bytes = export::save_image(&loaded.image, &target, &options)?;
            Ok(TaskOutcome::Converted(Some((target, bytes))))
        });
    }

    /// Entra en Edición (si hace falta) para aplicar una acción del menú contextual.
    fn enter_edit_for_menu(&mut self) -> bool {
        if self.mode != Mode::Viewer || self.doc.is_none() {
            return false;
        }
        if !self.editing {
            self.editing = true;
            self.last_activity = Instant::now();
        }
        true
    }

    fn edit_with_tool(&mut self, tool: Tool) {
        if self.enter_edit_for_menu()
            && let Some(doc) = &mut self.doc
        {
            self.tools.set_tool(tool, &mut doc.editor);
        }
    }

    /// Órdenes del menú contextual de una miniatura de la galería.
    fn gallery_command(&mut self, ctx: &egui::Context, index: usize, command: ThumbCommand) {
        let Some(path) = self.folder.files.get(index).cloned() else {
            return;
        };
        match command {
            ThumbCommand::Open => {
                self.mode = Mode::Viewer;
                let is_current = index == self.folder.index && self.doc.is_some();
                if !is_current {
                    self.guard_open_index(ctx, index);
                }
            }
            ThumbCommand::Copy => self.copy_file_to_clipboard(path),
            ThumbCommand::CopyPath => self.copy_path(ctx, &path),
            ThumbCommand::OpenWith => self.report(os_actions::open_with_dialog(&path)),
            ThumbCommand::ShowInExplorer => self.report(os_actions::show_in_explorer(&path)),
            ThumbCommand::SaveAs => self.request_convert(path),
            ThumbCommand::Properties => {
                self.dialog = Dialog::Properties(Box::new(FileInfo::from_path(&path)));
            }
        }
    }

    fn show_properties(&mut self) {
        if let Some(doc) = &self.doc {
            let info = FileInfo::for_document(
                &doc.path,
                doc.editor.size(),
                doc.file_size,
                &doc.format_label,
            );
            self.dialog = Dialog::Properties(Box::new(info));
        } else {
            self.toasts.info(strings::NO_IMAGE_TO_EDIT);
        }
    }

    /// Esc: ver `escape::decide` para el orden de prioridad.
    fn handle_escape(&mut self, ctx: &egui::Context) {
        let state = EscContext {
            overlay_open: !self.dialog.is_none() || egui::Popup::is_any_open(ctx),
            editing: self.in_edit_mode(),
            tool_pending: self.tools.can_cancel(),
            gallery: self.mode == Mode::Gallery,
            fullscreen: self.fullscreen,
        };
        match escape::decide(state) {
            EscAction::Nothing => {}
            EscAction::CancelTool => {
                if let Some(doc) = &mut self.doc {
                    self.tools.cancel(&mut doc.editor);
                }
            }
            EscAction::ExitEdit => self.guard(ctx, PendingAction::ExitEdit),
            EscAction::BackToViewer => self.mode = Mode::Viewer,
            EscAction::ExitFullscreen => {
                self.fullscreen = false;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            }
            EscAction::CloseWindow => ctx.send_viewport_cmd(ViewportCommand::Close),
        }
    }

    pub(crate) fn start_resize(&mut self, width: u32, height: u32) {
        let Some(doc) = &self.doc else {
            return;
        };
        let image = Arc::clone(doc.editor.image());
        self.dialog = Dialog::Working("Redimensionando la imagen…");
        self.tasks.spawn(TaskKind::Resize, move || {
            Ok(TaskOutcome::Resized(crate::editor::resize::resize_image(
                &image, width, height,
            )))
        });
    }

    // ------------------------------------------------------------------
    // Acciones
    // ------------------------------------------------------------------

    pub(crate) fn apply_action(&mut self, ctx: &egui::Context, action: Action) {
        if self.showing_preview() && action.needs_loaded_document() {
            self.toasts.info(strings::STILL_LOADING);
            return;
        }
        match action {
            Action::OpenDialog => self.request_open_dialog(ctx),
            Action::Previous => self.navigate_to(ctx, self.folder.prev_index()),
            Action::Next => self.navigate_to(ctx, self.folder.next_index()),
            Action::First => self.navigate_to(ctx, self.folder.first_index()),
            Action::Last => self.navigate_to(ctx, self.folder.last_index()),
            Action::ToggleGallery => {
                if !self.in_edit_mode() {
                    self.toggle_gallery();
                }
            }
            Action::ToggleEdit => self.toggle_edit(ctx),
            Action::FitWindow => {
                if let Some((view, _)) = self.active_view() {
                    view.fit_to_window();
                }
            }
            Action::ActualSize => self.zoom_to(1.0),
            Action::ZoomIn => self.zoom_by(KEY_ZOOM_STEP),
            Action::ZoomOut => self.zoom_by(1.0 / KEY_ZOOM_STEP),
            Action::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
            }
            Action::ToggleBars => {
                if !self.in_edit_mode() {
                    self.show_bars = !self.show_bars;
                    if !self.show_bars {
                        self.toasts.info(strings::BARS_HIDDEN);
                    }
                }
            }
            Action::ToggleHelp => {
                self.dialog = if matches!(self.dialog, Dialog::Help) {
                    Dialog::None
                } else {
                    Dialog::Help
                };
            }
            Action::ToggleAbout => {
                self.dialog = if matches!(self.dialog, Dialog::About) {
                    Dialog::None
                } else {
                    Dialog::About
                };
            }
            Action::CheckForUpdates => {
                self.check_for_updates_manual();
            }
            Action::ToggleShellIntegration => {
                self.dialog = if matches!(self.dialog, Dialog::Shell(_)) {
                    Dialog::None
                } else {
                    Dialog::Shell(Box::new(ShellDialogState::open()))
                };
            }
            Action::SetTool(tool) => {
                if let Some(doc) = &mut self.doc {
                    self.tools.set_tool(tool, &mut doc.editor);
                }
            }
            Action::Geo(op) => self.apply_geo(op),
            Action::OpenResize => {
                if let Some(doc) = &self.doc {
                    let (w, h) = doc.editor.size();
                    self.dialog = Dialog::resize(w, h);
                }
            }
            Action::ApplyCrop => self.apply_crop(),
            Action::CancelEdit | Action::Escape => self.handle_escape(ctx),
            Action::CloseWindow => ctx.send_viewport_cmd(ViewportCommand::Close),
            Action::Minimize => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
            Action::ToggleMaximize => {
                self.maximized = !self.maximized;
                ctx.send_viewport_cmd(ViewportCommand::Maximized(self.maximized));
            }
            Action::CopyPath => {
                if let Some(path) = self.current_path() {
                    self.copy_path(ctx, &path);
                }
            }
            Action::OpenWith => {
                if let Some(path) = self.current_path() {
                    self.report(os_actions::open_with_dialog(&path));
                }
            }
            Action::ShowInExplorer => {
                if let Some(path) = self.current_path() {
                    self.report(os_actions::show_in_explorer(&path));
                }
            }
            Action::EditWith(tool) => self.edit_with_tool(tool),
            Action::EditGeo(op) => {
                if self.enter_edit_for_menu() {
                    self.apply_geo(op);
                }
            }
            Action::EditResize => {
                if self.enter_edit_for_menu() {
                    self.apply_action(ctx, Action::OpenResize);
                }
            }
            Action::ShowProperties => self.show_properties(),
            Action::DeleteSelected => {
                if let Some(doc) = &mut self.doc {
                    self.tools.delete_selected(&mut doc.editor);
                }
            }
            Action::Undo => self.undo_redo(true),
            Action::Redo => self.undo_redo(false),
            Action::Copy => self.copy_to_clipboard(),
            Action::Save => self.request_save(ctx),
            Action::SaveAs => self.request_save_as(ctx),
        }
    }

    fn toggle_gallery(&mut self) {
        match self.mode {
            Mode::Viewer => {
                self.gallery.enter(self.folder.index);
                self.mode = Mode::Gallery;
            }
            Mode::Gallery => self.mode = Mode::Viewer,
        }
    }

    /// Zoom y tamaño de la imagen visible: la vista previa mientras llega la completa.
    fn active_view(&mut self) -> Option<(&mut ViewState, (u32, u32))> {
        if self.showing_preview() {
            return self
                .preview
                .as_mut()
                .map(|preview| (&mut preview.view, preview.entry.source_size));
        }
        self.doc.as_mut().map(|doc| {
            let size = doc.editor.size();
            (&mut doc.view, size)
        })
    }

    fn zoom_by(&mut self, factor: f32) {
        let canvas = self.last_canvas;
        if let (Some((view, (w, h))), Some(canvas)) = (self.active_view(), canvas) {
            let size = egui::vec2(w as f32, h as f32);
            view.zoom_about(canvas, size, canvas.center(), factor);
        }
    }

    fn zoom_to(&mut self, scale: f32) {
        let canvas = self.last_canvas;
        if let (Some((view, (w, h))), Some(canvas)) = (self.active_view(), canvas) {
            let size = egui::vec2(w as f32, h as f32);
            view.set_scale_about(canvas, size, canvas.center(), scale);
        }
    }

    fn toggle_zoom_at(&mut self, anchor: Pos2) {
        let canvas = self.last_canvas;
        if let (Some((view, (w, h))), Some(canvas)) = (self.active_view(), canvas) {
            if view.fit {
                view.set_scale_about(canvas, egui::vec2(w as f32, h as f32), anchor, 1.0);
            } else {
                view.fit_to_window();
            }
        }
    }

    fn apply_geo(&mut self, op: GeoOp) {
        if let Some(doc) = &mut self.doc {
            self.tools.finish_text_edit(&mut doc.editor, false);
            doc.editor.apply_geo(op);
            self.tools.refresh_crop(&doc.editor);
            self.tools.select(None, &doc.editor);
        }
    }

    fn apply_crop(&mut self) {
        if let Some(doc) = &mut self.doc {
            if self.tools.apply_crop(&mut doc.editor) {
                doc.view.fit_to_window();
            } else {
                self.toasts.error(strings::CROP_INVALID);
            }
        }
    }

    fn undo_redo(&mut self, undo: bool) {
        if let Some(doc) = &mut self.doc {
            self.tools.finish_text_edit(&mut doc.editor, false);
            let changed = if undo {
                doc.editor.undo()
            } else {
                doc.editor.redo()
            };
            if changed {
                // Una anotación seleccionada puede haber desaparecido con el cambio.
                if self
                    .tools
                    .selected
                    .is_some_and(|id| doc.editor.find(id).is_none())
                {
                    self.tools.select(None, &doc.editor);
                }
                self.tools.refresh_crop(&doc.editor);
            }
        }
    }

    // ------------------------------------------------------------------
    // Fotograma
    // ------------------------------------------------------------------

    fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.force_close && self.is_dirty() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.dialog = Dialog::Unsaved(PendingAction::Close);
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .first()
                .map(|file| file.path().to_path_buf())
        });
        if let Some(path) = dropped {
            self.open_from_user(ctx, path);
        }
    }

    /// Espacio que los avisos dejan libre para no tapar la barra inferior.
    fn toast_bottom_offset(&self, edit_mode: bool) -> f32 {
        if edit_mode {
            44.0
        } else if self.settings.bar_position == crate::bar::BarPosition::Bottom {
            74.0
        } else {
            0.0
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match &self.doc {
            Some(doc) => strings::window_title(&doc.name(), doc.editor.is_dirty()),
            None => branding::APP_NAME.to_owned(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    /// Crea o refresca la textura del documento. Sin textura o tras una edición se construye con
    /// el remuestreador SIMD a tamaño de vista previa; con zoom alto se pide una más nítida a un
    /// hilo de trabajo (la interfaz solo sube los píxeles ya preparados).
    fn ensure_texture(&mut self, ctx: &egui::Context) {
        let max_side = Self::texture_limit(ctx);
        let canvas = self.last_canvas.map(|rect| rect.size());
        let ppp = ctx.pixels_per_point();
        let preview_side = self.loader.preview_side().min(max_side);
        let Some(doc) = &mut self.doc else {
            return;
        };
        let revision = doc.editor.image_revision();
        let (width, height) = doc.editor.size();
        let long = width.max(height);
        if doc.texture.is_none() || doc.texture_revision != revision {
            let mut watch = trace::Stopwatch::start();
            let color = pixels::color_image_from_rgba(
                doc.editor.image(),
                preview_side,
                doc.editor.has_alpha(),
            );
            let build = watch.lap();
            let size = color.resolution();
            let handle = ctx.load_texture("document", color, TextureOptions::LINEAR);
            trace::log(
                "texture-sync",
                &doc.path,
                &format!(
                    "construir {:.1} ms + load_texture {:.1} ms ({}x{})",
                    trace::ms(build),
                    trace::ms(watch.lap()),
                    size[0],
                    size[1]
                ),
            );
            doc.texture_side = size[0].max(size[1]) as u32;
            doc.texture_revision = revision;
            if revision == 0 {
                let entry = TexEntry {
                    handle: handle.clone(),
                    size,
                    source_size: (width, height),
                    has_alpha: doc.editor.has_alpha(),
                };
                self.textures.insert(doc.path.clone(), entry);
            }
            doc.texture = Some(handle);
            self.texture_pending = None;
        }
        let Some(canvas) = canvas else {
            return;
        };
        let scale = doc
            .view
            .scale(canvas, egui::vec2(width as f32, height as f32));
        let displayed = long as f32 * scale * ppp;
        // Al volver a «ajustar», la vista previa (ya en caché) se ve mejor que una textura enorme
        // reducida por la GPU sin mipmaps, y libera la memoria de la nítida.
        if revision == 0
            && doc.texture_side > preview_side
            && displayed <= preview_side as f32
            && let Some(entry) = self.textures.get(&doc.path)
            && entry.long_side() < doc.texture_side
        {
            doc.texture_side = entry.long_side();
            doc.texture = Some(entry.handle);
            return;
        }
        let ceiling = pixels::sharp_texture_side(long, max_side);
        let pending = self
            .texture_pending
            .as_ref()
            .is_some_and(|(path, rev)| *path == doc.path && *rev == revision);
        if !pending && pixels::needs_sharper_texture(doc.texture_side, displayed, ceiling) {
            let image = Arc::clone(doc.editor.image());
            let has_alpha = doc.editor.has_alpha();
            let path = doc.path.clone();
            self.texture_pending = Some((path.clone(), revision));
            self.tasks.spawn(TaskKind::Texture, move || {
                let color = pixels::color_image_from_rgba(&image, ceiling, has_alpha);
                Ok(TaskOutcome::Texture {
                    path,
                    revision,
                    color,
                })
            });
        }
    }

    /// Llega la textura nítida construida en segundo plano: se sube si sigue siendo válida.
    fn on_texture_ready(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        revision: u64,
        color: egui::ColorImage,
    ) {
        if self.texture_pending.as_ref() == Some(&(path.clone(), revision)) {
            self.texture_pending = None;
        }
        let Some(doc) = &mut self.doc else {
            return;
        };
        let side = color.resolution()[0].max(color.resolution()[1]) as u32;
        if doc.path != path || doc.editor.image_revision() != revision || side <= doc.texture_side {
            return;
        }
        let mut watch = trace::Stopwatch::start();
        let size = color.resolution();
        doc.texture = Some(ctx.load_texture("document-sharp", color, TextureOptions::LINEAR));
        doc.texture_side = side;
        trace::log(
            "texture-sharp",
            &path,
            &format!(
                "load_texture {:.1} ms ({}x{})",
                trace::ms(watch.lap()),
                size[0],
                size[1]
            ),
        );
    }

    fn show_central(&mut self, ui: &mut egui::Ui) {
        let dark = self.dark();
        let ctx = ui.ctx().clone();
        let has_content =
            self.doc.is_some() || self.showing_preview() || self.showing_placeholder();
        let has_canvas = self.mode == Mode::Viewer && has_content;
        let fill = if has_canvas {
            theme::canvas_background(dark)
        } else {
            ctx.global_style().visuals.panel_fill
        };
        let margin = match (self.mode, has_canvas, self.in_edit_mode()) {
            // Arriba queda sitio para el título y los botones de ventana flotantes.
            (Mode::Gallery, _, _) => egui::Margin {
                left: 12,
                right: 12,
                top: GALLERY_TOP_MARGIN,
                bottom: 12,
            },
            (_, true, false) => egui::Margin::same(VIEW_MARGIN),
            _ => egui::Margin::ZERO,
        };
        let mut actions = Vec::new();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(fill).inner_margin(margin))
            .show(ui, |ui| match (self.mode, has_content) {
                (Mode::Gallery, _) => self.show_gallery(ui),
                (Mode::Viewer, true) => self.show_viewer(ui, &mut actions),
                (Mode::Viewer, false) => self.show_empty_state(ui, &mut actions),
            });
        for action in actions {
            self.apply_action(&ctx, action);
        }
    }

    fn show_gallery(&mut self, ui: &mut egui::Ui) {
        let dark = self.dark();
        let current = self.folder.index;
        let result = self.gallery.ui(ui, &self.folder.files, current, dark);
        match result {
            GalleryAction::Open(index) => {
                self.mode = Mode::Viewer;
                if index != current || self.doc.is_none() {
                    self.guard_open_index(ui.ctx(), index);
                }
            }
            GalleryAction::Context { index, command } => {
                self.gallery_command(ui.ctx(), index, command);
            }
            GalleryAction::None => {}
        }
    }

    fn guard_open_index(&mut self, ctx: &egui::Context, index: usize) {
        self.guard(ctx, PendingAction::OpenIndex(index));
    }

    /// Pinta la vista previa mientras llega la imagen completa (se puede ver, hacer zoom y navegar).
    fn show_preview_canvas(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let dark = self.dark();
        let fullscreen = self.fullscreen;
        let Some(preview) = &mut self.preview else {
            return;
        };
        let texture = preview.entry.handle.clone();
        let frame = viewer::show_canvas(
            ui,
            &mut preview.view,
            &texture,
            preview.entry.source_size,
            preview.entry.has_alpha,
            dark,
        );
        let zoom_anchor = view_interaction(ui, &frame, &mut preview.view, fullscreen, actions);
        trace::first_paint(&preview.path, "vista previa");
        // Un aviso solo si la completa tarda: de lo contrario parpadearía al navegar.
        let slow = preview.since.elapsed() > SLOW_FULL_LOAD;
        self.last_canvas = Some(frame.canvas_rect);
        if let Some(anchor) = zoom_anchor {
            self.toggle_zoom_at(anchor);
        }
        if slow {
            paint_loading_badge(ui, frame.canvas_rect);
        }
        ui.ctx().request_repaint_after(SLOW_FULL_LOAD);
    }

    /// Miniatura estirada mientras llega la vista previa (el resto de la interfaz sigue viva).
    fn show_placeholder_canvas(&mut self, ui: &mut egui::Ui) {
        let dark = self.dark();
        let Some(holder) = &self.placeholder else {
            return;
        };
        let mut view = ViewState::default();
        let frame = viewer::show_canvas(ui, &mut view, &holder.texture, holder.size, false, dark);
        self.last_canvas = Some(frame.canvas_rect);
        paint_loading_badge(ui, frame.canvas_rect);
    }

    fn show_viewer(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        if self.showing_preview() {
            return self.show_preview_canvas(ui, actions);
        }
        if self.showing_placeholder() {
            return self.show_placeholder_canvas(ui);
        }
        let dark = self.dark();
        self.ensure_texture(ui.ctx());
        let Some(doc) = &mut self.doc else {
            return;
        };
        let Some(texture) = doc.texture.clone() else {
            return;
        };
        trace::first_paint(&doc.path, "imagen completa");
        let size = doc.editor.size();
        let has_alpha = doc.editor.has_alpha();
        let frame = viewer::show_canvas(ui, &mut doc.view, &texture, size, has_alpha, dark);
        self.last_canvas = Some(frame.canvas_rect);

        let painter = ui.painter_at(frame.canvas_rect);
        self.tools
            .paint_scene(&painter, &frame.tf, &doc.editor, dark);
        let zoom_anchor = if self.editing {
            let event = self
                .tools
                .interact(ui, &frame, &mut doc.editor, &mut doc.view);
            self.tools
                .show_text_editor(ui.ctx(), &frame.tf, &mut doc.editor);
            match event {
                CanvasEvent::ToggleZoom(anchor) => Some(anchor),
                _ => None,
            }
        } else {
            painter.rect_stroke(
                frame.canvas_rect,
                egui::CornerRadius::ZERO,
                egui::Stroke::new(1.0, theme::view_border(dark)),
                egui::StrokeKind::Inside,
            );
            view_interaction(ui, &frame, &mut doc.view, self.fullscreen, actions)
        };
        if let Some(anchor) = zoom_anchor {
            self.toggle_zoom_at(anchor);
        }
        if self.loading.is_some() {
            paint_loading_badge(ui, frame.canvas_rect);
        }
    }

    fn show_empty_state(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let loading = self.loading.is_some();
        ui.vertical_centered(|ui| {
            let height = ui.available_height();
            ui.add_space((height * 0.5 - 170.0).max(16.0));
            if let Some(logo) = &self.logo {
                let size = logo.resolution_vec2() * 2.2;
                ui.add(egui::Image::new((logo.id(), size)).corner_radius(14));
            }
            ui.add_space(14.0);
            ui.label(egui::RichText::new(branding::APP_NAME).heading().strong());
            ui.add_space(4.0);
            if loading {
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() / 2.0 - 70.0).max(0.0));
                    ui.spinner();
                    ui.label("Abriendo imagen…");
                });
            } else {
                ui.label(egui::RichText::new(strings::EMPTY_TITLE).size(17.0));
                ui.label(egui::RichText::new(strings::EMPTY_HINT).weak());
                ui.add_space(12.0);
                let selection = ui.visuals().selection;
                let open = egui::Button::new(
                    egui::RichText::new(strings::OPEN_BUTTON).color(selection.stroke.color),
                )
                .fill(selection.bg_fill)
                .min_size(egui::vec2(160.0, 34.0));
                if ui.add(open).clicked() {
                    actions.push(Action::OpenDialog);
                }
            }
        });
    }

    fn show_drop_overlay(&self, ctx: &egui::Context) {
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if !hovering {
            return;
        }
        let screen = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("colibri_drop"),
        ));
        painter.rect_filled(screen, 0.0, Color32::from_black_alpha(160));
        painter.rect_stroke(
            screen.shrink(14.0),
            egui::CornerRadius::same(16),
            egui::Stroke::new(3.0, theme::TEAL_LIGHT),
            egui::StrokeKind::Inside,
        );
        painter.text(
            screen.center(),
            egui::Align2::CENTER_CENTER,
            strings::DROP_HINT,
            egui::FontId::proportional(24.0),
            Color32::WHITE,
        );
    }
}

impl eframe::App for ColibriApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.first_frame_traced {
            self.first_frame_traced = true;
            trace::milestone("primer fotograma (ui)");
            crate::startup::mark_first_frame();
        }
        if trace::enabled()
            && let Some(cpu) = frame.info().cpu_usage
            && cpu > 0.025
        {
            // Incluye la subida a la GPU del fotograma anterior: delata tirones de la interfaz.
            trace::log(
                "slow-frame",
                Path::new("-"),
                &format!("el fotograma anterior tardó {:.1} ms de CPU", cpu * 1000.0),
            );
        }
        self.refresh_preview_side(&ctx);
        self.poll_background(&ctx);
        self.poll_updates(&ctx);
        self.handle_close_request(&ctx);
        self.handle_dropped_files(&ctx);
        self.note_activity(&ctx);
        for action in self.collect_shortcuts(&ctx) {
            self.apply_action(&ctx, action);
        }

        self.sync_window_state(&ctx);
        self.apply_native_shadow(frame);

        let mut actions = Vec::new();
        let edit_mode = self.in_edit_mode();
        if edit_mode {
            self.show_edit_top_bar(ui, &mut actions);
            self.show_edit_bottom_bar(ui, &mut actions);
            self.show_edit_side_panel(ui, &mut actions);
        }
        self.show_central(ui);
        if edit_mode {
            self.chrome_hovered = false;
        } else {
            self.show_window_chrome(&ctx, &mut actions);
            self.show_floating_bar(&ctx, &mut actions);
            self.show_info_chip(&ctx);
        }
        for action in actions {
            self.apply_action(&ctx, action);
        }

        self.show_dialog(&ctx);
        self.show_drop_overlay(&ctx);
        self.show_resize_borders(&ctx);
        let bottom = self.toast_bottom_offset(edit_mode);
        self.toasts.show(&ctx, bottom, self.dark());
        self.update_title(&ctx);
        self.persist_settings(&ctx);
    }
}

/// Selector de «Guardar como» con carpeta y nombre sugeridos; el formato actual va primero.
fn save_dialog(suggested: &Path, current: ExportFormat) -> rfd::FileDialog {
    let mut dialog = rfd::FileDialog::new().set_title("Guardar imagen como");
    if let Some(directory) = suggested.parent() {
        dialog = dialog.set_directory(directory);
    }
    if let Some(name) = suggested.file_name() {
        dialog = dialog.set_file_name(name.to_string_lossy().into_owned());
    }
    let mut formats = vec![current];
    formats.extend(
        ExportFormat::ALL
            .into_iter()
            .filter(|format| *format != current),
    );
    for format in formats {
        dialog = dialog.add_filter(format.label(), format.extensions());
    }
    dialog
}

/// Pone una imagen en el portapapeles del sistema.
fn set_clipboard_image(image: RgbaImage) -> Result<TaskOutcome, AppError> {
    let data = arboard::ImageData {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: std::borrow::Cow::Owned(image.into_raw()),
    };
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.set_image(data))
        .map_err(|error| AppError::Clipboard(error.to_string()))?;
    Ok(TaskOutcome::Copied)
}

/// En modo Vista el ratón primario solo desplaza la imagen; un doble clic alterna ajustar y
/// 100 %. El botón secundario abre el menú contextual y nunca inicia un arrastre.
fn view_interaction(
    ui: &egui::Ui,
    frame: &viewer::CanvasFrame,
    view: &mut ViewState,
    fullscreen: bool,
    actions: &mut Vec<Action>,
) -> Option<Pos2> {
    let response = &frame.response;
    response.context_menu(|ui| {
        if let Some(action) =
            context_menu::show_entries(ui, &context_menu::viewer_entries(fullscreen))
        {
            actions.push(action);
        }
    });
    let panning = response.dragged_by(egui::PointerButton::Primary)
        || response.dragged_by(egui::PointerButton::Middle);
    if panning {
        view.pan_by(
            response.drag_delta(),
            frame.canvas_rect.size(),
            frame.image_size,
        );
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    if response.double_clicked_by(egui::PointerButton::Primary) {
        return response.interact_pointer_pos();
    }
    None
}

fn paint_loading_badge(ui: &mut egui::Ui, canvas: Rect) {
    let rect = Rect::from_min_size(
        canvas.right_top() + egui::vec2(-150.0, 12.0),
        egui::vec2(138.0, 32.0),
    );
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same(16),
        Color32::from_black_alpha(190),
    );
    ui.painter().text(
        rect.center() + egui::vec2(10.0, 0.0),
        egui::Align2::CENTER_CENTER,
        "Cargando…",
        egui::FontId::proportional(14.0),
        Color32::WHITE,
    );
    let spinner_rect = Rect::from_center_size(
        rect.left_center() + egui::vec2(18.0, 0.0),
        egui::Vec2::splat(16.0),
    );
    egui::Spinner::new()
        .color(Color32::WHITE)
        .paint_at(ui, spinner_rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_editing_actions_need_the_full_image() {
        assert!(Action::ToggleEdit.needs_loaded_document());
        assert!(Action::EditGeo(GeoOp::RotateCw).needs_loaded_document());
        assert!(Action::Save.needs_loaded_document());
        assert!(!Action::Next.needs_loaded_document());
        assert!(!Action::ZoomIn.needs_loaded_document());
        assert!(!Action::ToggleGallery.needs_loaded_document());
    }

    #[test]
    fn default_settings_use_dark_theme() {
        assert!(Settings::default().dark);
    }
}
