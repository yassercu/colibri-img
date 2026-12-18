//! Pruebas de integración de formatos: cada extensión anunciada en el catálogo debe tener un
//! archivo real en `tests/fixtures/`, decodificarse con dimensiones y píxeles no vacíos, y estar
//! registrada en la navegación y en el plan de integración con Windows.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use colibri_img::formats::{self, SUPPORTED_EXTENSIONS};
use colibri_img::shell_integration::{self, RegData, Root};
use colibri_img::{folder, loader};

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn fixture_path(extension: &str) -> PathBuf {
    fixtures_dir().join(format!("{extension}.{extension}"))
}

#[test]
fn every_supported_extension_has_a_real_fixture_and_decodes() {
    let mut failures = Vec::new();
    for extension in SUPPORTED_EXTENSIONS.iter() {
        let path = fixture_path(extension);
        if !path.is_file() {
            failures.push(format!("{extension}: falta el fixture {}", path.display()));
            continue;
        }
        match loader::decode_file(&path) {
            Ok(loaded) => {
                let (width, height) = loaded.image.dimensions();
                if width == 0 || height == 0 {
                    failures.push(format!("{extension}: dimensiones vacías"));
                }
                if loaded.image.as_raw().len() != width as usize * height as usize * 4 {
                    failures.push(format!("{extension}: búfer RGBA con tamaño incorrecto"));
                }
                if !loaded.image.as_raw().iter().any(|byte| *byte != 0) {
                    failures.push(format!("{extension}: píxeles completamente vacíos"));
                }
                if loaded
                    .image
                    .as_raw()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| pixel[3] == 0)
                {
                    failures.push(format!("{extension}: imagen totalmente transparente"));
                }
                if loaded.format_label == "Desconocido" {
                    failures.push(format!("{extension}: etiqueta de formato desconocida"));
                }
                if formats::spec_for_extension(extension)
                    .is_some_and(|spec| spec.decoder == formats::Decoder::Raw)
                {
                    if loaded.format_label != "RAW" {
                        failures.push(format!(
                            "{extension}: etiqueta RAW inesperada ({})",
                            loaded.format_label
                        ));
                    }
                    if width < 64 || height < 64 {
                        failures.push(format!(
                            "{extension}: RAW demasiado pequeño ({width}×{height})"
                        ));
                    }
                    let distinct: HashSet<u8> = loaded.image.as_raw().iter().copied().collect();
                    if distinct.len() <= 16 {
                        failures.push(format!("{extension}: RAW sin variación de color"));
                    }
                }
            }
            Err(error) => failures.push(format!("{extension}: {error}")),
        }
    }
    assert!(
        failures.is_empty(),
        "fallos decodificando formatos:\n{}",
        failures.join("\n")
    );
}

#[test]
fn every_extension_is_registered_everywhere() {
    let plan = shell_integration::install_plan(r"C:\Apps\ColibriIMG.exe");
    let has_entry = |root: Root, key: &str, name: &str, expected: Option<RegData>| {
        plan.iter().any(|entry| {
            entry.root == root
                && entry.key == key
                && entry.name == name
                && expected.as_ref().is_none_or(|data| &entry.data == data)
        })
    };
    let mut seen = HashSet::new();
    for extension in SUPPORTED_EXTENSIONS.iter() {
        assert!(seen.insert(*extension), "extensión duplicada: {extension}");
        assert!(formats::is_supported_extension(extension));
        let path = PathBuf::from(format!("foto.{}", extension.to_ascii_uppercase()));
        assert!(folder::is_supported_image(&path), "{extension}");
        assert_eq!(
            formats::label_for_path(&path),
            formats::label_for_extension(extension)
        );

        let dotted = format!(".{extension}");
        assert!(
            shell_integration::EXTENSIONS.contains(&dotted),
            "falta {dotted} en EXTENSIONS"
        );
        assert!(
            has_entry(
                Root::Classes,
                &format!(r"{dotted}\OpenWithProgids"),
                shell_integration::PROG_ID,
                Some(RegData::Empty),
            ),
            "falta OpenWithProgids para {dotted}"
        );
        assert!(
            has_entry(
                Root::Classes,
                &format!(r"SystemFileAssociations\{dotted}\shell\ColibriIMG\command"),
                "",
                None,
            ),
            "falta el menú contextual para {dotted}"
        );
        assert!(
            has_entry(
                Root::Software,
                r"ColibriIMG\Capabilities\FileAssociations",
                dotted.as_str(),
                Some(RegData::Str(shell_integration::PROG_ID.to_owned())),
            ),
            "falta FileAssociations para {dotted}"
        );
    }
    assert_eq!(seen.len(), formats::SUPPORTED_EXTENSIONS.len());
}

#[test]
fn alpha_formats_preserve_transparency() {
    for extension in [
        "svg", "svgz", "psd", "tga", "qoi", "pam", "png", "webp", "tiff", "cur",
    ] {
        let loaded = loader::decode_file(&fixture_path(extension))
            .unwrap_or_else(|error| panic!("{extension}: {error}"));
        assert!(loaded.has_alpha, "{extension} debería conservar alfa");
        let mut semi_transparent = false;
        let mut fully_transparent = false;
        for pixel in loaded.image.as_raw().as_chunks::<4>().0 {
            semi_transparent |= pixel[3] > 0 && pixel[3] < 255;
            fully_transparent |= pixel[3] == 0;
        }
        assert!(
            semi_transparent || fully_transparent,
            "{extension} no tiene píxeles con transparencia real"
        );
    }
    let svg = loader::decode_file(&fixture_path("svg")).expect("svg");
    assert!(svg.has_alpha);
    assert_eq!(svg.image.dimensions(), (32, 24));
    let psd = loader::decode_file(&fixture_path("psd")).expect("psd");
    assert_eq!(psd.image.dimensions(), (8, 8));
    assert!(psd.has_alpha);
}

#[test]
fn corrupt_files_return_errors_instead_of_panicking() {
    let dir = std::env::temp_dir().join(format!("colibri-formats-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("carpeta temporal");
    for extension in ["svg", "psd", "jxl", "avif", "heic", "raw", "png"] {
        let path = dir.join(format!("roto.{extension}"));
        std::fs::write(&path, b"esto no es una imagen valida").expect("escribir");
        let result = loader::decode_file(&path);
        let _ = std::fs::remove_file(&path);
        assert!(result.is_err(), "{extension} corrupto debería fallar");
        if let Err(error) = result {
            let message = error.to_string();
            assert!(
                message.contains("No se pudo abrir") || message.contains("No se pudo leer"),
                "{extension}: mensaje inesperado: {message}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
