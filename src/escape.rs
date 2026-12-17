//! Prioridad de la tecla Esc: decide qué cierra o cancela cada pulsación.

/// Estado de la aplicación relevante para Esc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EscContext {
    /// Hay un diálogo o un menú (contextual, ajustes) abierto.
    pub overlay_open: bool,
    /// Modo Edición activo.
    pub editing: bool,
    /// Hay algo que cancelar dentro de la edición (texto, borrador, herramienta, selección).
    pub tool_pending: bool,
    /// Modo galería activo.
    pub gallery: bool,
    pub fullscreen: bool,
}

/// Lo que debe hacer la aplicación con la pulsación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscAction {
    /// Un menú o diálogo se encarga de cerrarse a sí mismo.
    Nothing,
    CancelTool,
    /// Sale de Edición (pregunta antes si hay cambios sin guardar).
    ExitEdit,
    BackToViewer,
    ExitFullscreen,
    CloseWindow,
}

/// Orden: menú/diálogo → Edición → galería → pantalla completa → cerrar la ventana.
pub fn decide(state: EscContext) -> EscAction {
    if state.overlay_open {
        EscAction::Nothing
    } else if state.editing {
        if state.tool_pending {
            EscAction::CancelTool
        } else {
            EscAction::ExitEdit
        }
    } else if state.gallery {
        EscAction::BackToViewer
    } else if state.fullscreen {
        EscAction::ExitFullscreen
    } else {
        EscAction::CloseWindow
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWER: EscContext = EscContext {
        overlay_open: false,
        editing: false,
        tool_pending: false,
        gallery: false,
        fullscreen: false,
    };

    #[test]
    fn viewer_closes_the_window() {
        assert_eq!(decide(VIEWER), EscAction::CloseWindow);
    }

    #[test]
    fn open_menu_or_dialog_wins_over_everything() {
        let state = EscContext {
            overlay_open: true,
            editing: true,
            tool_pending: true,
            gallery: true,
            fullscreen: true,
        };
        assert_eq!(decide(state), EscAction::Nothing);
    }

    #[test]
    fn editing_cancels_the_tool_before_leaving() {
        let state = EscContext {
            editing: true,
            tool_pending: true,
            ..VIEWER
        };
        assert_eq!(decide(state), EscAction::CancelTool);
    }

    #[test]
    fn editing_without_pending_tool_exits_edit_never_the_window() {
        let state = EscContext {
            editing: true,
            ..VIEWER
        };
        assert_eq!(decide(state), EscAction::ExitEdit);
    }

    #[test]
    fn gallery_goes_back_to_the_viewer() {
        let state = EscContext {
            gallery: true,
            ..VIEWER
        };
        assert_eq!(decide(state), EscAction::BackToViewer);
    }

    #[test]
    fn fullscreen_viewer_leaves_fullscreen_first() {
        let state = EscContext {
            fullscreen: true,
            ..VIEWER
        };
        assert_eq!(decide(state), EscAction::ExitFullscreen);
    }
}
