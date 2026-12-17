//! Navegación por carpeta: filtrado de formatos admitidos y orden natural.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use crate::error::{AppError, AppResult};

/// Extensiones (en minúsculas) que la aplicación sabe abrir.
pub const SUPPORTED_EXTENSIONS: [&str; 9] = [
    "png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff", "ico",
];

/// Indica si la ruta tiene una extensión de imagen admitida (sin distinguir mayúsculas).
pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            SUPPORTED_EXTENSIONS
                .iter()
                .any(|known| known.eq_ignore_ascii_case(ext))
        })
}

/// Comparación natural insensible a mayúsculas: `img2` < `img10`.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    natord::compare_ignore_case(a, b)
}

/// Ordena las rutas por nombre de archivo en orden natural.
pub fn sort_natural(paths: &mut [PathBuf]) {
    paths.sort_by(|a, b| natural_cmp(&name_of(a), &name_of(b)));
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Lista las imágenes admitidas de una carpeta, en orden natural.
pub fn list_images(dir: &Path) -> AppResult<Vec<PathBuf>> {
    let io_err = |source| AppError::Io {
        path: dir.to_path_buf(),
        source,
    };
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(io_err)? {
        let entry = entry.map_err(io_err)?;
        let path = entry.path();
        if is_supported_image(&path) && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            files.push(path);
        }
    }
    sort_natural(&mut files);
    Ok(files)
}

/// Lista de imágenes de la carpeta actual y posición dentro de ella.
#[derive(Debug, Clone, Default)]
pub struct FolderState {
    pub files: Vec<PathBuf>,
    pub index: usize,
}

/// ¿Es `target` una navegación «hacia delante» respecto a `current` (con vuelta al final)?
pub fn is_forward(current: usize, target: usize, len: usize) -> bool {
    len == 0 || (target + len - current) % len <= len / 2
}

/// Índices que conviene precargar alrededor de `index`, primero los de la dirección de avance:
/// los dos siguientes y el anterior (o al revés), sin repetir ni incluir `index`.
pub fn preload_order(index: usize, len: usize, forward: bool) -> Vec<usize> {
    if len < 2 {
        return Vec::new();
    }
    let step = |offset: isize| (index as isize + offset).rem_euclid(len as isize) as usize;
    let candidates = if forward {
        [step(1), step(-1), step(2)]
    } else {
        [step(-1), step(1), step(-2)]
    };
    let mut order: Vec<usize> = Vec::with_capacity(3);
    for candidate in candidates {
        if candidate != index && !order.contains(&candidate) {
            order.push(candidate);
        }
    }
    order
}

impl FolderState {
    /// Construye el estado situando `current` en la lista (se añade si no estaba).
    pub fn new(mut files: Vec<PathBuf>, current: &Path) -> Self {
        let index = match files.iter().position(|path| path == current) {
            Some(index) => index,
            None => {
                files.push(current.to_path_buf());
                sort_natural(&mut files);
                files.iter().position(|path| path == current).unwrap_or(0)
            }
        };
        Self { files, index }
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Índice siguiente, dando la vuelta al llegar al final.
    pub fn next_index(&self) -> Option<usize> {
        (!self.is_empty()).then(|| (self.index + 1) % self.len())
    }

    /// Índice anterior, dando la vuelta al llegar al principio.
    pub fn prev_index(&self) -> Option<usize> {
        (!self.is_empty()).then(|| (self.index + self.len() - 1) % self.len())
    }

    pub fn first_index(&self) -> Option<usize> {
        (!self.is_empty()).then_some(0)
    }

    pub fn last_index(&self) -> Option<usize> {
        self.len().checked_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn natural_order_puts_img2_before_img10() {
        let mut files = paths(&["img10.png", "img2.png", "img1.png"]);
        sort_natural(&mut files);
        assert_eq!(files, paths(&["img1.png", "img2.png", "img10.png"]));
    }

    #[test]
    fn preload_goes_two_ahead_and_one_behind_in_the_travel_direction() {
        assert_eq!(preload_order(5, 10, true), vec![6, 4, 7]);
        assert_eq!(preload_order(5, 10, false), vec![4, 6, 3]);
    }

    #[test]
    fn preload_wraps_around_and_never_repeats_or_includes_the_current() {
        assert_eq!(preload_order(9, 10, true), vec![0, 8, 1]);
        assert_eq!(preload_order(0, 2, true), vec![1]);
        assert_eq!(preload_order(0, 3, true), vec![1, 2]);
        assert!(preload_order(0, 1, true).is_empty());
    }

    #[test]
    fn forward_detection_handles_wrap_around() {
        assert!(is_forward(3, 4, 10));
        assert!(!is_forward(3, 2, 10));
        assert!(is_forward(9, 0, 10));
        assert!(!is_forward(0, 9, 10));
    }

    #[test]
    fn natural_order_ignores_case() {
        assert_eq!(natural_cmp("B.png", "a.png"), Ordering::Greater);
    }

    #[test]
    fn supported_extension_is_case_insensitive() {
        assert!(is_supported_image(Path::new("foto.JPG")));
    }

    #[test]
    fn unsupported_extension_is_rejected() {
        assert!(!is_supported_image(Path::new("notas.txt")));
    }

    #[test]
    fn file_without_extension_is_rejected() {
        assert!(!is_supported_image(Path::new("README")));
    }

    #[test]
    fn folder_state_locates_current_file() {
        let state = FolderState::new(paths(&["a.png", "b.png", "c.png"]), Path::new("b.png"));
        assert_eq!(state.index, 1);
    }

    #[test]
    fn folder_state_adds_missing_current_file() {
        let state = FolderState::new(paths(&["a.png", "c.png"]), Path::new("b.png"));
        assert_eq!(state.files.get(state.index), Some(&PathBuf::from("b.png")));
    }

    #[test]
    fn next_wraps_to_first() {
        let mut state = FolderState::new(paths(&["a.png", "b.png"]), Path::new("b.png"));
        state.index = 1;
        assert_eq!(state.next_index(), Some(0));
    }

    #[test]
    fn prev_wraps_to_last() {
        let state = FolderState::new(paths(&["a.png", "b.png"]), Path::new("a.png"));
        assert_eq!(state.prev_index(), Some(1));
    }

    #[test]
    fn first_and_last_indices_are_the_ends() {
        let state = FolderState::new(paths(&["a.png", "b.png", "c.png"]), Path::new("b.png"));
        assert_eq!(
            (state.first_index(), state.last_index()),
            (Some(0), Some(2))
        );
    }

    #[test]
    fn empty_folder_has_no_navigation() {
        let state = FolderState::default();
        assert_eq!(state.next_index(), None);
    }
}
