//! Tiempos de carga opcionales: se activan con la variable de entorno `COLIBRI_TRACE=1`.
//!
//! Cada etapa escribe una línea en `stderr` con los milisegundos que tardó. Con la variable
//! desactivada el coste es una comprobación de un `bool` almacenado en una `OnceLock`.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::error::file_label;

fn flag() -> &'static bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    ENABLED.get_or_init(|| {
        std::env::var("COLIBRI_TRACE").is_ok_and(|value| !value.is_empty() && value != "0")
    })
}

/// ¿Está activada la traza de tiempos?
pub fn enabled() -> bool {
    *flag()
}

/// Milisegundos con decimales, para mostrar.
pub fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

/// Escribe una línea de traza si está activada.
pub fn log(stage: &str, path: &Path, detail: &str) {
    if enabled() {
        eprintln!("[colibri] {stage:<12} {:<28} {detail}", file_label(path));
    }
}

/// Cronómetro de una etapa: `lap` devuelve lo transcurrido desde la marca anterior.
pub struct Stopwatch {
    last: Instant,
}

impl Stopwatch {
    pub fn start() -> Self {
        Self {
            last: Instant::now(),
        }
    }

    pub fn lap(&mut self) -> Duration {
        let now = Instant::now();
        let elapsed = now - self.last;
        self.last = now;
        elapsed
    }
}

/// Apertura en curso: permite medir «petición → primer fotograma con imagen».
static OPENING: Mutex<Option<(PathBuf, Instant)>> = Mutex::new(None);

/// Marca el inicio de la apertura de `path`.
pub fn mark_open(path: &Path) {
    if !enabled() {
        return;
    }
    if let Ok(mut slot) = OPENING.lock() {
        *slot = Some((path.to_path_buf(), Instant::now()));
    }
}

/// Instante de arranque del proceso (se fija la primera vez que se consulta).
fn process_start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// Fija el instante de arranque; se llama lo antes posible desde `main`.
pub fn init() {
    let _ = process_start();
}

/// Marca un hito del arranque con los ms transcurridos desde el inicio del proceso.
pub fn milestone(name: &str) {
    if enabled() {
        eprintln!(
            "[colibri] hito         {name:<28} {:.1} ms desde el arranque",
            ms(process_start().elapsed())
        );
    }
}

/// Se llama al pintar una imagen: la primera vez tras `mark_open` imprime el total.
pub fn first_paint(path: &Path, what: &str) {
    if !enabled() {
        return;
    }
    let Ok(mut slot) = OPENING.lock() else {
        return;
    };
    if let Some((opening, started)) = slot.as_ref()
        && opening == path
    {
        log(
            "first-paint",
            path,
            &format!(
                "{what} tras {:.1} ms desde la petición",
                ms(started.elapsed())
            ),
        );
        *slot = None;
    }
}
