//! Preferencias persistentes en `%APPDATA%\ColibriIMG\settings.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::bar::BarPosition;
use crate::error::{AppError, AppResult};
use crate::export::DEFAULT_JPEG_QUALITY;
use crate::gallery::DEFAULT_THUMB;

const APP_DIR: &str = "ColibriIMG";
const FILE_NAME: &str = "settings.json";

/// Preferencias del usuario. Los campos que falten en el JSON toman su valor por defecto.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dark: bool,
    pub thumb_size: f32,
    pub jpeg_quality: u8,
    pub bar_position: BarPosition,
    pub auto_hide_bar: bool,
    /// Segundos desde la época Unix de la última comprobación de actualizaciones.
    pub last_update_check: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark: true,
            thumb_size: DEFAULT_THUMB,
            jpeg_quality: DEFAULT_JPEG_QUALITY,
            bar_position: BarPosition::Bottom,
            auto_hide_bar: true,
            last_update_check: 0,
        }
    }
}

impl Settings {
    /// Corrige valores fuera de rango que pudieran venir de un archivo editado a mano.
    fn sanitized(mut self) -> Self {
        self.thumb_size = if self.thumb_size.is_finite() {
            self.thumb_size
                .clamp(crate::gallery::MIN_THUMB, crate::gallery::MAX_THUMB)
        } else {
            DEFAULT_THUMB
        };
        self.jpeg_quality = self.jpeg_quality.clamp(1, 100);
        self
    }

    /// Carga los ajustes. Un archivo inexistente no es un error (primer arranque).
    pub fn load(path: &Path) -> AppResult<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(source) => {
                return Err(AppError::Io {
                    path: path.to_path_buf(),
                    source,
                });
            }
        };
        serde_json::from_str::<Self>(&text)
            .map(Self::sanitized)
            .map_err(|error| {
                AppError::Message(format!(
                    "Los ajustes guardados no son válidos ({error}). Se usan los valores por defecto."
                ))
            })
    }

    /// Guarda los ajustes de forma atómica (archivo temporal + renombrado).
    pub fn save(&self, path: &Path) -> AppResult<()> {
        let io_err = |source| AppError::Io {
            path: path.to_path_buf(),
            source,
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(io_err)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|error| {
            AppError::Message(format!("No se pudieron serializar los ajustes: {error}."))
        })?;
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, json).map_err(io_err)?;
        std::fs::rename(&temp, path).map_err(io_err)
    }
}

/// Ruta estándar de los ajustes; `None` si Windows no define `%APPDATA%`.
pub fn default_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|base| PathBuf::from(base).join(APP_DIR).join(FILE_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("colibri-settings-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("crear carpeta temporal");
        dir.join("settings.json")
    }

    #[test]
    fn defaults_are_dark_bottom_autohide() {
        let settings = Settings::default();
        assert!(
            settings.dark && settings.auto_hide_bar && settings.bar_position == BarPosition::Bottom
        );
    }

    #[test]
    fn missing_file_loads_defaults() {
        let path = temp_path("missing").with_file_name("no-existe.json");
        assert_eq!(Settings::load(&path).ok(), Some(Settings::default()));
    }

    #[test]
    fn save_then_load_round_trips_every_field() {
        let path = temp_path("roundtrip");
        let settings = Settings {
            dark: false,
            thumb_size: 120.0,
            jpeg_quality: 70,
            bar_position: BarPosition::Left,
            auto_hide_bar: false,
            last_update_check: 1234567890,
        };
        settings.save(&path).expect("guardar ajustes");
        let loaded = Settings::load(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(loaded.ok(), Some(settings));
    }

    #[test]
    fn save_creates_missing_parent_folders() {
        let path = temp_path("nested")
            .with_file_name("a")
            .join("b")
            .join("settings.json");
        let saved = Settings::default().save(&path);
        let exists = path.exists();
        let _ = std::fs::remove_file(&path);
        assert!(saved.is_ok() && exists);
    }

    #[test]
    fn partial_json_keeps_defaults_for_missing_fields() {
        let path = temp_path("partial");
        std::fs::write(&path, r#"{"bar_position":"top"}"#).expect("escribir json");
        let loaded = Settings::load(&path);
        let _ = std::fs::remove_file(&path);
        let expected = Settings {
            bar_position: BarPosition::Top,
            ..Settings::default()
        };
        assert_eq!(loaded.ok(), Some(expected));
    }

    #[test]
    fn corrupt_json_reports_an_error() {
        let path = temp_path("corrupt");
        std::fs::write(&path, "{ esto no es json").expect("escribir json");
        let loaded = Settings::load(&path);
        let _ = std::fs::remove_file(&path);
        assert!(loaded.is_err());
    }

    #[test]
    fn unknown_position_reports_an_error() {
        let path = temp_path("badposition");
        std::fs::write(&path, r#"{"bar_position":"diagonal"}"#).expect("escribir json");
        let loaded = Settings::load(&path);
        let _ = std::fs::remove_file(&path);
        assert!(loaded.is_err());
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let path = temp_path("range");
        std::fs::write(&path, r#"{"thumb_size":99999.0,"jpeg_quality":0}"#).expect("escribir json");
        let loaded = Settings::load(&path).expect("cargar");
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            (loaded.thumb_size, loaded.jpeg_quality),
            (crate::gallery::MAX_THUMB, 1)
        );
    }

    #[test]
    fn save_leaves_no_temporary_file() {
        let path = temp_path("tmpfile");
        Settings::default().save(&path).expect("guardar");
        let temp = path.with_extension("json.tmp");
        let _ = std::fs::remove_file(&path);
        assert!(!temp.exists());
    }

    #[test]
    fn default_path_ends_with_app_folder_and_file() {
        if let Some(path) = default_path() {
            assert!(path.ends_with(Path::new(APP_DIR).join(FILE_NAME)));
        }
    }
}
