//! Acceso directo `.lnk` mediante COM (`IShellLinkW` + `IPersistFile`), sin PowerShell.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{Interface, PCWSTR};

/// `RPC_E_CHANGED_MODE`: el hilo ya tenía COM iniciado con otro modelo; se puede seguir usando.
const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;

/// Cadena ancha terminada en nulo, válida para cualquier ruta de Windows (también sin Unicode).
fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn wide_str(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Deshace `CoInitializeEx` al salir del ámbito, solo si esta llamada lo inició.
struct ComGuard(bool);

impl ComGuard {
    fn init() -> Result<Self, String> {
        // SAFETY: llamada FFI sin punteros; se empareja con `CoUninitialize` en `Drop`.
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if result.is_ok() {
            Ok(Self(true))
        } else if result.0 == RPC_E_CHANGED_MODE {
            Ok(Self(false))
        } else {
            Err(format!("no se pudo iniciar COM (0x{:08X})", result.0))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: empareja la llamada correcta a `CoInitializeEx` de `init`.
            unsafe { CoUninitialize() };
        }
    }
}

/// Crea (o reemplaza) `shortcut` apuntando a `target`, con su propio icono y descripción.
pub fn create(shortcut: &Path, target: &Path, description: &str) -> Result<(), String> {
    let _com = ComGuard::init()?;
    let target_wide = wide(target);
    let description_wide = wide_str(description);
    let shortcut_wide = wide(shortcut);
    let work_dir_wide = target.parent().map(wide);
    let describe = |step: &str, error: windows::core::Error| format!("{step}: {error}");

    // SAFETY: COM está iniciado en este hilo; todos los búferes terminan en nulo y viven hasta
    // el final de la función.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| describe("crear el acceso directo", e))?;
        link.SetPath(PCWSTR(target_wide.as_ptr()))
            .map_err(|e| describe("fijar el destino", e))?;
        link.SetDescription(PCWSTR(description_wide.as_ptr()))
            .map_err(|e| describe("fijar la descripción", e))?;
        link.SetIconLocation(PCWSTR(target_wide.as_ptr()), 0)
            .map_err(|e| describe("fijar el icono", e))?;
        if let Some(dir) = &work_dir_wide {
            link.SetWorkingDirectory(PCWSTR(dir.as_ptr()))
                .map_err(|e| describe("fijar la carpeta de trabajo", e))?;
        }
        let file: IPersistFile = link
            .cast()
            .map_err(|e| describe("preparar el guardado", e))?;
        file.Save(PCWSTR(shortcut_wide.as_ptr()), true)
            .map_err(|e| describe("guardar el acceso directo", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_a_lnk_file_for_a_path_with_accents_and_spaces() {
        let dir = std::env::temp_dir()
            .join(format!("colibri-lnk-{}", std::process::id()))
            .join("José Pérez");
        std::fs::create_dir_all(&dir).expect("crear carpeta");
        let target = dir.join("Colibri IMG.exe");
        std::fs::write(&target, b"MZ").expect("crear destino");
        let lnk = dir.join("Colibri IMG.lnk");

        let result = create(&lnk, &target, "Prueba");
        let size = std::fs::metadata(&lnk).map(|meta| meta.len());
        let _ = std::fs::remove_dir_all(dir.parent().expect("padre"));

        assert_eq!(result, Ok(()));
        assert!(size.is_ok_and(|bytes| bytes > 0));
    }
}
