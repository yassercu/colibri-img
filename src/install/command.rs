//! `--install` y `--uninstall` desde la línea de comandos, sin ventana ni diálogos.
//!
//! El ejecutable es de subsistema «windows» (sin consola), así que el resultado se escribe en la
//! consola del proceso padre si la hay y siempre en `%LOCALAPPDATA%\ColibriIMG\logs\install.log`.
//! El código de salida es 0 si todo fue bien y 1 si falló. Desde PowerShell hay que esperar al
//! proceso: `Start-Process -Wait -PassThru .\ColibriIMG.exe --install`.

use std::fs::File;
use std::io::Write;
use std::process::ExitCode;

use super::{InstallContext, InstallError, install, launch, uninstall};
use crate::cli::Command;
use crate::diagnostics;
use crate::shell_integration;

/// Consola del proceso padre (si existe) y registro en disco.
struct Output {
    console: Option<File>,
}

impl Output {
    #[cfg(windows)]
    fn attach() -> Self {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        // SAFETY: llamada FFI sin punteros. No pasa nada si no hay consola que
        // adjuntar o si el proceso ya tiene una.
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
        let console = std::fs::OpenOptions::new().write(true).open("CONOUT$").ok();
        Self { console }
    }

    #[cfg(not(windows))]
    fn attach() -> Self {
        Self { console: None }
    }

    fn say(&mut self, line: &str) {
        diagnostics::install_log(line);
        if let Some(console) = &mut self.console {
            // Si la consola desapareció no hay a quién avisar; el informe en disco ya lo tiene.
            let _ = writeln!(console, "{line}");
        }
    }
}

fn install_steps(output: &mut Output) -> Result<std::path::PathBuf, InstallError> {
    let exe = shell_integration::current_exe()?;
    let context = InstallContext::live()?;
    let report = install(&context, &exe)?;
    output.say(&format!(
        "Colibri IMG {} instalado para tu usuario en: {}",
        env!("CARGO_PKG_VERSION"),
        report.exe.display()
    ));
    for warning in &report.warnings {
        output.say(&format!("Aviso: {warning}"));
    }
    output.say(
        "Para usarlo como visor predeterminado abre Configuración > Aplicaciones > Aplicaciones predeterminadas y elige Colibri IMG.",
    );
    Ok(report.exe)
}

fn uninstall_steps(output: &mut Output) -> Result<(), InstallError> {
    let exe = shell_integration::current_exe()?;
    let context = InstallContext::live()?;
    let report = uninstall(&context, &exe)?;
    output.say(
        "Colibri IMG se desinstaló: acceso directo, entradas de Windows y copia instalada. Tus imágenes y ajustes no se tocaron.",
    );
    for warning in &report.warnings {
        output.say(&format!("Aviso: {warning}"));
    }
    Ok(())
}

/// Ejecuta `--install` o `--uninstall` y devuelve el código de salida del proceso.
pub fn run(command: &Command) -> ExitCode {
    let mut output = Output::attach();
    match command {
        Command::Install(image) => match install_steps(&mut output) {
            Ok(exe) => {
                // `--install <imagen>` abre la copia instalada con esa imagen. El proceso
                // lanzado recibe solo la imagen (no `--install`), así que no entra en bucle.
                if let Some(image) = image
                    && let Err(error) = launch(&exe, Some(image))
                {
                    output.say(&format!(
                        "Instalado, pero no se pudo abrir la imagen con la copia instalada: {error}"
                    ));
                }
                ExitCode::SUCCESS
            }
            Err(error) => fail(&mut output, error),
        },
        Command::Uninstall => match uninstall_steps(&mut output) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => fail(&mut output, error),
        },
        Command::Open(_)
        | Command::Safe(_)
        | Command::Diagnose
        | Command::CheckUpdates
        | Command::Update => ExitCode::SUCCESS,
    }
}

fn fail(output: &mut Output, error: InstallError) -> ExitCode {
    output.say(&format!("Error: {error}"));
    ExitCode::FAILURE
}
