//! Textos de la interfaz (español) y formateadores. Un solo lugar para traducir o ajustar el tono.

pub const EMPTY_TITLE: &str = "Arrastra una imagen o pulsa Ctrl+O";
pub const EMPTY_HINT: &str =
    "Formatos: PNG, JPG, WebP, GIF, TIFF, SVG, PSD, RAW, AVIF, HEIC, JXL y muchos más";
pub const OPEN_BUTTON: &str = "Abrir imagen…";
pub const DROP_HINT: &str = "Suelta la imagen para abrirla";

pub const TIP_PREV: &str = "Imagen anterior (←)";
pub const TIP_NEXT: &str = "Imagen siguiente (→)";
pub const TIP_GALLERY_ON: &str = "Ver galería de la carpeta (G)";
pub const TIP_GALLERY_OFF: &str = "Volver al visor (G)";
pub const TIP_FIT: &str = "Ajustar a la ventana (0)";
pub const TIP_ACTUAL: &str = "Tamaño real, 100 % (1)";
pub const TIP_SETTINGS: &str = "Ajustes de la barra y de la aplicación";
pub const TIP_EDIT: &str = "Editar la imagen (E)";
pub const TIP_EXIT_EDIT: &str = "Salir de la edición y volver a la vista (Esc)";
pub const TIP_GRIP: &str = "Arrastra hasta un borde para mover la barra";
pub const TIP_TOGGLE_PANEL: &str = "Mostrar u ocultar el panel de propiedades";
pub const TIP_ROTATE_LEFT: &str = "Girar 90° a la izquierda (Ctrl+←)";
pub const TIP_ROTATE_RIGHT: &str = "Girar 90° a la derecha (Ctrl+→)";
pub const TIP_FLIP_H: &str = "Voltear horizontalmente (Mayús+H)";
pub const TIP_FLIP_V: &str = "Voltear verticalmente (Mayús+V)";
pub const TIP_RESIZE: &str = "Redimensionar… (Ctrl+R)";
pub const TIP_UNDO: &str = "Deshacer (Ctrl+Z)";
pub const TIP_REDO: &str = "Rehacer (Ctrl+Y)";
pub const TIP_COPY: &str = "Copiar al portapapeles con anotaciones (Ctrl+C)";
pub const TIP_SAVE: &str = "Guardar (Ctrl+S)";
pub const TIP_SAVE_AS: &str = "Guardar como… (Ctrl+Mayús+S)";
pub const TIP_DELETE: &str = "Eliminar la anotación seleccionada (Supr)";

pub const BARS_HIDDEN: &str = "Barra oculta. Pulsa H para mostrarla.";
pub const NOTHING_TO_SAVE: &str = "No hay cambios que guardar.";
pub const COPIED: &str = "Imagen copiada al portapapeles.";
pub const PATH_COPIED: &str = "Ruta del archivo copiada.";
pub const NOT_A_FILE: &str = "Arrastra un archivo de imagen, no una carpeta.";
pub const UNSUPPORTED_FILE: &str = "Ese archivo no es una imagen compatible. Pulsa F1 o consulta el README para ver los formatos admitidos.";
pub const CROP_INVALID: &str =
    "La selección de recorte es demasiado pequeña. Amplíala e inténtalo de nuevo.";
pub const NO_IMAGE_TO_EDIT: &str = "Abre una imagen para poder editarla.";
pub const STILL_LOADING: &str =
    "Terminando de cargar la imagen completa: inténtalo de nuevo en un momento.";
pub const FONT_MISSING: &str =
    "No se encontró la fuente de las anotaciones de texto; el texto no se exportará.";

pub fn counter(position: usize, total: usize) -> String {
    format!("{}/{}", position + 1, total)
}

pub fn window_title(name: &str, dirty: bool) -> String {
    if dirty {
        format!("● {name} — Colibri IMG")
    } else {
        format!("{name} — Colibri IMG")
    }
}

pub fn saved(name: &str, bytes: u64) -> String {
    format!("Guardado «{name}» ({}).", format_bytes(bytes))
}

pub fn dimensions(width: u32, height: u32) -> String {
    format!("{width} × {height} px")
}

/// Tamaño legible con coma decimal: `1,5 MB`.
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    let text = if value >= GB {
        format!("{:.2} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.0} KB", value / KB)
    } else {
        return format!("{bytes} B");
    };
    text.replace('.', ",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_sizes_are_shown_in_bytes() {
        assert_eq!(format_bytes(512), "512 B");
    }

    #[test]
    fn kilobytes_have_no_decimals() {
        assert_eq!(format_bytes(2048), "2 KB");
    }

    #[test]
    fn megabytes_use_decimal_comma() {
        assert_eq!(format_bytes(1_572_864), "1,5 MB");
    }

    #[test]
    fn counter_is_one_based() {
        assert_eq!(counter(2, 42), "3/42");
    }

    #[test]
    fn title_marks_unsaved_changes() {
        assert!(window_title("a.png", true).starts_with('●'));
    }

    #[test]
    fn dimensions_format() {
        assert_eq!(dimensions(800, 600), "800 × 600 px");
    }
}
