//! Benchmark manual del pipeline de carga (ignorado en las pruebas normales).
//!
//! Ejecutar con: `cargo test --release bench_ -- --ignored --nocapture --test-threads=1`
//!
//! Compara, con imágenes sintéticas grandes, el pipeline de la versión 0.3.0 (decodificación
//! completa + conversión en el hilo de la interfaz) con el nuevo (vista previa en segundo plano).

use std::path::Path;
use std::time::{Duration, Instant};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageDecoder, ImageEncoder, ImageReader, Limits, RgbImage};

use super::*;
use crate::textures;

const RUNS: usize = 5;

/// Imagen «de foto»: degradados suaves, detalle de alta frecuencia y algo de ruido.
fn synthetic_photo(width: u32, height: u32) -> RgbImage {
    RgbImage::from_fn(width, height, |x, y| {
        let (fx, fy) = (x as f32 / width as f32, y as f32 / height as f32);
        let noise = ((x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)) >> 7) & 0x1F;
        let wave = ((fx * 60.0).sin() * (fy * 45.0).cos() * 40.0) as i32;
        let r = (fx * 200.0) as i32 + wave + noise as i32;
        let g = (fy * 200.0) as i32 - wave + (noise as i32 >> 1);
        let b = ((fx + fy) * 100.0) as i32 + (noise as i32 >> 2);
        image::Rgb([
            r.clamp(0, 255) as u8,
            g.clamp(0, 255) as u8,
            b.clamp(0, 255) as u8,
        ])
    })
}

fn write_jpeg(path: &Path, width: u32, height: u32) {
    let image = synthetic_photo(width, height);
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, 90)
        .encode(image.as_raw(), width, height, ExtendedColorType::Rgb8)
        .expect("codificar JPEG");
    std::fs::write(path, bytes).expect("escribir JPEG");
}

fn write_png(path: &Path, width: u32, height: u32) {
    let image = synthetic_photo(width, height);
    let mut bytes = Vec::new();
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Fast, FilterType::Sub)
        .write_image(image.as_raw(), width, height, ExtendedColorType::Rgb8)
        .expect("codificar PNG");
    std::fs::write(path, bytes).expect("escribir PNG");
}

/// Mediana de `RUNS` ejecuciones en milisegundos.
fn median_ms(mut run: impl FnMut() -> Duration) -> f64 {
    let mut samples: Vec<f64> = (0..RUNS).map(|_| ms(run())).collect();
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

/// Decodificación de la versión 0.3.0: `image` completa + orientación + RGBA8 + recorrido de alfa.
fn legacy_decode_file(path: &Path) -> RgbaImage {
    let reader = ImageReader::open(path)
        .expect("abrir")
        .with_guessed_format()
        .expect("formato");
    let mut decoder = reader.into_decoder().expect("decoder");
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    decoder.set_limits(limits).expect("límites");
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut dynamic = DynamicImage::from_decoder(decoder).expect("decodificar");
    dynamic.apply_orientation(orientation);
    let rgba = dynamic.into_rgba8();
    let _ = rgba.pixels().any(|pixel| pixel[3] < 255);
    rgba
}

/// Conversión de la versión 0.3.0 en el hilo de la interfaz (sin la subida a la GPU).
fn legacy_display_image(image: &RgbaImage, max_side: usize) -> egui::ColorImage {
    let (width, height) = image.dimensions();
    if width.max(height) as usize <= max_side {
        return egui::ColorImage::from_rgba_unmultiplied(
            [width as usize, height as usize],
            image.as_raw(),
        );
    }
    let (w, h) = scaled_dimension(width, height, max_side as u32);
    let reduced = image::imageops::resize(image, w, h, image::imageops::FilterType::Triangle);
    egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], reduced.as_raw())
}

/// Tiempo hasta cada evento de un trabajo del cargador nuevo.
fn timed_events(path: &Path, side: u32, want_full: bool) -> (Duration, Option<Duration>) {
    let shared = Shared::new(side);
    shared.set_wanted(vec![path.to_path_buf()]);
    let job = Job {
        path: path.to_path_buf(),
        want_preview: true,
        want_full,
        placeholder: false,
    };
    let start = Instant::now();
    let (mut preview_at, mut full_at) = (None, None);
    process(&job, &shared, &mut |event| match event {
        LoadEvent::Preview(_) => preview_at = Some(start.elapsed()),
        LoadEvent::Loaded(_) => full_at = Some(start.elapsed()),
        _ => {}
    });
    (preview_at.expect("faltó la vista previa"), full_at)
}

fn bench_file(label: &str, path: &Path) {
    let side = 2560;
    let file_kb = std::fs::metadata(path).map_or(0, |meta| meta.len() / 1024);
    println!("\n=== {label} ({file_kb} KB) · vista previa a {side} px ===");

    // --- Antes (0.3.0) ---
    let old_decode = median_ms(|| {
        let start = Instant::now();
        let image = legacy_decode_file(path);
        let elapsed = start.elapsed();
        drop(image);
        elapsed
    });
    let rgba = legacy_decode_file(path);
    let old_ui = median_ms(|| {
        let start = Instant::now();
        let color = legacy_display_image(&rgba, 16384);
        let elapsed = start.elapsed();
        drop(color);
        elapsed
    });
    println!(
        "ANTES  decodificación completa (hilo de carga): {old_decode:7.1} ms | conversión en hilo UI: {old_ui:6.1} ms | hasta ver algo ≈ {:.1} ms",
        old_decode + old_ui
    );

    // --- Ahora ---
    let new_preview = median_ms(|| timed_events(path, side, false).0);
    let new_both: Vec<(Duration, Option<Duration>)> =
        (0..RUNS).map(|_| timed_events(path, side, true)).collect();
    let mut previews: Vec<f64> = new_both.iter().map(|(p, _)| ms(*p)).collect();
    let mut fulls: Vec<f64> = new_both.iter().filter_map(|(_, f)| f.map(ms)).collect();
    previews.sort_by(f64::total_cmp);
    fulls.sort_by(f64::total_cmp);
    let ctx = egui::Context::default();
    let upload = median_ms(|| {
        let color = egui::ColorImage::filled(
            [side as usize, (side * 2 / 3) as usize],
            egui::Color32::GRAY,
        );
        let preview = PreviewImage {
            path: PathBuf::from("bench"),
            source_size: (1, 1),
            has_alpha: false,
            color,
        };
        let start = Instant::now();
        let uploaded = textures::upload(&ctx, preview);
        let elapsed = start.elapsed();
        drop(uploaded);
        elapsed
    });
    println!(
        "AHORA  vista previa lista (hilo de carga):       {new_preview:7.1} ms | subida en hilo UI (load_texture, sin GPU): {upload:5.2} ms"
    );
    println!(
        "AHORA  con la completa en paralelo:  preview {:7.1} ms · completa {:7.1} ms (mediana)",
        previews[previews.len() / 2],
        fulls.get(fulls.len() / 2).copied().unwrap_or(f64::NAN)
    );
    println!(
        "       aceleración hasta ver imagen: x{:.1}",
        (old_decode + old_ui) / new_preview.max(0.001)
    );
}

#[test]
#[ignore = "benchmark manual: cargo test --release bench_ -- --ignored --nocapture"]
fn bench_pipeline_jpeg_and_png() {
    let dir = std::env::temp_dir().join(format!("colibri-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("carpeta de benchmark");
    let jpeg_24mp = dir.join("foto-24mp.jpg");
    let jpeg_12mp = dir.join("foto-12mp.jpg");
    let png_12mp = dir.join("captura-12mp.png");
    write_jpeg(&jpeg_24mp, 6000, 4000);
    write_jpeg(&jpeg_12mp, 4000, 3000);
    write_png(&png_12mp, 4000, 3000);
    println!("\nCOLIBRI IMG — benchmark de carga (mediana de {RUNS} ejecuciones, --release)");
    bench_file("JPEG 6000x4000 (24 MP)", &jpeg_24mp);
    bench_file("JPEG 4000x3000 (12 MP)", &jpeg_12mp);
    bench_file("PNG 4000x3000 (12 MP)", &png_12mp);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "benchmark manual: cargo test --release bench_ -- --ignored --nocapture"]
fn bench_thumbnails_and_disk_cache() {
    let dir = std::env::temp_dir().join(format!("colibri-bench-thumbs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("carpeta de benchmark");
    let source = dir.join("foto-24mp.jpg");
    write_jpeg(&source, 6000, 4000);
    let bytes = std::fs::read(&source).expect("leer");
    let old = median_ms(|| {
        let start = Instant::now();
        let loaded = legacy_decode_file(&source);
        let (w, h) = scaled_dimension(loaded.width(), loaded.height(), THUMB_SIDE);
        let thumb = image::imageops::thumbnail(&loaded, w, h);
        let elapsed = start.elapsed();
        drop(thumb);
        elapsed
    });
    let new = median_ms(|| {
        let start = Instant::now();
        let thumb = render_thumbnail(&bytes, &source).expect("miniatura");
        let elapsed = start.elapsed();
        drop(thumb);
        elapsed
    });
    let cache = dir.join("cache");
    let thumb = render_thumbnail(&bytes, &source).expect("miniatura");
    thumb_cache::write(&cache, &source, &thumb).expect("guardar en caché");
    let cached = median_ms(|| {
        let start = Instant::now();
        let hit = thumb_cache::read(&cache, &source);
        let elapsed = start.elapsed();
        assert!(hit.is_some());
        elapsed
    });
    println!("\n=== Miniatura de un JPEG de 24 MP ===");
    println!("ANTES  decodificación completa + thumbnail:   {old:7.1} ms");
    println!(
        "AHORA  IDCT reducida + resize SIMD:           {new:7.1} ms  (x{:.1})",
        old / new.max(0.001)
    );
    println!(
        "AHORA  desde la caché en disco (PNG 256 px):  {cached:7.2} ms  (x{:.0})",
        old / cached.max(0.001)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "benchmark manual: cargo test --release bench_ -- --ignored --nocapture"]
fn bench_jpeg_scales() {
    let dir = std::env::temp_dir().join(format!("colibri-bench-scales-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("carpeta de benchmark");
    let path = dir.join("foto-24mp.jpg");
    write_jpeg(&path, 6000, 4000);
    let bytes = std::fs::read(&path).expect("leer");
    println!("\n=== Decodificación JPEG 24 MP por escala (zune-jpeg), mediana ===");
    let full = median_ms(|| {
        let start = Instant::now();
        let image = jpeg_fast::decode_rgba(&bytes, None).expect("completa");
        let elapsed = start.elapsed();
        drop(image);
        elapsed
    });
    println!("completa 8/8: {full:7.1} ms");
    for numerator in 1..8_u32 {
        let scale = [
            Some(zune_core::options::JpegScale::Eighth),
            Some(zune_core::options::JpegScale::Quarter),
            Some(zune_core::options::JpegScale::ThreeEighths),
            Some(zune_core::options::JpegScale::Half),
            Some(zune_core::options::JpegScale::FiveEighths),
            Some(zune_core::options::JpegScale::ThreeQuarters),
            Some(zune_core::options::JpegScale::SevenEighths),
        ][numerator as usize - 1]
            .expect("escala");
        let time = median_ms(|| {
            let start = Instant::now();
            let image = jpeg_fast::decode_rgba(&bytes, Some(scale)).expect("reducida");
            let elapsed = start.elapsed();
            drop(image);
            elapsed
        });
        println!("escala {numerator}/8:   {time:7.1} ms");
    }
    let full_image = jpeg_fast::decode_rgba(&bytes, None).expect("completa");
    let resize = median_ms(|| {
        let start = Instant::now();
        let color = crate::pixels::color_image_from_rgba(&full_image, 2560, false);
        let elapsed = start.elapsed();
        drop(color);
        elapsed
    });
    println!("resize SIMD 6000x4000 -> 2560 (completa→ColorImage): {resize:7.1} ms");
    for (name, filter) in [
        ("Box", fast_image_resize::FilterType::Box),
        ("Bilinear", fast_image_resize::FilterType::Bilinear),
        ("Hamming", fast_image_resize::FilterType::Hamming),
        ("CatmullRom", fast_image_resize::FilterType::CatmullRom),
    ] {
        let time = median_ms(|| {
            let mut out = vec![0_u8; 2560 * 1707 * 4];
            let source = fast_image_resize::images::ImageRef::new(
                full_image.width(),
                full_image.height(),
                full_image.as_raw(),
                fast_image_resize::PixelType::U8x4,
            )
            .expect("origen");
            let mut target = fast_image_resize::images::Image::from_slice_u8(
                2560,
                1707,
                &mut out,
                fast_image_resize::PixelType::U8x4,
            )
            .expect("destino");
            let options = fast_image_resize::ResizeOptions::new()
                .resize_alg(fast_image_resize::ResizeAlg::Convolution(filter))
                .use_alpha(false);
            let start = Instant::now();
            fast_image_resize::Resizer::new()
                .resize(&source, &mut target, &options)
                .expect("resize");
            start.elapsed()
        });
        println!("  filtro {name:<10} 6000x4000 -> 2560x1707: {time:6.1} ms");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "genera imágenes de prueba en %TEMP%\\colibri-samples para probar la aplicación"]
fn bench_make_samples() {
    let dir = std::env::temp_dir().join("colibri-samples");
    std::fs::create_dir_all(&dir).expect("carpeta de muestras");
    for index in 1..=6_u32 {
        let (width, height) = (6000, 4000);
        let image = RgbImage::from_fn(width, height, |x, y| {
            let shifted = x.wrapping_add(index * 997);
            let noise =
                ((shifted.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)) >> 7) & 0x1F;
            let (fx, fy) = (shifted as f32 / width as f32, y as f32 / height as f32);
            let wave = ((fx * (30.0 + index as f32 * 9.0)).sin() * (fy * 45.0).cos() * 40.0) as i32;
            image::Rgb([
                ((fx * 200.0) as i32 + wave + noise as i32).clamp(0, 255) as u8,
                ((fy * 200.0) as i32 - wave).clamp(0, 255) as u8,
                (((index * 40) as i32) + (noise as i32 >> 1)).clamp(0, 255) as u8,
            ])
        });
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, 90)
            .encode(image.as_raw(), width, height, ExtendedColorType::Rgb8)
            .expect("codificar JPEG");
        std::fs::write(dir.join(format!("foto-{index}.jpg")), bytes).expect("escribir JPEG");
    }
    write_png(&dir.join("foto-7.png"), 4000, 3000);
    println!("muestras en {}", dir.display());
}
