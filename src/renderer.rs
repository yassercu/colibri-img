//! Motor gráfico con reserva automática.
//!
//! Un equipo con un controlador defectuoso (máquina virtual, escritorio remoto, drivers
//! antiguos) puede colgarse al crear la ventana con el motor por defecto. El orden por defecto
//! alterna tres pilas gráficas distintas para maximizar la compatibilidad:
//!
//! 1. `wgpu`: GPU real, forzando **DirectX 12** (más fiable que Vulkan/GL en Windows 11).
//! 2. `glow`: OpenGL clásico (pila de drivers independiente de DX12).
//! 3. `wgpu-warp`: DirectX 12 por software (WARP), incluido en Windows 10/11.
//!
//! winit no permite crear dos bucles de eventos en el mismo proceso, así que cada reintento se
//! hace relanzando el ejecutable con `COLIBRI_RENDERER=<lista de motores que quedan>`. La
//! variable también sirve para forzar un motor concreto (`COLIBRI_RENDERER=glow`). El motor que
//! funcionó se recuerda en `%LOCALAPPDATA%\ColibriIMG\renderer.txt`.

use std::path::PathBuf;
use std::sync::Arc;

/// Variable de entorno: lista de motores separados por comas; se prueban en orden.
pub const RENDERER_ENV: &str = "COLIBRI_RENDERER";
const STATE_DIR: &str = "ColibriIMG";
const SAVED_FILE: &str = "renderer.txt";

/// Motor gráfico con el que se crea la ventana.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RendererKind {
    /// `wgpu` con la GPU real.
    Wgpu,
    /// `wgpu` forzado a DirectX 12 por software (WARP).
    WgpuSoftware,
    /// OpenGL mediante `glow`.
    Glow,
}

/// Orden de intento por defecto: DX12 hardware → OpenGL → DX12 software.
pub const DEFAULT_ORDER: [RendererKind; 3] = [
    RendererKind::Wgpu,
    RendererKind::Glow,
    RendererKind::WgpuSoftware,
];

impl RendererKind {
    /// Identificador usado en la variable de entorno y en `renderer.txt`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Wgpu => "wgpu",
            Self::WgpuSoftware => "wgpu-warp",
            Self::Glow => "glow",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        DEFAULT_ORDER
            .into_iter()
            .find(|kind| kind.id().eq_ignore_ascii_case(text))
    }
}

/// Lista de motores de una cadena `a,b,c`: ignora los desconocidos y los repetidos.
pub fn parse_chain(text: &str) -> Vec<RendererKind> {
    let mut chain = Vec::new();
    for kind in text.split(',').filter_map(RendererKind::parse) {
        if !chain.contains(&kind) {
            chain.push(kind);
        }
    }
    chain
}

/// Une una lista de motores en el formato de `COLIBRI_RENDERER`.
pub fn chain_to_env(chain: &[RendererKind]) -> String {
    chain
        .iter()
        .map(|kind| kind.id())
        .collect::<Vec<_>>()
        .join(",")
}

/// Cadena de motores a probar: la forzada por el entorno, o el motor recordado seguido del
/// resto del orden por defecto.
pub fn startup_chain(env: Option<&str>, saved: Option<RendererKind>) -> Vec<RendererKind> {
    let forced = env.map(parse_chain).unwrap_or_default();
    if !forced.is_empty() {
        return forced;
    }
    let mut chain: Vec<RendererKind> = saved.into_iter().collect();
    for kind in DEFAULT_ORDER {
        if !chain.contains(&kind) {
            chain.push(kind);
        }
    }
    chain
}

/// Ruta del archivo donde se recuerda el motor que funciona.
pub fn saved_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|base| !base.is_empty())
        .map(|base| PathBuf::from(base).join(STATE_DIR).join(SAVED_FILE))
}

/// Motor recordado de un arranque anterior que tuvo que usar uno de reserva.
pub fn load_saved() -> Option<RendererKind> {
    let text = std::fs::read_to_string(saved_path()?).ok()?;
    RendererKind::parse(&text)
}

/// Recuerda el motor que funcionó. Con el motor por defecto se borra la preferencia.
pub fn remember(kind: RendererKind) {
    let Some(path) = saved_path() else { return };
    let saved = load_saved();
    if saved == Some(kind) || (saved.is_none() && kind == RendererKind::Wgpu) {
        return;
    }
    let result = if kind == RendererKind::Wgpu {
        std::fs::remove_file(&path)
    } else {
        path.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, kind.id()))
    };
    if let Err(error) = result {
        crate::diagnostics::startup_log(&format!(
            "No se pudo recordar el motor {}: {error}",
            kind.id()
        ));
    }
}

/// Configuración de `wgpu` para la GPU real: solo DX12 y un adaptador que no sea CPU.
///
/// Limitar los backends a DX12 evita enumerar adaptadores Vulkan/GL problemáticos, causa
/// habitual de cuelgues antes de que aparezca la ventana en escritorios remotos y VMs.
fn hardware_wgpu_options() -> eframe::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew};
    use eframe::wgpu;

    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = wgpu::Backends::DX12;
    setup.power_preference = wgpu::PowerPreference::HighPerformance;
    setup.native_adapter_selector = Some(Arc::new(|adapters, _surface| {
        adapters
            .iter()
            .find(|adapter| {
                matches!(
                    adapter.get_info().device_type,
                    wgpu::DeviceType::DiscreteGpu
                        | wgpu::DeviceType::IntegratedGpu
                        | wgpu::DeviceType::VirtualGpu
                )
            })
            .cloned()
            .ok_or_else(|| "Windows no ofrece un adaptador DirectX 12 por hardware.".to_owned())
    }));
    eframe::WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(setup),
        ..Default::default()
    }
}

/// Configuración de `wgpu` que fuerza DirectX 12 con el adaptador por software (WARP).
fn software_wgpu_options() -> eframe::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew};
    use eframe::wgpu;

    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = wgpu::Backends::DX12;
    setup.native_adapter_selector = Some(Arc::new(|adapters, _surface| {
        adapters
            .iter()
            .find(|adapter| adapter.get_info().device_type == wgpu::DeviceType::Cpu)
            .cloned()
            .ok_or_else(|| "Windows no ofrece el adaptador gráfico por software (WARP).".to_owned())
    }));
    eframe::WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(setup),
        ..Default::default()
    }
}

/// Ajusta las opciones nativas de eframe al motor elegido.
pub fn configure(kind: RendererKind, options: &mut eframe::NativeOptions) {
    match kind {
        RendererKind::Wgpu => {
            options.renderer = eframe::Renderer::Wgpu;
            options.wgpu_options = hardware_wgpu_options();
        }
        RendererKind::WgpuSoftware => {
            options.renderer = eframe::Renderer::Wgpu;
            options.wgpu_options = software_wgpu_options();
        }
        RendererKind::Glow => options.renderer = eframe::Renderer::Glow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_through_parse() {
        for kind in DEFAULT_ORDER {
            assert_eq!(RendererKind::parse(kind.id()), Some(kind));
        }
        assert_eq!(RendererKind::parse(" GLOW "), Some(RendererKind::Glow));
        assert_eq!(RendererKind::parse("directx"), None);
    }

    #[test]
    fn parse_chain_skips_unknown_and_duplicates() {
        assert_eq!(
            parse_chain("glow, x ,wgpu,glow"),
            vec![RendererKind::Glow, RendererKind::Wgpu]
        );
        assert!(parse_chain("").is_empty());
    }

    #[test]
    fn chain_to_env_is_parsed_back_unchanged() {
        let chain = vec![RendererKind::WgpuSoftware, RendererKind::Glow];
        assert_eq!(parse_chain(&chain_to_env(&chain)), chain);
    }

    #[test]
    fn default_order_alternates_dx12_opengl_and_warp() {
        assert_eq!(
            DEFAULT_ORDER,
            [
                RendererKind::Wgpu,
                RendererKind::Glow,
                RendererKind::WgpuSoftware
            ]
        );
    }

    #[test]
    fn startup_chain_defaults_to_hardware_first() {
        assert_eq!(startup_chain(None, None), DEFAULT_ORDER.to_vec());
    }

    #[test]
    fn startup_chain_puts_saved_renderer_first_without_losing_others() {
        let chain = startup_chain(None, Some(RendererKind::Glow));
        assert_eq!(chain[0], RendererKind::Glow);
        assert_eq!(chain.len(), 3);
    }

    #[test]
    fn startup_chain_forced_by_env_is_exact_and_ignores_saved() {
        let chain = startup_chain(Some("wgpu-warp"), Some(RendererKind::Glow));
        assert_eq!(chain, vec![RendererKind::WgpuSoftware]);
    }

    #[test]
    fn startup_chain_with_garbage_env_falls_back_to_default() {
        assert_eq!(startup_chain(Some("zzz"), None), DEFAULT_ORDER.to_vec());
    }
}
