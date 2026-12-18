//! Diagnóstico de arranque: informes en disco, hook de pánico y cuadros de error nativos.
//!
//! En *release* el ejecutable usa `windows_subsystem = "windows"`, así que no hay consola: si la
//! aplicación falla al arrancar en otro equipo, el usuario no ve nada. Aquí se deja constancia en
//! `%LOCALAPPDATA%\ColibriIMG\logs\` y se muestra un cuadro de diálogo de Windows con el motivo.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Variable de entorno que activa el registro de arranque (`startup.log`).
pub const LOG_ENV: &str = "COLIBRI_LOG";
const STATE_DIR: &str = "ColibriIMG";
const LOG_DIR: &str = "logs";
const CRASH_LOG: &str = "crash.log";
const STARTUP_LOG: &str = "startup.log";
const INSTALL_LOG: &str = "install.log";
/// Tamaño a partir del cual un informe se reinicia para que no crezca sin límite.
const MAX_LOG_BYTES: u64 = 512 * 1024;

/// Hay otro motor gráfico por probar: un fallo de arranque no debe mostrar el diálogo todavía.
static FALLBACK_AVAILABLE: AtomicBool = AtomicBool::new(false);
/// Ya se mostró el diálogo de error fatal (evita mostrarlo dos veces).
static DIALOG_SHOWN: AtomicBool = AtomicBool::new(false);

/// Indica si aún quedan motores gráficos de reserva por intentar.
pub fn set_fallback_available(available: bool) {
    FALLBACK_AVAILABLE.store(available, Ordering::SeqCst);
}

/// ¿Está activado el registro de arranque?
pub fn startup_log_enabled() -> bool {
    std::env::var(LOG_ENV).is_ok_and(|value| !value.is_empty() && value != "0")
}

/// Carpeta de informes: `%LOCALAPPDATA%\ColibriIMG\logs`.
pub fn log_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|base| !base.is_empty())
        .map(|base| PathBuf::from(base).join(STATE_DIR).join(LOG_DIR))
}

/// Informe de errores graves.
pub fn crash_log_path() -> Option<PathBuf> {
    log_dir().map(|dir| dir.join(CRASH_LOG))
}

/// Informe de la instalación y la desinstalación.
pub fn install_log_path() -> Option<PathBuf> {
    log_dir().map(|dir| dir.join(INSTALL_LOG))
}

/// Informe de arranque: se escribe SIEMPRE, desde la primera línea de `main`.
pub fn startup_log_path() -> Option<PathBuf> {
    log_dir().map(|dir| dir.join(STARTUP_LOG))
}

/// Últimas `max_lines` líneas de un informe, para incluirlas en el diagnóstico.
pub fn log_tail(path: Option<PathBuf>, max_lines: usize) -> String {
    let Some(path) = path else {
        return "(sin informe)\n".to_owned();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return "(no se pudo leer el informe)\n".to_owned();
    };
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    let mut tail = lines[start..].join("\n");
    tail.push('\n');
    tail
}

/// Fecha y hora UTC con el formato `2026-12-18 09:30:05 UTC`.
pub fn format_utc(unix_seconds: u64) -> String {
    let days = i64::try_from(unix_seconds / 86_400).unwrap_or(0);
    let rest = unix_seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// Días desde 1970-01-01 a (año, mes, día) del calendario gregoriano.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = u32::try_from(day_of_year - (153 * month_index + 2) / 5 + 1).unwrap_or(1);
    let month = u32::try_from(if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    })
    .unwrap_or(1);
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn timestamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    format_utc(seconds)
}

/// Añade una línea con marca de tiempo a `path`, creando la carpeta si hace falta.
pub fn append_line(path: &Path, line: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if std::fs::metadata(path).is_ok_and(|meta| meta.len() > MAX_LOG_BYTES) {
        std::fs::remove_file(path)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    writeln!(file, "[{}] {line}", timestamp())
}

/// Registro de arranque: escribe SIEMPRE las líneas mínimas. Un fallo al escribir se ignora a
/// propósito: el registro nunca debe impedir que la aplicación arranque.
pub fn startup_log(message: &str) {
    if let Some(path) = startup_log_path() {
        let _ = append_line(&path, message);
    }
}

/// Detalle extra de arranque; solo se escribe con `COLIBRI_LOG=1`.
pub fn startup_log_detail(message: &str) {
    if startup_log_enabled() {
        startup_log(message);
    }
}

/// Anota una línea en el informe de instalación (siempre).
pub fn install_log(message: &str) {
    if let Some(path) = install_log_path() {
        let _ = append_line(&path, message);
    }
}

/// Anota un error grave en `crash.log` y devuelve la ruta del informe si se pudo escribir.
pub fn record_crash(context: &str, detail: &str) -> Option<PathBuf> {
    let path = crash_log_path()?;
    let line = format!(
        "{context} (Colibri IMG {}): {}",
        env!("CARGO_PKG_VERSION"),
        detail.replace('\n', " | ")
    );
    append_line(&path, &line).ok().map(|()| path)
}

/// Texto del cuadro de error de arranque, en español y orientado a la acción.
pub fn fatal_message(detail: &str, log: Option<&Path>) -> String {
    let report = log.map_or_else(
        || "No se pudo guardar un informe en disco.".to_owned(),
        |path| format!("Se guardó un informe en:\n{}", path.display()),
    );
    format!(
        "Colibri IMG no pudo iniciarse.\n\nMotivo: {detail}\n\n{report}\n\n\
         Qué puedes probar:\n\
         • Ejecutar ColibriIMG-modo-seguro.cmd (o ColibriIMG.exe --safe) para usar el motor por software.\n\
         • Actualizar el controlador de la tarjeta gráfica y reiniciar Windows.\n\
         • Enviar startup.log y crash.log de %LOCALAPPDATA%\\ColibriIMG\\logs si necesitas ayuda."
    )
}

/// Muestra un cuadro de error nativo y devuelve cuando el usuario lo cierra.
pub fn show_error_box(title: &str, text: &str) {
    if DIALOG_SHOWN.swap(true, Ordering::SeqCst) {
        return;
    }
    message_box(title, text, true);
}

/// Muestra un cuadro informativo (diagnóstico); no se bloquea por el guardia de errores.
pub fn show_info_box(title: &str, text: &str) {
    message_box(title, text, false);
}

#[cfg(windows)]
fn message_box(title: &str, text: &str, error: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW,
    };
    let wide = |value: &str| -> Vec<u16> { value.encode_utf16().chain(Some(0)).collect() };
    let (title, text) = (wide(title), wide(text));
    let icon = if error {
        MB_ICONERROR
    } else {
        MB_ICONINFORMATION
    };
    // SAFETY: ambos búferes terminan en nulo y viven durante la llamada; el propietario es nulo.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | icon | MB_SETFOREGROUND | MB_TOPMOST,
        );
    }
}

#[cfg(not(windows))]
fn message_box(title: &str, text: &str, _error: bool) {
    eprintln!("{title}: {text}");
}

/// Informa de un fallo fatal: lo anota y muestra el cuadro de error.
pub fn report_fatal(context: &str, detail: &str) {
    let log = record_crash(context, detail);
    show_error_box(
        crate::branding::APP_NAME,
        &fatal_message(detail, log.as_deref()),
    );
}

/// Instala el hook de pánico: todo pánico queda en `crash.log` y, si ocurre en el hilo
/// principal sin motores de reserva, se muestra un cuadro de error (la causa más común de
/// «no abre» en otro equipo).
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("sin nombre");
        let message = info.payload_as_str().unwrap_or("pánico sin mensaje");
        let place = info
            .location()
            .map_or_else(String::new, |at| format!(" en {}:{}", at.file(), at.line()));
        let detail = format!("pánico en el hilo «{thread_name}»{place}: {message}");
        let log = record_crash("PANICO", &detail);
        if thread_name == "main" && !FALLBACK_AVAILABLE.load(Ordering::SeqCst) {
            show_error_box(
                crate::branding::APP_NAME,
                &fatal_message(&detail, log.as_deref()),
            );
        }
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_utc_handles_epoch_and_leap_day() {
        assert_eq!(format_utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(format_utc(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(format_utc(951_782_400 + 3661), "2000-02-29 01:01:01 UTC");
    }

    #[test]
    fn fatal_message_mentions_reason_log_and_hint() {
        let text = fatal_message("sin adaptador", Some(Path::new(r"C:\logs\crash.log")));
        assert!(text.contains("no pudo iniciarse"));
        assert!(text.contains("sin adaptador"));
        assert!(text.contains(r"C:\logs\crash.log"));
        assert!(text.contains("--safe"));
        assert!(text.contains("startup.log"));
    }

    #[test]
    fn fatal_message_without_log_says_so() {
        assert!(fatal_message("x", None).contains("No se pudo guardar un informe"));
    }

    #[test]
    fn log_tail_returns_only_the_last_lines() {
        let dir = std::env::temp_dir().join(format!("colibri-tail-{}", std::process::id()));
        let path = dir.join("startup.log");
        append_line(&path, "uno").expect("escribir");
        append_line(&path, "dos").expect("escribir");
        append_line(&path, "tres").expect("escribir");
        let tail = log_tail(Some(path), 2);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(tail.lines().count(), 2);
        assert!(tail.contains("dos"));
        assert!(tail.contains("tres"));
        assert!(!tail.contains("uno"));
    }

    #[test]
    fn log_tail_without_path_says_so() {
        assert!(log_tail(None, 5).contains("sin informe"));
    }

    #[test]
    fn append_line_creates_folders_and_stamps_lines() {
        let dir = std::env::temp_dir().join(format!("colibri-diag-{}", std::process::id()));
        let path = dir.join("nested").join("crash.log");
        append_line(&path, "primera").expect("escribir");
        append_line(&path, "segunda").expect("escribir");
        let text = std::fs::read_to_string(&path).expect("leer");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(text.lines().count(), 2);
        assert!(
            text.lines()
                .all(|line| line.ends_with("UTC] primera") || line.ends_with("UTC] segunda"))
        );
    }
}
