//! Aplicación principal: estado, bucle de fotogramas y ejecución de acciones.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Instant;

use egui::{Color32, Pos2, Rect, TextureHandle, TextureOptions, ThemePreference, ViewportCommand};
use image::RgbaImage;

use crate::branding;
use crate::dialogs::Dialog;
use crate::editor::Editor;
use crate::editor::tools::{CanvasEvent, Tool, ToolState};
use crate::editor::transform::GeoOp;
use crate::error::{AppError, file_label};
use crate::export::{self, ExportFormat, ExportOptions};
use crate::folder::{self, FolderState, SUPPORTED_EXTENSIONS};
use crate::gallery::{Gallery, GalleryAction};
use crate::loader::{ImageLoader, LoadEvent, LoadedImage};
use crate::settings::{self, Settings};
use crate::shell_dialog::ShellDialogState;
use crate::strings;
use crate::tasks::{TaskKind, TaskOutcome, TaskRunner};
use crate::theme;
use crate::toast::Toasts;
use crate::viewer::{self, KEY_ZOOM_STEP, ViewState};

/// Margen entre la imagen y el borde de la ventana en modo Vista.
const VIEW_MARGIN: i8 = 6;

/// Imagen abierta con su estado de edición.
pub struct Document {
    pub path: PathBuf,
    pub editor: Editor,
    pub texture: Option<TextureHandle>,
    pub texture_revision: u64,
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
    pub(crate) logo: Option<TextureHandle>,
    pub(crate) export: ExportOptions,
    file_dialog: Option<Receiver<FileDialogResult>>,
    pub(crate) after_save: Option<PendingAction>,
    force_close: bool,
    pub(crate) saving: bool,
    pub(crate) skip_overwrite_prompt: bool,
    pub(crate) last_canvas: Option<Rect>,
    title: String,
}

impl ColibriApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial: Option<PathBuf>) -> Self {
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
            logo,
            file_dialog: None,
            after_save: None,
            force_close: false,
            saving: false,
            skip_overwrite_prompt: false,
            last_canvas: None,
            title: String::new(),
        };
        if let Some(error) = settings_error {
            app.toasts.error(error.to_string());
        }
        if crate::editor::font::annotation_font().is_none() {
            app.toasts.error(strings::FONT_MISSING);
        }
        if let Some(path) = initial {
            app.open_from_user(ctx, path);
        }
        app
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
        if let Some(cached) = self.loader.cached(&path) {
            self.install_document(cached);
        } else {
            self.loader.request(&path);
        }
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

    fn install_document(&mut self, loaded: Arc<LoadedImage>) {
        self.loading = None;
        let editor = Editor::new(Arc::clone(&loaded.image), loaded.has_alpha);
        self.tools.reset_for_document(&editor);
        self.export.format = ExportFormat::from_path(&loaded.path).unwrap_or(ExportFormat::Png);
        self.doc = Some(Document {
            path: loaded.path.clone(),
            editor,
            texture: None,
            texture_revision: u64::MAX,
            format_label: loaded.format_label.clone(),
            file_size: loaded.file_size,
            view: ViewState::default(),
        });
        self.update_preload();
    }

    fn update_preload(&mut self) {
        let Some(doc) = &self.doc else {
            return;
        };
        let neighbours: Vec<PathBuf> = [self.folder.next_index(), self.folder.prev_index()]
            .into_iter()
            .flatten()
            .filter_map(|index| self.folder.files.get(index).cloned())
            .filter(|path| *path != doc.path)
            .collect();
        let mut keep: Vec<&Path> = neighbours.iter().map(PathBuf::as_path).collect();
        keep.push(doc.path.as_path());
        self.loader.retain_only(&keep);
        for path in &neighbours {
            self.loader.preload(path);
        }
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
                LoadEvent::Loaded(loaded) => {
                    if self.loading.as_ref() == Some(&loaded.path) {
                        self.install_document(loaded);
                    }
                }
                LoadEvent::Failed { path, error } => {
                    if self.loading.as_ref() == Some(&path) {
                        self.loading = None;
                        self.sync_folder_index_with_document();
                        self.toasts.error(error.to_string());
                    }
                }
            }
        }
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
            TaskOutcome::Resized(image) => self.on_resized(image),
            TaskOutcome::FolderScanned { for_path, files } => {
                let current = self
                    .loading
                    .clone()
                    .or_else(|| self.doc.as_ref().map(|doc| doc.path.clone()));
                if current.as_ref() == Some(&for_path) {
                    self.folder = FolderState::new(files, &for_path);
                    self.gallery.clear();
                    self.update_preload();
                }
            }
            TaskOutcome::Failed { kind, error } => {
                match kind {
                    TaskKind::Save => {
                        self.saving = false;
                        self.after_save = None;
                    }
                    TaskKind::Resize => self.dialog = Dialog::None,
                    TaskKind::ScanFolder | TaskKind::Copy => {}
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
        let directory = suggested.parent().map(Path::to_path_buf);
        let file_name = suggested
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let (tx, rx) = mpsc::channel();
        self.file_dialog = Some(rx);
        let ctx = ctx.clone();
        let spawned = thread::Builder::new()
            .name("colibri-save-dialog".to_owned())
            .spawn(move || {
                let mut dialog = rfd::FileDialog::new().set_title("Guardar imagen como");
                if let Some(directory) = directory {
                    dialog = dialog.set_directory(directory);
                }
                if let Some(file_name) = file_name {
                    dialog = dialog.set_file_name(file_name);
                }
                // El formato actual va primero para que sea el filtro por defecto.
                let mut formats = vec![current_format];
                formats.extend(
                    ExportFormat::ALL
                        .into_iter()
                        .filter(|format| *format != current_format),
                );
                for format in formats {
                    dialog = dialog.add_filter(format.label(), format.extensions());
                }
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
                    .add_filter("Imágenes", &SUPPORTED_EXTENSIONS);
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
            let data = arboard::ImageData {
                width: flattened.width() as usize,
                height: flattened.height() as usize,
                bytes: std::borrow::Cow::Owned(flattened.into_raw()),
            };
            arboard::Clipboard::new()
                .and_then(|mut clipboard| clipboard.set_image(data))
                .map_err(|error| AppError::Clipboard(error.to_string()))?;
            Ok(TaskOutcome::Copied)
        });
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
                if let Some(doc) = &mut self.doc {
                    doc.view.fit_to_window();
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
            Action::CancelEdit => self.cancel_edit(ctx),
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

    fn zoom_by(&mut self, factor: f32) {
        let fallback = self.last_canvas;
        if let (Some(doc), Some(canvas)) = (&mut self.doc, fallback) {
            let (w, h) = doc.editor.size();
            let size = egui::vec2(w as f32, h as f32);
            doc.view.zoom_about(canvas, size, canvas.center(), factor);
        }
    }

    fn zoom_to(&mut self, scale: f32) {
        let fallback = self.last_canvas;
        if let (Some(doc), Some(canvas)) = (&mut self.doc, fallback) {
            let (w, h) = doc.editor.size();
            let size = egui::vec2(w as f32, h as f32);
            doc.view
                .set_scale_about(canvas, size, canvas.center(), scale);
        }
    }

    fn toggle_zoom_at(&mut self, anchor: Pos2) {
        let canvas = self.last_canvas;
        if let (Some(doc), Some(canvas)) = (&mut self.doc, canvas) {
            if doc.view.fit {
                let (w, h) = doc.editor.size();
                doc.view
                    .set_scale_about(canvas, egui::vec2(w as f32, h as f32), anchor, 1.0);
            } else {
                doc.view.fit_to_window();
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

    fn cancel_edit(&mut self, ctx: &egui::Context) {
        if let Some(doc) = &mut self.doc
            && self.tools.cancel(&mut doc.editor)
        {
            return;
        }
        if self.mode == Mode::Gallery && self.doc.is_some() {
            self.mode = Mode::Viewer;
        } else if self.in_edit_mode() {
            self.guard(ctx, PendingAction::ExitEdit);
        } else if self.fullscreen {
            self.fullscreen = false;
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

    /// Crea o refresca la textura de la imagen actual.
    fn ensure_texture(doc: &mut Document, ctx: &egui::Context) {
        if doc.texture.is_some() && doc.texture_revision == doc.editor.image_revision() {
            return;
        }
        let max_side = ctx.input(|i| i.max_texture_side).max(512);
        let color = display_image(doc.editor.image(), max_side);
        doc.texture = Some(ctx.load_texture("document", color, TextureOptions::LINEAR));
        doc.texture_revision = doc.editor.image_revision();
    }

    fn show_central(&mut self, ui: &mut egui::Ui) {
        let dark = self.dark();
        let ctx = ui.ctx().clone();
        let has_canvas = self.mode == Mode::Viewer && self.doc.is_some();
        let fill = if has_canvas {
            theme::canvas_background(dark)
        } else {
            ctx.global_style().visuals.panel_fill
        };
        let margin = match (self.mode, has_canvas, self.in_edit_mode()) {
            (Mode::Gallery, _, _) => egui::Margin::same(12),
            (_, true, false) => egui::Margin::same(VIEW_MARGIN),
            _ => egui::Margin::ZERO,
        };
        let mut actions = Vec::new();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(fill).inner_margin(margin))
            .show(ui, |ui| match (self.mode, self.doc.is_some()) {
                (Mode::Gallery, _) => self.show_gallery(ui, &mut actions),
                (Mode::Viewer, true) => self.show_viewer(ui, &mut actions),
                (Mode::Viewer, false) => self.show_empty_state(ui, &mut actions),
            });
        for action in actions {
            self.apply_action(&ctx, action);
        }
    }

    fn show_gallery(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let dark = self.dark();
        let current = self.folder.index;
        let result = self.gallery.ui(ui, &self.folder.files, current, dark);
        if let GalleryAction::Open(index) = result {
            self.mode = Mode::Viewer;
            if index != current || self.doc.is_none() {
                self.guard_open_index(ui.ctx(), index);
            }
        }
        if !ui.egui_wants_keyboard_input()
            && self.dialog.is_none()
            && ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            actions.push(Action::CancelEdit);
        }
    }

    fn guard_open_index(&mut self, ctx: &egui::Context, index: usize) {
        self.guard(ctx, PendingAction::OpenIndex(index));
    }

    fn show_viewer(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let dark = self.dark();
        let Some(doc) = &mut self.doc else {
            return;
        };
        Self::ensure_texture(doc, ui.ctx());
        let Some(texture) = doc.texture.clone() else {
            return;
        };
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
            view_interaction(ui, &frame, &mut doc.view)
        };
        if let Some(anchor) = zoom_anchor {
            self.toggle_zoom_at(anchor);
        }
        if self.loading.is_some() {
            paint_loading_badge(ui, frame.canvas_rect);
        }
        let _ = actions;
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
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_background(&ctx);
        self.handle_close_request(&ctx);
        self.handle_dropped_files(&ctx);
        self.note_activity(&ctx);
        for action in self.collect_shortcuts(&ctx) {
            self.apply_action(&ctx, action);
        }

        let mut actions = Vec::new();
        let edit_mode = self.in_edit_mode();
        if edit_mode {
            self.show_edit_top_bar(ui, &mut actions);
            self.show_edit_bottom_bar(ui, &mut actions);
            self.show_edit_side_panel(ui, &mut actions);
        }
        self.show_central(ui);
        if !edit_mode {
            self.show_floating_bar(&ctx, &mut actions);
            self.show_info_chip(&ctx);
        }
        for action in actions {
            self.apply_action(&ctx, action);
        }

        self.show_dialog(&ctx);
        self.show_drop_overlay(&ctx);
        let bottom = self.toast_bottom_offset(edit_mode);
        self.toasts.show(&ctx, bottom, self.dark());
        self.update_title(&ctx);
        self.persist_settings(&ctx);
    }
}

/// Imagen lista para subir a la GPU, reducida si supera el límite de textura.
fn display_image(image: &RgbaImage, max_side: usize) -> egui::ColorImage {
    let (width, height) = image.dimensions();
    let longest = width.max(height) as usize;
    if longest <= max_side {
        return egui::ColorImage::from_rgba_unmultiplied(
            [width as usize, height as usize],
            image.as_raw(),
        );
    }
    let (new_w, new_h) = crate::loader::scaled_dimension(width, height, max_side as u32);
    let reduced =
        image::imageops::resize(image, new_w, new_h, image::imageops::FilterType::Triangle);
    egui::ColorImage::from_rgba_unmultiplied([new_w as usize, new_h as usize], reduced.as_raw())
}

/// En modo Vista el ratón solo desplaza la imagen; un doble clic alterna ajustar y 100 %.
fn view_interaction(
    ui: &egui::Ui,
    frame: &viewer::CanvasFrame,
    view: &mut ViewState,
) -> Option<Pos2> {
    let response = &frame.response;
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
    use image::Rgba;

    #[test]
    fn display_image_keeps_small_images_untouched() {
        let image = RgbaImage::from_pixel(100, 50, Rgba([1, 2, 3, 255]));
        assert_eq!(display_image(&image, 4096).resolution(), [100, 50]);
    }

    #[test]
    fn display_image_shrinks_images_over_the_texture_limit() {
        let image = RgbaImage::from_pixel(1000, 500, Rgba([1, 2, 3, 255]));
        assert_eq!(display_image(&image, 250).resolution(), [250, 125]);
    }

    #[test]
    fn default_settings_use_dark_theme() {
        assert!(Settings::default().dark);
    }
}
