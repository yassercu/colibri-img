//! Menús contextuales (clic derecho): se definen como datos y se dibujan con un único código.

use egui::{Button, Ui};

use crate::app::Action;
use crate::editor::tools::Tool;
use crate::editor::transform::GeoOp;

/// Ancho mínimo de los menús contextuales (puntos).
const MENU_MIN_WIDTH: f32 = 230.0;

#[derive(Debug, Clone, PartialEq)]
pub enum MenuEntry<A> {
    Item {
        label: &'static str,
        shortcut: Option<&'static str>,
        action: A,
    },
    Submenu {
        label: &'static str,
        entries: Vec<MenuEntry<A>>,
    },
    Separator,
}

fn item<A>(label: &'static str, shortcut: Option<&'static str>, action: A) -> MenuEntry<A> {
    MenuEntry::Item {
        label,
        shortcut,
        action,
    }
}

#[cfg(test)]
impl<A: Copy> MenuEntry<A> {
    /// Todas las acciones del menú, incluidas las de los submenús.
    pub fn actions(entries: &[Self]) -> Vec<A> {
        let mut found = Vec::new();
        for entry in entries {
            match entry {
                Self::Item { action, .. } => found.push(*action),
                Self::Submenu { entries, .. } => found.extend(Self::actions(entries)),
                Self::Separator => {}
            }
        }
        found
    }
}

/// Dibuja las entradas y devuelve la elegida (el menú se cierra al elegir).
pub fn show_entries<A: Copy>(ui: &mut Ui, entries: &[MenuEntry<A>]) -> Option<A> {
    ui.set_min_width(MENU_MIN_WIDTH);
    let mut chosen = None;
    for entry in entries {
        match entry {
            MenuEntry::Item {
                label,
                shortcut,
                action,
            } => {
                let mut button = Button::new(*label);
                if let Some(shortcut) = shortcut {
                    button = button.shortcut_text(*shortcut);
                }
                if ui.add(button).clicked() {
                    chosen = Some(*action);
                }
            }
            MenuEntry::Submenu { label, entries } => {
                ui.menu_button(*label, |ui| {
                    if let Some(action) = show_entries(ui, entries) {
                        chosen = Some(action);
                    }
                });
            }
            MenuEntry::Separator => {
                ui.separator();
            }
        }
    }
    if chosen.is_some() {
        ui.close();
    }
    chosen
}

/// Menú del clic derecho sobre la imagen en modo Vista.
pub fn viewer_entries(fullscreen: bool) -> Vec<MenuEntry<Action>> {
    let annotate = Tool::ANNOTATION
        .into_iter()
        .map(|tool| {
            item(
                tool.menu_label(),
                Some(tool.key_hint()),
                Action::EditWith(tool),
            )
        })
        .collect();
    let transform = vec![
        item(
            "Girar 90° a la izquierda",
            None,
            Action::EditGeo(GeoOp::RotateCcw),
        ),
        item(
            "Girar 90° a la derecha",
            Some("Ctrl+R"),
            Action::EditGeo(GeoOp::RotateCw),
        ),
        item(
            "Voltear horizontalmente",
            None,
            Action::EditGeo(GeoOp::FlipHorizontal),
        ),
        item(
            "Voltear verticalmente",
            None,
            Action::EditGeo(GeoOp::FlipVertical),
        ),
    ];
    let mut entries = vec![
        item("Copiar imagen", Some("Ctrl+C"), Action::Copy),
        item(
            "Copiar ruta del archivo",
            Some("Ctrl+Mayús+C"),
            Action::CopyPath,
        ),
        item("Abrir con…", Some("Ctrl+E"), Action::OpenWith),
        item("Mostrar en el Explorador", None, Action::ShowInExplorer),
        MenuEntry::Separator,
        MenuEntry::Submenu {
            label: "Señalizar",
            entries: annotate,
        },
        item("Recortar…", Some("C"), Action::EditWith(Tool::Crop)),
        item("Redimensionar…", None, Action::EditResize),
        MenuEntry::Submenu {
            label: "Girar y voltear",
            entries: transform,
        },
        MenuEntry::Separator,
        item(
            "Guardar como / Convertir formato…",
            Some("Ctrl+Mayús+S"),
            Action::SaveAs,
        ),
        item("Propiedades", None, Action::ShowProperties),
        MenuEntry::Separator,
        item("Galería", Some("G"), Action::ToggleGallery),
        item(
            if fullscreen {
                "Salir de pantalla completa"
            } else {
                "Pantalla completa"
            },
            Some("F11"),
            Action::ToggleFullscreen,
        ),
    ];
    if cfg!(windows) {
        entries.push(item(
            "Integración con Windows…",
            None,
            Action::ToggleShellIntegration,
        ));
    }
    entries
}

/// Orden pedida desde el clic derecho sobre una miniatura de la galería.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThumbCommand {
    Open,
    Copy,
    CopyPath,
    OpenWith,
    ShowInExplorer,
    SaveAs,
    Properties,
}

pub fn gallery_entries() -> Vec<MenuEntry<ThumbCommand>> {
    vec![
        item("Abrir", Some("Enter"), ThumbCommand::Open),
        item("Copiar imagen", None, ThumbCommand::Copy),
        item("Copiar ruta del archivo", None, ThumbCommand::CopyPath),
        item("Abrir con…", None, ThumbCommand::OpenWith),
        item(
            "Mostrar en el Explorador",
            None,
            ThumbCommand::ShowInExplorer,
        ),
        MenuEntry::Separator,
        item("Guardar como…", None, ThumbCommand::SaveAs),
        item("Propiedades", None, ThumbCommand::Properties),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn viewer_actions() -> Vec<Action> {
        MenuEntry::actions(&viewer_entries(false))
    }

    #[test]
    fn viewer_menu_offers_every_annotation_tool() {
        let actions = viewer_actions();
        for tool in Tool::ANNOTATION {
            assert!(actions.contains(&Action::EditWith(tool)), "falta {tool:?}");
        }
    }

    #[test]
    fn viewer_menu_offers_the_quick_actions() {
        let actions = viewer_actions();
        for expected in [
            Action::Copy,
            Action::CopyPath,
            Action::OpenWith,
            Action::ShowInExplorer,
            Action::EditWith(Tool::Crop),
            Action::EditResize,
            Action::SaveAs,
            Action::ShowProperties,
            Action::ToggleGallery,
            Action::ToggleFullscreen,
        ] {
            assert!(actions.contains(&expected), "falta {expected:?}");
        }
    }

    #[test]
    fn viewer_menu_offers_all_rotations_and_flips() {
        let actions = viewer_actions();
        for op in [
            GeoOp::RotateCw,
            GeoOp::RotateCcw,
            GeoOp::FlipHorizontal,
            GeoOp::FlipVertical,
        ] {
            assert!(actions.contains(&Action::EditGeo(op)), "falta {op:?}");
        }
    }

    #[test]
    fn rotating_from_the_menu_swaps_the_dimensions() {
        let image = RgbaImage::from_pixel(4, 2, Rgba([1, 2, 3, 255]));
        let rotated = GeoOp::RotateCw.apply(&image);
        assert_eq!(rotated.dimensions(), (2, 4));
        assert_eq!(GeoOp::FlipHorizontal.apply(&image).dimensions(), (4, 2));
    }

    #[test]
    fn fullscreen_entry_changes_its_label() {
        let label = |fullscreen| {
            viewer_entries(fullscreen)
                .into_iter()
                .find_map(|entry| match entry {
                    MenuEntry::Item {
                        label,
                        action: Action::ToggleFullscreen,
                        ..
                    } => Some(label),
                    _ => None,
                })
        };
        assert_eq!(label(false), Some("Pantalla completa"));
        assert_eq!(label(true), Some("Salir de pantalla completa"));
    }

    #[test]
    fn gallery_menu_offers_the_documented_commands() {
        let commands = MenuEntry::actions(&gallery_entries());
        for expected in [
            ThumbCommand::Open,
            ThumbCommand::Copy,
            ThumbCommand::CopyPath,
            ThumbCommand::ShowInExplorer,
            ThumbCommand::SaveAs,
            ThumbCommand::Properties,
        ] {
            assert!(commands.contains(&expected), "falta {expected:?}");
        }
    }

    #[test]
    fn labels_are_unique_within_a_menu() {
        let mut labels: Vec<&str> = viewer_entries(false)
            .iter()
            .filter_map(|entry| match entry {
                MenuEntry::Item { label, .. } | MenuEntry::Submenu { label, .. } => Some(*label),
                MenuEntry::Separator => None,
            })
            .collect();
        let total = labels.len();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), total);
    }
}
