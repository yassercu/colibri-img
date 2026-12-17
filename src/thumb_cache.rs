//! Caché en disco de miniaturas: `%LOCALAPPDATA%\ColibriIMG\thumbs\<clave>.png`.
//!
//! La clave mezcla ruta, tamaño del archivo, fecha de modificación y lado de la miniatura, de modo
//! que editar o reemplazar la imagen invalida la entrada sola. Una entrada ilegible se borra y se
//! regenera. Un archivo de caché nunca impide abrir una imagen: los errores de escritura solo se
//! anotan en la traza.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder, ImageFormat, RgbaImage};

use crate::loader::THUMB_SIDE;

/// Tamaño total a partir del cual se limpia la caché.
pub const MAX_CACHE_BYTES: u64 = 256 * 1024 * 1024;
/// Tamaño al que se reduce al limpiar.
pub const KEEP_CACHE_BYTES: u64 = 192 * 1024 * 1024;

/// Hash FNV-1a de 64 bits (estable entre versiones, a diferencia de `DefaultHasher`).
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Clave de caché: ruta (sin distinguir mayúsculas, como Windows) + tamaño + mtime + lado.
pub fn cache_key(path: &Path, file_len: u64, mtime_nanos: u128, side: u32) -> u64 {
    let text = format!(
        "{}|{file_len}|{mtime_nanos}|{side}",
        path.to_string_lossy().to_lowercase()
    );
    fnv1a64(text.as_bytes())
}

/// Nombre del archivo de caché para una clave.
pub fn cache_file_name(key: u64) -> String {
    format!("{key:016x}.png")
}

/// Carpeta de la caché, si el sistema define `LOCALAPPDATA`.
pub fn cache_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(|base| PathBuf::from(base).join("ColibriIMG").join("thumbs"))
}

fn mtime_nanos(meta: &fs::Metadata) -> u128 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_nanos())
}

/// Ruta del archivo de caché de `source` dentro de `dir`; `None` si no se puede leer su metadato.
pub fn entry_path(dir: &Path, source: &Path) -> Option<PathBuf> {
    let meta = fs::metadata(source).ok()?;
    let key = cache_key(source, meta.len(), mtime_nanos(&meta), THUMB_SIDE);
    Some(dir.join(cache_file_name(key)))
}

/// Una miniatura válida mide como mucho `THUMB_SIDE` y no está vacía.
fn is_valid_thumb(image: &RgbaImage) -> bool {
    let (width, height) = image.dimensions();
    width > 0 && height > 0 && width.max(height) <= THUMB_SIDE
}

/// Lee la miniatura cacheada; una entrada corrupta se elimina y se trata como ausente.
pub fn read(dir: &Path, source: &Path) -> Option<RgbaImage> {
    let entry = entry_path(dir, source)?;
    let bytes = fs::read(&entry).ok()?;
    match image::load_from_memory_with_format(&bytes, ImageFormat::Png) {
        Ok(decoded) => {
            let rgba = decoded.into_rgba8();
            if is_valid_thumb(&rgba) {
                Some(rgba)
            } else {
                let _ = fs::remove_file(&entry);
                None
            }
        }
        Err(_) => {
            // Corrupta (disco lleno, cierre brusco): se borra y se regenerará.
            let _ = fs::remove_file(&entry);
            None
        }
    }
}

/// Guarda la miniatura (escritura atómica: archivo temporal + renombrado).
pub fn write(dir: &Path, source: &Path, thumb: &RgbaImage) -> io::Result<()> {
    let Some(entry) = entry_path(dir, source) else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no se pudo leer el metadato del archivo original",
        ));
    };
    fs::create_dir_all(dir)?;
    let mut encoded = Vec::new();
    PngEncoder::new_with_quality(&mut encoded, CompressionType::Fast, FilterType::Sub)
        .write_image(
            thumb.as_raw(),
            thumb.width(),
            thumb.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(io::Error::other)?;
    let temp = entry.with_extension(format!("tmp{}", std::process::id()));
    fs::write(&temp, &encoded)?;
    fs::rename(&temp, &entry).inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })
}

/// Archivos que hay que borrar (los más antiguos primero) para bajar de `max_bytes` a `keep_bytes`.
pub fn plan_prune(
    entries: &[(PathBuf, u64, SystemTime)],
    max_bytes: u64,
    keep_bytes: u64,
) -> Vec<PathBuf> {
    let total: u64 = entries.iter().map(|(_, len, _)| *len).sum();
    if total <= max_bytes {
        return Vec::new();
    }
    let mut ordered: Vec<&(PathBuf, u64, SystemTime)> = entries.iter().collect();
    ordered.sort_by_key(|(_, _, modified)| *modified);
    let mut remaining = total;
    let mut doomed = Vec::new();
    for (path, len, _) in ordered {
        if remaining <= keep_bytes {
            break;
        }
        remaining -= len;
        doomed.push(path.clone());
    }
    doomed
}

/// Limpieza sencilla: si la carpeta supera `MAX_CACHE_BYTES`, borra lo más antiguo.
pub fn prune(dir: &Path) {
    let Ok(listing) = fs::read_dir(dir) else {
        return;
    };
    let entries: Vec<(PathBuf, u64, SystemTime)> = listing
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            meta.is_file().then(|| {
                (
                    entry.path(),
                    meta.len(),
                    meta.modified().unwrap_or(UNIX_EPOCH),
                )
            })
        })
        .collect();
    for path in plan_prune(&entries, MAX_CACHE_BYTES, KEEP_CACHE_BYTES) {
        // Si otro proceso ya lo borró, no hay nada más que hacer.
        let _ = fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use std::time::Duration;

    #[test]
    fn fnv_hash_matches_the_reference_vector() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn key_changes_with_every_component() {
        let path = Path::new(r"C:\fotos\a.jpg");
        let base = cache_key(path, 100, 5, 256);
        assert_eq!(base, cache_key(path, 100, 5, 256));
        assert_ne!(base, cache_key(path, 101, 5, 256));
        assert_ne!(base, cache_key(path, 100, 6, 256));
        assert_ne!(base, cache_key(path, 100, 5, 128));
        assert_ne!(base, cache_key(Path::new(r"C:\fotos\b.jpg"), 100, 5, 256));
    }

    #[test]
    fn key_ignores_the_case_of_the_path() {
        let lower = cache_key(Path::new(r"c:\fotos\a.jpg"), 1, 1, 256);
        let upper = cache_key(Path::new(r"C:\Fotos\A.JPG"), 1, 1, 256);
        assert_eq!(lower, upper);
    }

    #[test]
    fn file_name_is_fixed_width_hex() {
        assert_eq!(cache_file_name(0xAB), "00000000000000ab.png");
    }

    #[test]
    fn prune_plan_removes_the_oldest_until_under_the_target() {
        let at = |secs| UNIX_EPOCH + Duration::from_secs(secs);
        let entries = vec![
            (PathBuf::from("new"), 40, at(30)),
            (PathBuf::from("old"), 40, at(10)),
            (PathBuf::from("mid"), 40, at(20)),
        ];
        assert_eq!(
            plan_prune(&entries, 100, 70),
            vec![PathBuf::from("old"), PathBuf::from("mid")]
        );
        assert!(plan_prune(&entries, 200, 100).is_empty());
    }

    #[test]
    fn write_then_read_round_trips_and_corruption_is_discarded() {
        let root = std::env::temp_dir().join(format!("colibri-thumbs-{}", std::process::id()));
        let source = root.join("origen.png");
        fs::create_dir_all(&root).expect("crear carpeta");
        fs::write(&source, b"contenido").expect("crear origen");
        let dir = root.join("cache");
        let thumb = RgbaImage::from_pixel(8, 4, Rgba([10, 20, 30, 255]));
        write(&dir, &source, &thumb).expect("escribir miniatura");
        assert_eq!(read(&dir, &source), Some(thumb));
        let entry = entry_path(&dir, &source).expect("ruta de caché");
        fs::write(&entry, b"corrupto").expect("corromper");
        assert_eq!(read(&dir, &source), None);
        assert!(!entry.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn modifying_the_source_changes_the_entry() {
        let root = std::env::temp_dir().join(format!("colibri-thumbkey-{}", std::process::id()));
        fs::create_dir_all(&root).expect("crear carpeta");
        let source = root.join("a.png");
        fs::write(&source, b"uno").expect("crear");
        let before = entry_path(&root, &source);
        fs::write(&source, b"dos bytes mas").expect("reescribir");
        let after = entry_path(&root, &source);
        let _ = fs::remove_dir_all(&root);
        assert_ne!(before, after);
    }
}
