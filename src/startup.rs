//! Arranque robusto: registro inmediato, watchdog del primer frame y modo diagnóstico.
//!
//! En un equipo con un controlador gráfico defectuoso, `eframe::run_native` puede quedarse
//! colgado antes de crear la ventana (sin devolver `Err` ni lanzar un pánico). El watchdog
//! detecta esa situación y relanza el ejecutable con el siguiente motor de la cadena.
//!
//! El registro `startup.log` se escribe SIEMPRE, desde la primera línea de `main`, para poder
//! distinguir un cuelgue de un bloqueo de Windows/antivirus antes de que `main` llegue a correr.

use std::ffi::OsString;
use std::process;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU8, Ordering};
use std::thread;
use std::time::Duration;

use crate::diagnostics;
use crate::renderer::{self, RendererKind};

/// Tiempo máximo sin primer frame antes de considerar el arranque colgado.
pub const WATCHDOG_TIMEOUT: Duration = Duration::from_secs(12);

/// Variable de prueba/soporte: acorta el tiempo de espera para simular un cuelgue.
const TEST_HANG_ENV: &str = "COLIBRI_TEST_HANG";

fn watchdog_timeout() -> Duration {
    if std::env::var(TEST_HANG_ENV).is_ok_and(|value| !value.is_empty() && value != "0") {
        Duration::from_millis(250)
    } else {
        WATCHDOG_TIMEOUT
    }
}

const ARMED: u8 = 0;
const DISARMED: u8 = 1;
const FIRED: u8 = 2;

/// Estado del vigilante: armado, desarmado (primer frame o salida) o ya disparado.
static WATCHDOG_STATE: AtomicU8 = AtomicU8::new(DISARMED);

/// Acción decidida por el watchdog al agotarse el tiempo de espera.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchdogAction {
    /// Quedan motores de reserva: relanzar con la cadena indicada.
    Relaunch(Vec<RendererKind>),
    /// No queda ningún motor: informar al usuario y terminar.
    Fatal(String),
}

/// Decide qué hacer cuando el primer frame no llegó a tiempo (puro, testeable).
pub fn decide(fallbacks: &[RendererKind]) -> WatchdogAction {
    if fallbacks.is_empty() {
        WatchdogAction::Fatal("no apareció la primera ventana antes del tiempo límite".to_owned())
    } else {
        WatchdogAction::Relaunch(fallbacks.to_vec())
    }
}

/// Intenta reclamar el disparo: solo quien gana el `compare_exchange` actúa.
fn claim(state: &AtomicU8) -> bool {
    state
        .compare_exchange(ARMED, FIRED, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

/// Cadena que queda tras probar el motor actual (se acorta en cada salto, evita bucles).
pub fn remaining_chain(chain: &[RendererKind]) -> &[RendererKind] {
    chain.split_first().map_or(&[], |(_, rest)| rest)
}

/// Argumentos que se pasan al proceso hijo: los originales, sin tocar.
pub fn child_args(args: &[OsString]) -> Vec<OsString> {
    args.to_vec()
}

/// Arma el watchdog al empezar `run_gui`.
pub fn arm_watchdog() {
    WATCHDOG_STATE.store(ARMED, Ordering::SeqCst);
}

/// Desarma solo si sigue armado; nunca sobrescribe un disparo ya reclamado.
fn disarm(state: &AtomicU8) {
    let _ = state.compare_exchange(ARMED, DISARMED, Ordering::SeqCst, Ordering::SeqCst);
}

/// Cancela el watchdog: la aplicación salió de `run_native` (con o sin error).
pub fn disarm_watchdog() {
    disarm(&WATCHDOG_STATE);
}

/// Marca el primer frame pintado y cancela el watchdog.
pub fn mark_first_frame() {
    diagnostics::startup_log("primer frame pintado");
    disarm(&WATCHDOG_STATE);
}

/// Arranca el hilo vigilante. `args` incluye la imagen inicial y el resto de argumentos.
pub fn spawn_watchdog(kind: RendererKind, fallbacks: &[RendererKind], args: &[OsString]) {
    let fallbacks = fallbacks.to_vec();
    let args = child_args(args);
    thread::Builder::new()
        .name("colibri-watchdog".to_owned())
        .spawn(move || {
            thread::sleep(watchdog_timeout());
            if !claim(&WATCHDOG_STATE) {
                return;
            }
            match decide(&fallbacks) {
                WatchdogAction::Relaunch(chain) => {
                    diagnostics::startup_log(&format!(
                        "cuelgue detectado antes del primer frame con motor {}: se relanza con [{}]",
                        kind.id(),
                        renderer::chain_to_env(&chain)
                    ));
                    if let Err(error) = spawn_replacement(&chain, &args) {
                        let reason = format!("no se pudo relanzar con otro motor: {error}");
                        let log = diagnostics::record_crash("Cuelgue de arranque", &reason);
                        diagnostics::show_error_box(
                            crate::branding::APP_NAME,
                            &diagnostics::fatal_message(&reason, log.as_deref()),
                        );
                        process::exit(1);
                    }
                    process::exit(0);
                }
                WatchdogAction::Fatal(reason) => {
                    diagnostics::startup_log(&format!(
                        "cuelgue detectado antes del primer frame con motor {}: {reason}",
                        kind.id()
                    ));
                    let log = diagnostics::record_crash("Cuelgue de arranque", &reason);
                    diagnostics::show_error_box(
                        crate::branding::APP_NAME,
                        &diagnostics::fatal_message(&reason, log.as_deref()),
                    );
                    process::exit(1);
                }
            }
        })
        .ok();
}

/// Prepara un hijo con el exe actual, los mismos argumentos y la cadena de motores restante.
fn command_with(
    chain: &[RendererKind],
    args: &[OsString],
) -> std::io::Result<std::process::Command> {
    let mut command = std::process::Command::new(std::env::current_exe()?);
    command.args(child_args(args));
    command.env(renderer::RENDERER_ENV, renderer::chain_to_env(chain));
    Ok(command)
}

/// Lanza el reemplazo sin esperar: el proceso actual termina justo después.
pub fn spawn_replacement(chain: &[RendererKind], args: &[OsString]) -> std::io::Result<()> {
    command_with(chain, args)?.spawn()?;
    Ok(())
}

/// Relanza y espera (camino de error, no de cuelgue).
pub fn relaunch_with_chain(chain: &[RendererKind], args: &[OsString]) -> std::io::Result<ExitCode> {
    let status = command_with(chain, args)?.status()?;
    Ok(ExitCode::from(
        status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .unwrap_or(1),
    ))
}

/// Etiqueta legible de la arquitectura compilada.
pub fn arch_label() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "ARM64",
        "x86" => "x86",
        other => other,
    }
}

#[cfg(windows)]
fn registry_string(key: &winreg::RegKey, name: &str) -> String {
    key.get_value(name).unwrap_or_default()
}

/// Edición, versión y build de Windows leídos del registro (o un texto genérico si falla).
#[cfg(windows)]
pub fn os_info() -> String {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;

    let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
    else {
        return "Windows (build desconocida)".to_owned();
    };
    let product = registry_string(&key, "ProductName");
    let version = registry_string(&key, "DisplayVersion");
    let build = registry_string(&key, "CurrentBuild");
    let mut parts = vec![product];
    if !version.is_empty() {
        parts.push(version);
    }
    if !build.is_empty() {
        parts.push(format!("build {build}"));
    }
    parts.join(" ")
}

#[cfg(not(windows))]
pub fn os_info() -> String {
    "Windows (no disponible en esta compilación)".to_owned()
}

/// Primera línea del registro: se llama antes que cualquier otra cosa en `main`.
pub fn log_entry(args: &[OsString]) {
    let args_text = args
        .iter()
        .map(|arg| arg.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ");
    diagnostics::startup_log(&format!(
        "arranque v{} {} | {} | args: [{}]",
        env!("CARGO_PKG_VERSION"),
        arch_label(),
        os_info(),
        args_text
    ));
}

/// `--diagnostico`: guarda un informe y lo resume en un cuadro de diálogo.
pub fn diagnose() -> ExitCode {
    let env = std::env::var(renderer::RENDERER_ENV).ok();
    let saved = renderer::load_saved();
    let chain = renderer::startup_chain(env.as_deref(), saved);
    let mut report = String::new();
    report.push_str(&format!("Colibri IMG v{}\n", env!("CARGO_PKG_VERSION")));
    report.push_str(&format!("Sistema: {} {}\n", os_info(), arch_label()));
    report.push_str(&format!(
        "Motores a probar: {}\n",
        renderer::chain_to_env(&chain)
    ));
    report.push_str(&format!(
        "Motor recordado: {}\n",
        saved.map_or_else(|| "ninguno".to_owned(), |kind| kind.id().to_owned())
    ));
    report.push_str(&format!(
        "COLIBRI_RENDERER: {}\n",
        env.unwrap_or_else(|| "(no definido)".to_owned())
    ));
    report.push_str("\n--- startup.log (últimas 40 líneas) ---\n");
    report.push_str(&diagnostics::log_tail(diagnostics::startup_log_path(), 40));
    report.push_str("\n--- crash.log (últimas 20 líneas) ---\n");
    report.push_str(&diagnostics::log_tail(diagnostics::crash_log_path(), 20));

    let path = diagnostics::log_dir().map(|dir| dir.join("diagnostico.txt"));
    if let Some(path) = &path {
        let _ = std::fs::write(path, &report);
    }
    let saved_at = path.as_ref().map_or_else(
        || "No se pudo guardar el informe en disco.".to_owned(),
        |path| format!("Informe guardado en:\n{}", path.display()),
    );
    diagnostics::show_info_box(
        crate::branding::APP_NAME,
        &format!(
            "Diagnóstico de Colibri IMG\n\n{saved_at}\n\n\
             Sistema: {} {}\nMotores: {}\n\n\
             Si no abre, ejecuta ColibriIMG-modo-seguro.cmd y envía el informe.",
            os_info(),
            arch_label(),
            renderer::chain_to_env(&chain)
        ),
    );
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decide_relaunches_when_there_are_fallbacks() {
        assert_eq!(
            decide(&[RendererKind::Glow, RendererKind::WgpuSoftware]),
            WatchdogAction::Relaunch(vec![RendererKind::Glow, RendererKind::WgpuSoftware])
        );
    }

    #[test]
    fn decide_is_fatal_when_the_chain_is_exhausted() {
        match decide(&[]) {
            WatchdogAction::Fatal(reason) => assert!(reason.contains("primera ventana")),
            other => panic!("esperaba Fatal, obtuvo {other:?}"),
        }
    }

    #[test]
    fn claim_only_succeeds_once_while_armed() {
        let state = AtomicU8::new(ARMED);
        assert!(claim(&state));
        assert!(!claim(&state));
        assert_eq!(state.load(Ordering::SeqCst), FIRED);
    }

    #[test]
    fn claim_fails_after_disarm() {
        let state = AtomicU8::new(ARMED);
        state.store(DISARMED, Ordering::SeqCst);
        assert!(!claim(&state));
    }

    #[test]
    fn remaining_chain_drops_the_first_renderer() {
        let chain = [
            RendererKind::Wgpu,
            RendererKind::Glow,
            RendererKind::WgpuSoftware,
        ];
        assert_eq!(
            remaining_chain(&chain),
            &[RendererKind::Glow, RendererKind::WgpuSoftware]
        );
        assert!(remaining_chain(&[]).is_empty());
    }

    #[test]
    fn child_args_keeps_the_initial_image_and_flags() {
        let args = vec![
            OsString::from("--safe"),
            OsString::from(r"C:\Imágenes\foto.jpg"),
        ];
        assert_eq!(child_args(&args), args);
    }

    #[test]
    fn arch_label_is_readable() {
        assert!(["x64", "ARM64", "x86"].contains(&arch_label()));
    }
}
