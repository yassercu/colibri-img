//! Tareas de fondo puntuales: guardar, copiar, redimensionar, convertir y listar carpetas.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use image::RgbaImage;

use crate::error::AppError;
use crate::export::ExportFormat;

/// Qué estaba haciendo una tarea (para decidir cómo reaccionar a un fallo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    Save,
    Copy,
    Resize,
    ScanFolder,
    Convert,
    /// Textura nítida o refrescada tras una edición.
    Texture,
}

pub enum TaskOutcome {
    Saved {
        path: PathBuf,
        version: u64,
        bytes: u64,
        format: ExportFormat,
    },
    Copied,
    /// Archivo convertido a otro formato sin abrirlo en el visor.
    /// `None` si el usuario cerró el selector de archivos sin elegir destino.
    Converted(Option<(PathBuf, u64)>),
    Resized(RgbaImage),
    /// Textura lista para subir a la GPU, construida fuera del hilo de la interfaz.
    Texture {
        path: PathBuf,
        revision: u64,
        color: egui::ColorImage,
    },
    FolderScanned {
        for_path: PathBuf,
        files: Vec<PathBuf>,
    },
    Failed {
        kind: TaskKind,
        error: AppError,
    },
}

/// Ejecuta trabajos en hilos y entrega los resultados por un canal.
pub struct TaskRunner {
    tx: Sender<TaskOutcome>,
    rx: Receiver<TaskOutcome>,
    ctx: egui::Context,
    running: usize,
}

impl TaskRunner {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            ctx: ctx.clone(),
            running: 0,
        }
    }

    pub fn spawn<F>(&mut self, kind: TaskKind, job: F)
    where
        F: FnOnce() -> Result<TaskOutcome, AppError> + Send + 'static,
    {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        self.running += 1;
        let spawned = thread::Builder::new()
            .name("colibri-task".to_owned())
            .spawn({
                let tx = tx.clone();
                let ctx = ctx.clone();
                move || {
                    let outcome = job().unwrap_or_else(|error| TaskOutcome::Failed { kind, error });
                    // Si la ventana ya se cerró, nadie escucha: no hay nada que informar.
                    let _ = tx.send(outcome);
                    ctx.request_repaint();
                }
            });
        if let Err(error) = spawned {
            self.running -= 1;
            let _ = tx.send(TaskOutcome::Failed {
                kind,
                error: AppError::Message(format!(
                    "No se pudo iniciar la tarea en segundo plano: {error}"
                )),
            });
            ctx.request_repaint();
        }
    }

    /// Recoge los resultados disponibles.
    pub fn poll(&mut self) -> Vec<TaskOutcome> {
        let outcomes: Vec<TaskOutcome> = self.rx.try_iter().collect();
        self.running = self.running.saturating_sub(outcomes.len());
        outcomes
    }
}
