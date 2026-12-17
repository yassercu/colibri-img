//! Genera el icono del .exe (a partir de assets/logo.png) y lo incrusta en Windows.
//! Si algo falla, solo se emite un aviso: el icono del ejecutable no bloquea la compilación.

use std::error::Error;
use std::path::PathBuf;

#[path = "src/icon_art.rs"]
mod icon_art;

fn main() {
    println!("cargo:rerun-if-changed=assets/logo.png");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon_art.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if let Err(error) = embed_windows_icon() {
        println!("cargo:warning=No se pudo incrustar el icono del .exe: {error}");
    }
}

fn embed_windows_icon() -> Result<(), Box<dyn Error>> {
    use image::codecs::ico::{IcoEncoder, IcoFrame};

    let out_dir = PathBuf::from(std::env::var("OUT_DIR")?);
    let logo = image::open("assets/logo.png")?.into_rgba8();
    let mut frames = Vec::new();
    for side in [16_u32, 32, 48, 64, 128, 256] {
        let icon = icon_art::square_icon(&logo, side);
        frames.push(IcoFrame::as_png(
            icon.as_raw(),
            side,
            side,
            image::ExtendedColorType::Rgba8,
        )?);
    }
    let ico_path = out_dir.join("colibri.ico");
    let file = std::fs::File::create(&ico_path)?;
    IcoEncoder::new(file).encode_images(&frames)?;

    let mut resource = winres::WindowsResource::new();
    resource
        .set_icon(&ico_path.to_string_lossy())
        .set("ProductName", "Colibri IMG")
        .set(
            "FileDescription",
            "Colibri IMG - visor y editor rápido de imágenes",
        )
        .set("LegalCopyright", "Colibri IMG");
    resource.compile()?;
    Ok(())
}
