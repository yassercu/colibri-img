//! Módulo de actualización automática: consulta GitHub, descarga y aplica actualizaciones.
//!
//! Las operaciones de red (consulta y descarga) se ejecutan en hilos separados para no
//! bloquear la interfaz. La interfaz llama a [`UpdateManager::poll`] en cada fotograma y
//! recibe eventos de resultado sin esperar.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

/// URL de la API de GitHub para obtener la última release.
pub const GITHUB_API_LATEST: &str =
    "https://api.github.com/repos/yassercu/colibri-img/releases/latest";
/// Nombre del asset ejecutable dentro de la release.
const EXE_ASSET_NAME: &str = "ColibriIMG.exe";
/// Nombre del script batch que sustituye el exe al cerrar la aplicación.
const UPDATE_SCRIPT_NAME: &str = "colibri_update.bat";
/// Tiempo máximo de espera de la conexión para la comprobación.
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
/// Tiempo máximo de espera para la descarga.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

/// Respuesta de la API de GitHub para una release.
#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

/// Asset de una release de GitHub.
#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

/// Estado visible de la actualización.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    /// Nunca se ha comprobado.
    NotChecked,
    /// Comprobación en curso.
    Checking,
    /// La aplicación ya está en la última versión.
    UpToDate { current: String },
    /// Hay una versión más nueva disponible.
    Available { current: String, latest: String },
    /// No se pudo comprobar.
    Error(String),
    /// Descarga de la nueva versión en curso.
    Downloading,
    /// Descarga terminada; lista para aplicarse.
    ReadyToApply,
    /// No se pudo descargar.
    DownloadError(String),
}

/// Datos de una actualización disponible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableUpdate {
    pub current: String,
    pub latest: String,
    pub download_url: String,
}

/// Evento que la interfaz recibe al terminar una tarea en segundo plano.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateEvent {
    UpToDate {
        current: String,
    },
    Available {
        current: String,
        latest: String,
        download_url: String,
    },
    CheckFailed(String),
    DownloadReady,
    DownloadFailed(String),
}

/// Resultado interno que envía el hilo al hilo de interfaz.
enum TaskResult {
    Check(UpdateEvent),
    Download(UpdateEvent),
}

/// Gestor de actualizaciones, sin bloqueos.
pub struct UpdateManager {
    pub status: UpdateStatus,
    pub last_check: Option<u64>,
    pub check_interval_seconds: u64,
    pub available: Option<AvailableUpdate>,
    rx: Option<Receiver<TaskResult>>,
}

impl UpdateManager {
    pub fn new() -> Self {
        Self {
            status: UpdateStatus::NotChecked,
            last_check: None,
            check_interval_seconds: 24 * 60 * 60,
            available: None,
            rx: None,
        }
    }

    /// Restaura la marca de la última comprobación (desde los ajustes persistentes).
    pub fn seed_last_check(&mut self, epoch_secs: u64) {
        if epoch_secs > 0 {
            self.last_check = Some(epoch_secs);
        }
    }

    /// ¿Toca comprobar? Primera vez o pasado el intervalo diario.
    pub fn should_check(&self) -> bool {
        match self.last_check {
            Some(last) => now_secs().saturating_sub(last) >= self.check_interval_seconds,
            None => true,
        }
    }

    /// Hay una comprobación o descarga en curso.
    pub fn is_busy(&self) -> bool {
        self.rx.is_some()
            || matches!(
                self.status,
                UpdateStatus::Checking | UpdateStatus::Downloading
            )
    }

    /// Lanza la comprobación en un hilo (no bloquea la interfaz).
    pub fn start_check(&mut self) {
        if self.rx.is_some() {
            return;
        }
        self.status = UpdateStatus::Checking;
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let event = check_latest();
            let _ = tx.send(TaskResult::Check(event));
        });
        self.rx = Some(rx);
    }

    /// Lanza la descarga del ejecutable en un hilo (no bloquea la interfaz).
    pub fn start_download(&mut self, download_url: String) {
        if self.rx.is_some() {
            return;
        }
        self.status = UpdateStatus::Downloading;
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let event = download_exe(&download_url);
            let _ = tx.send(TaskResult::Download(event));
        });
        self.rx = Some(rx);
    }

    /// Recoge el resultado de la tarea en curso sin bloquear. Devuelve `None` si aún no terminó.
    pub fn poll(&mut self) -> Option<UpdateEvent> {
        let result = match self.rx.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                let message = "la tarea se interrumpió inesperadamente".to_owned();
                self.status = UpdateStatus::Error(message.clone());
                self.last_check = Some(now_secs());
                return Some(UpdateEvent::CheckFailed(message));
            }
        };
        self.rx = None;

        let event = match result {
            TaskResult::Check(event) => {
                self.last_check = Some(now_secs());
                match &event {
                    UpdateEvent::UpToDate { current } => {
                        self.status = UpdateStatus::UpToDate {
                            current: current.clone(),
                        };
                        self.available = None;
                    }
                    UpdateEvent::Available {
                        current,
                        latest,
                        download_url,
                    } => {
                        self.status = UpdateStatus::Available {
                            current: current.clone(),
                            latest: latest.clone(),
                        };
                        self.available = Some(AvailableUpdate {
                            current: current.clone(),
                            latest: latest.clone(),
                            download_url: download_url.clone(),
                        });
                    }
                    UpdateEvent::CheckFailed(message) => {
                        self.status = UpdateStatus::Error(message.clone());
                    }
                    UpdateEvent::DownloadReady | UpdateEvent::DownloadFailed(_) => {}
                }
                event
            }
            TaskResult::Download(event) => {
                match &event {
                    UpdateEvent::DownloadReady => {
                        self.status = UpdateStatus::ReadyToApply;
                    }
                    UpdateEvent::DownloadFailed(message) => {
                        self.status = UpdateStatus::DownloadError(message.clone());
                    }
                    _ => {}
                }
                event
            }
        };
        Some(event)
    }

    /// Crea el script batch que sustituye el ejecutable y lo relanza al cerrarse la app.
    pub fn create_update_script() -> Result<PathBuf, String> {
        let exe = std::env::current_exe()
            .map_err(|error| format!("no se pudo obtener la ruta del ejecutable ({error})"))?;
        let dir = exe
            .parent()
            .ok_or_else(|| "no se pudo obtener la carpeta del ejecutable".to_owned())?;
        let name = exe
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| "el nombre del ejecutable no es válido".to_owned())?;
        let script_path = dir.join(UPDATE_SCRIPT_NAME);
        fs::write(&script_path, update_script_content(name))
            .map_err(|error| format!("no se pudo crear el script de actualización ({error})"))?;
        Ok(script_path)
    }

    /// Ejecuta el script de actualización (que reemplazará el exe al cerrarse la app).
    pub fn apply_update(script_path: &Path) -> Result<(), String> {
        let path = script_path
            .to_str()
            .ok_or_else(|| "la ruta del script no es válida".to_owned())?;
        Command::new("cmd")
            .args(["/C", "start", "", path])
            .spawn()
            .map_err(|error| format!("no se pudo iniciar el script de actualización ({error})"))?;
        Ok(())
    }
}

impl Default for UpdateManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Segundos desde la época Unix.
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Ruta donde se guarda el ejecutable descargado (`<exe>.new`).
fn new_exe_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("no se pudo obtener la ruta del ejecutable ({error})"))?;
    Ok(exe.with_extension("exe.new"))
}

/// Consulta la última release de GitHub y clasifica el resultado. Bloqueante: solo desde un hilo.
fn check_latest() -> UpdateEvent {
    let client = match reqwest::blocking::Client::builder()
        .user_agent("ColibriIMG-Updater")
        .timeout(CHECK_TIMEOUT)
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            return UpdateEvent::CheckFailed(format!("no se pudo crear el cliente HTTP ({error})"));
        }
    };
    let response = match client
        .get(GITHUB_API_LATEST)
        .header("Accept", "application/vnd.github+json")
        .send()
    {
        Ok(response) => response,
        Err(error) => {
            return UpdateEvent::CheckFailed(format!("no se pudo conectar con GitHub ({error})"));
        }
    };
    if !response.status().is_success() {
        return UpdateEvent::CheckFailed(format!(
            "GitHub respondió con el código {}",
            response.status().as_u16()
        ));
    }
    let release: GitHubRelease = match response.json() {
        Ok(release) => release,
        Err(error) => {
            return UpdateEvent::CheckFailed(format!("respuesta de GitHub no válida ({error})"));
        }
    };
    let latest = release.tag_name.trim_start_matches('v').to_owned();
    let current = env!("CARGO_PKG_VERSION").to_owned();
    if version_greater(&latest, &current) {
        match release.assets.iter().find(|a| a.name == EXE_ASSET_NAME) {
            Some(asset) => UpdateEvent::Available {
                current,
                latest,
                download_url: asset.browser_download_url.clone(),
            },
            None => UpdateEvent::CheckFailed(format!(
                "la versión v{latest} no incluye el archivo {EXE_ASSET_NAME}"
            )),
        }
    } else {
        UpdateEvent::UpToDate { current }
    }
}

/// Descarga el ejecutable en `<exe>.new`. Bloqueante: solo desde un hilo.
fn download_exe(url: &str) -> UpdateEvent {
    let client = match reqwest::blocking::Client::builder()
        .user_agent("ColibriIMG-Updater")
        .timeout(DOWNLOAD_TIMEOUT)
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            return UpdateEvent::DownloadFailed(format!(
                "no se pudo crear el cliente HTTP ({error})"
            ));
        }
    };
    let mut response = match client.get(url).send() {
        Ok(response) => response,
        Err(error) => {
            return UpdateEvent::DownloadFailed(format!(
                "no se pudo descargar la actualización ({error})"
            ));
        }
    };
    if !response.status().is_success() {
        return UpdateEvent::DownloadFailed(format!(
            "la descarga respondió con el código {}",
            response.status().as_u16()
        ));
    }
    let target = match new_exe_path() {
        Ok(path) => path,
        Err(error) => return UpdateEvent::DownloadFailed(error),
    };
    let mut file = match fs::File::create(&target) {
        Ok(file) => file,
        Err(error) => {
            return UpdateEvent::DownloadFailed(format!(
                "no se pudo crear el archivo temporal ({error})"
            ));
        }
    };
    if let Err(error) = std::io::copy(&mut response, &mut file) {
        let _ = fs::remove_file(&target);
        return UpdateEvent::DownloadFailed(format!("no se pudo escribir la descarga ({error})"));
    }
    drop(file);
    match fs::metadata(&target) {
        Ok(metadata) if metadata.len() > 0 => UpdateEvent::DownloadReady,
        _ => {
            let _ = fs::remove_file(&target);
            UpdateEvent::DownloadFailed("el archivo descargado está vacío".to_owned())
        }
    }
}

/// Compara versiones `major.minor.patch`; verdadero si `a` es más nueva que `b`.
pub fn version_greater(a: &str, b: &str) -> bool {
    let parse = |version: &str| -> Option<(u64, u64, u64)> {
        let mut parts = version.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next().unwrap_or("0").parse().ok()?;
        Some((major, minor, patch))
    };
    match (parse(a), parse(b)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Contenido del script batch que sustituye `exe_name` por su versión `.new` y la relanza.
pub fn update_script_content(exe_name: &str) -> String {
    let new_name = format!("{exe_name}.new");
    let old_name = format!("{exe_name}.old");
    // CRLF y `cd /d "%~dp0"` para que los nombres relativos apunten a la carpeta del exe.
    format!(
        "@echo off\r\n\
         cd /d \"%~dp0\"\r\n\
         :wait\r\n\
         tasklist /FI \"IMAGENAME eq {exe_name}\" 2>nul | find /I \"{exe_name}\" >nul\r\n\
         if \"%ERRORLEVEL%\"==\"0\" (\r\n\
             timeout /t 1 /nobreak >nul\r\n\
             goto :wait\r\n\
         )\r\n\
         ren \"{exe_name}\" \"{old_name}\"\r\n\
         ren \"{new_name}\" \"{exe_name}\"\r\n\
         del \"{old_name}\"\r\n\
         start \"\" \"{exe_name}\"\r\n\
         (goto) 2>nul & del \"%~f0\"\r\n"
    )
}

/// Ruta del archivo donde la línea de comandos deja el resultado de la comprobación.
fn cli_check_file() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    let dir = PathBuf::from(base).join("ColibriIMG").join("logs");
    let _ = fs::create_dir_all(&dir);
    Some(dir.join("update_check.txt"))
}

/// `--check-updates`: comprueba de forma síncrona (para pruebas y consola).
/// Devuelve `(mensaje, éxito)`.
pub fn cli_check_updates() -> (String, bool) {
    let event = check_latest();
    let (message, success) = match &event {
        UpdateEvent::UpToDate { current } => (
            format!("Estás usando la versión más reciente (v{current})."),
            true,
        ),
        UpdateEvent::Available {
            current,
            latest,
            download_url,
        } => (
            format!("Actualización disponible: v{current} → v{latest} ({download_url})"),
            true,
        ),
        UpdateEvent::CheckFailed(reason) => (
            format!("No se pudo comprobar si hay actualizaciones: {reason}"),
            false,
        ),
        _ => ("Resultado inesperado.".to_owned(), false),
    };
    if let Some(path) = cli_check_file() {
        let _ = fs::write(path, &message);
    }
    (message, success)
}

/// `--update`: comprueba, descarga y aplica la actualización (o dice que ya está al día).
/// Devuelve `(mensaje, éxito)`.
pub fn cli_update() -> (String, bool) {
    let event = check_latest();
    match event {
        UpdateEvent::UpToDate { current } => {
            let message = format!("Estás usando la versión más reciente (v{current}).");
            if let Some(path) = cli_check_file() {
                let _ = fs::write(path, &message);
            }
            (message, true)
        }
        UpdateEvent::CheckFailed(reason) => {
            let message = format!("No se pudo comprobar si hay actualizaciones: {reason}");
            if let Some(path) = cli_check_file() {
                let _ = fs::write(path, &message);
            }
            (message, false)
        }
        UpdateEvent::Available {
            current,
            latest,
            download_url,
        } => {
            let prefix = format!("Actualización disponible: v{current} → v{latest}. ");
            match download_exe(&download_url) {
                UpdateEvent::DownloadReady => match UpdateManager::create_update_script() {
                    Ok(script) => match UpdateManager::apply_update(&script) {
                        Ok(()) => {
                            let message =
                                format!("{prefix}Descargada; se aplicará y relanzará al salir.");
                            if let Some(path) = cli_check_file() {
                                let _ = fs::write(path, &message);
                            }
                            (message, true)
                        }
                        Err(error) => (format!("{prefix}{error}"), false),
                    },
                    Err(error) => (format!("{prefix}{error}"), false),
                },
                UpdateEvent::DownloadFailed(reason) => {
                    (format!("{prefix}No se pudo descargar: {reason}"), false)
                }
                _ => (format!("{prefix}Resultado inesperado."), false),
            }
        }
        _ => ("Resultado inesperado.".to_owned(), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_versions_compare_greater() {
        assert!(version_greater("0.8.0", "0.7.0"));
        assert!(version_greater("1.0.0", "0.9.9"));
        assert!(version_greater("0.7.1", "0.7.0"));
        assert!(version_greater("0.10.0", "0.9.0"));
    }

    #[test]
    fn equal_and_older_versions_are_not_greater() {
        assert!(!version_greater("0.7.0", "0.7.0"));
        assert!(!version_greater("0.7.0", "0.8.0"));
        assert!(!version_greater("0.6.9", "0.7.0"));
        assert!(!version_greater("basura", "0.7.0"));
    }

    #[test]
    fn default_manager_checks_on_first_run() {
        let manager = UpdateManager::new();
        assert!(manager.should_check());
        assert!(!manager.is_busy());
    }

    #[test]
    fn seeded_recent_check_skips_daily_check() {
        let mut manager = UpdateManager::new();
        manager.seed_last_check(now_secs());
        assert!(!manager.should_check());
    }

    #[test]
    fn seeded_old_check_triggers_daily_check() {
        let mut manager = UpdateManager::new();
        manager.seed_last_check(now_secs().saturating_sub(2 * 24 * 60 * 60));
        assert!(manager.should_check());
    }

    #[test]
    fn poll_without_task_returns_none() {
        let mut manager = UpdateManager::new();
        assert_eq!(manager.poll(), None);
    }

    #[test]
    fn update_script_replaces_and_relaunches_same_exe_name() {
        let script = update_script_content("ColibriIMG.exe");
        assert!(script.contains("cd /d \"%~dp0\""));
        assert!(script.contains("tasklist /FI \"IMAGENAME eq ColibriIMG.exe\""));
        assert!(script.contains("ren \"ColibriIMG.exe\" \"ColibriIMG.exe.old\""));
        assert!(script.contains("ren \"ColibriIMG.exe.new\" \"ColibriIMG.exe\""));
        assert!(script.contains("start \"\" \"ColibriIMG.exe\""));
    }

    #[test]
    fn update_script_handles_other_exe_names() {
        let script = update_script_content("colibri-img.exe");
        assert!(script.contains("ren \"colibri-img.exe\" \"colibri-img.exe.old\""));
        assert!(script.contains("ren \"colibri-img.exe.new\" \"colibri-img.exe\""));
    }
}
