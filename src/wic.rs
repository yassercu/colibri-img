//! Respaldo de decodificación con Windows Imaging Component (WIC): formatos que solo decodifica
//! Windows (HEIC/HEIF, JPEG XR, WMF/EMF, CUR…) y red de seguridad cuando falla un decodificador
//! interno. Convierte siempre a RGBA8 con alfa recto y aplica la orientación EXIF de los metadatos.

use std::path::Path;

/// Límite de píxeles aceptado por WIC (150 Mpx ≈ 600 MB en RGBA).
const MAX_WIC_PIXELS: u64 = 150_000_000;

#[cfg(windows)]
mod platform {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use image::RgbaImage;
    use image::metadata::Orientation;
    use windows::Win32::Foundation::{GENERIC_READ, RPC_E_CHANGED_MODE};
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, GUID_WICPixelFormat32bppRGBA,
        IWICBitmapFrameDecode, IWICFormatConverter, IWICImagingFactory, WICBitmapDitherTypeNone,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand, WICRect,
    };
    use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::System::Variant::{VT_I2, VT_I4, VT_UI2, VT_UI4};
    use windows::core::{GUID, PCWSTR};

    use super::{MAX_WIC_PIXELS, codec_hint};

    /// Inicializa COM en el hilo actual y lo libera al salir (si lo inicializó este guardia).
    struct ComGuard {
        uninitialize: bool,
    }

    impl ComGuard {
        fn new() -> Result<Self, String> {
            // SAFETY: pvReserved nulo es válido para CoInitializeEx.
            let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if result.is_ok() {
                Ok(Self { uninitialize: true })
            } else if result == RPC_E_CHANGED_MODE {
                // Otro código ya inicializó COM en este hilo con otro modelo; se puede usar igual.
                Ok(Self {
                    uninitialize: false,
                })
            } else {
                Err(format!(
                    "no se pudo inicializar COM para el decodificador de Windows ({}).",
                    windows::core::Error::from(result)
                ))
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.uninitialize {
                // SAFETY: equilibra el CoInitializeEx correcto de este mismo hilo.
                unsafe { CoUninitialize() };
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_orientation(frame: &IWICBitmapFrameDecode) -> Orientation {
        // SAFETY: la interfaz vive mientras dure la llamada; el nombre termina en nulo.
        let Ok(reader) = (unsafe { frame.GetMetadataQueryReader() }) else {
            return Orientation::NoTransforms;
        };
        let name = wide("System.Photo.Orientation");
        let mut value = PROPVARIANT::default();
        // SAFETY: `value` es un PROPVARIANT válido y se libera con PropVariantClear abajo.
        let result = unsafe { reader.GetMetadataByName(PCWSTR(name.as_ptr()), &raw mut value) };
        let exif = if result.is_ok() {
            // SAFETY: se consulta el tipo activo antes de leer la unión.
            unsafe {
                let inner = &value.Anonymous.Anonymous;
                if inner.vt == VT_UI2 {
                    Some(inner.Anonymous.uiVal)
                } else if inner.vt == VT_I2 {
                    u16::try_from(inner.Anonymous.iVal).ok()
                } else if inner.vt == VT_UI4 {
                    u16::try_from(inner.Anonymous.ulVal).ok()
                } else if inner.vt == VT_I4 {
                    u16::try_from(inner.Anonymous.lVal).ok()
                } else {
                    None
                }
            }
        } else {
            None
        };
        // SAFETY: libera cualquier memoria reservada por GetMetadataByName.
        unsafe {
            let _ = PropVariantClear(&raw mut value);
        }
        exif.and_then(|value| u8::try_from(value).ok())
            .and_then(Orientation::from_exif)
            .unwrap_or(Orientation::NoTransforms)
    }

    fn create_converter(
        factory: &IWICImagingFactory,
        frame: &IWICBitmapFrameDecode,
        target: &GUID,
    ) -> windows::core::Result<IWICFormatConverter> {
        // SAFETY: todas las interfaces provienen de WIC y siguen vivas durante la llamada.
        unsafe {
            let converter = factory.CreateFormatConverter()?;
            let source: &windows::Win32::Graphics::Imaging::IWICBitmapSource = frame;
            converter.Initialize(
                source,
                target,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            Ok(converter)
        }
    }

    /// Decodifica `path` con WIC y devuelve RGBA8 con alfa recto y orientación aplicada.
    pub fn decode(path: &Path) -> Result<RgbaImage, String> {
        let _com = ComGuard::new()?;
        // SAFETY: la ruta se convierte a UTF-16 terminada en nulo y vive durante toda la función.
        let file: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let factory: IWICImagingFactory = CoCreateInstance(
                &CLSID_WICImagingFactory,
                None,
                CLSCTX_INPROC_SERVER,
            )
            .map_err(|error| {
                format!(
                    "no se pudo crear la fábrica de Windows Imaging Component ({error}). {}",
                    codec_hint(path)
                )
            })?;
            let decoder = factory
                .CreateDecoderFromFilename(
                    PCWSTR(file.as_ptr()),
                    None,
                    GENERIC_READ,
                    WICDecodeMetadataCacheOnDemand,
                )
                .map_err(|error| {
                    format!(
                        "Windows no pudo abrir el archivo con su decodificador de imágenes ({error}). {}",
                        codec_hint(path)
                    )
                })?;
            let frame = decoder.GetFrame(0).map_err(|error| {
                format!("Windows no pudo leer la imagen del archivo ({error}).")
            })?;
            let mut width = 0_u32;
            let mut height = 0_u32;
            frame
                .GetSize(&raw mut width, &raw mut height)
                .map_err(|error| format!("Windows no pudo obtener las dimensiones ({error})."))?;
            if width == 0 || height == 0 {
                return Err("la imagen no tiene dimensiones válidas.".to_owned());
            }
            let pixels = u64::from(width)
                .checked_mul(u64::from(height))
                .ok_or_else(|| "las dimensiones de la imagen desbordan la memoria.".to_owned())?;
            if pixels > MAX_WIC_PIXELS {
                return Err(format!(
                    "la imagen es demasiado grande ({width}×{height} px); se supera el límite de memoria permitido."
                ));
            }
            let orientation = read_orientation(&frame);
            let (converter, swizzle) =
                match create_converter(&factory, &frame, &GUID_WICPixelFormat32bppRGBA) {
                    Ok(converter) => (converter, false),
                    Err(_) => (
                        create_converter(&factory, &frame, &GUID_WICPixelFormat32bppBGRA).map_err(
                            |error| {
                                format!(
                                    "Windows no pudo convertir los píxeles a RGBA ({error}). {}",
                                    codec_hint(path)
                                )
                            },
                        )?,
                        true,
                    ),
                };
            let stride = width
                .checked_mul(4)
                .ok_or_else(|| "la anchura de la imagen desborda la memoria.".to_owned())?;
            let length = (pixels * 4) as usize;
            let mut buffer = vec![0_u8; length];
            let rect = WICRect {
                X: 0,
                Y: 0,
                Width: i32::try_from(width)
                    .map_err(|_| "la anchura de la imagen es demasiado grande.".to_owned())?,
                Height: i32::try_from(height)
                    .map_err(|_| "la altura de la imagen es demasiado grande.".to_owned())?,
            };
            converter
                .CopyPixels(&raw const rect, stride, &mut buffer)
                .map_err(|error| {
                    format!("Windows no pudo leer los píxeles de la imagen ({error}).")
                })?;
            if swizzle {
                for pixel in buffer.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
            }
            let image = RgbaImage::from_raw(width, height, buffer)
                .ok_or_else(|| "los píxeles de WIC no coinciden con sus dimensiones.".to_owned())?;
            if orientation == Orientation::NoTransforms {
                Ok(image)
            } else {
                let mut dynamic = image::DynamicImage::ImageRgba8(image);
                dynamic.apply_orientation(orientation);
                Ok(dynamic.into_rgba8())
            }
        }
    }
}

/// Pista en español cuando WIC no encuentra el códec adecuado.
fn codec_hint(path: &Path) -> &'static str {
    match crate::formats::extension_of(path).as_deref() {
        Some("heic" | "heif") => {
            "Instala «Extensiones de imagen HEIF» y «Extensiones de vídeo HEVC» desde Microsoft Store."
        }
        Some("avif") => "Instala la «Extensión de vídeo AV1» desde Microsoft Store.",
        Some("jxr" | "wdp" | "hdp") => {
            "El códec JPEG XR de Windows no está disponible en este equipo."
        }
        _ => "Puede que falte el códec correspondiente en Windows o que el archivo esté dañado.",
    }
}

#[cfg(windows)]
pub use platform::decode;

#[cfg(not(windows))]
pub fn decode(_path: &Path) -> Result<image::RgbaImage, String> {
    Err("Windows Imaging Component solo está disponible en Windows.".to_owned())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn missing_codec_or_file_returns_spanish_error() {
        let result = decode(Path::new(r"C:\no-existe-colibri.heic"));
        let message = result.expect_err("debe fallar").to_lowercase();
        assert!(message.contains("windows") || message.contains("no se pudo"));
    }

    fn jpeg_with_orientation(orientation: u16) -> Vec<u8> {
        use image::codecs::jpeg::JpegEncoder;
        let width = 32_u32;
        let height = 16_u32;
        let source = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x * 7) as u8, (y * 15) as u8, 80])
        });
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 85)
            .encode(
                source.as_raw(),
                width,
                height,
                image::ExtendedColorType::Rgb8,
            )
            .expect("jpeg");
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II*\0");
        tiff.extend_from_slice(&8_u32.to_le_bytes());
        tiff.extend_from_slice(&1_u16.to_le_bytes());
        tiff.extend_from_slice(&0x0112_u16.to_le_bytes()); // Orientation
        tiff.extend_from_slice(&3_u16.to_le_bytes()); // SHORT
        tiff.extend_from_slice(&1_u32.to_le_bytes());
        tiff.extend_from_slice(&orientation.to_le_bytes());
        tiff.extend_from_slice(&[0, 0]);
        tiff.extend_from_slice(&0_u32.to_le_bytes());
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend_from_slice(&tiff);
        let mut with_exif = jpeg[..2].to_vec();
        with_exif.extend_from_slice(&[0xFF, 0xE1]);
        with_exif.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
        with_exif.extend_from_slice(&app1);
        with_exif.extend_from_slice(&jpeg[2..]);
        with_exif
    }

    #[test]
    fn jpeg_exif_orientation_is_applied_through_wic() {
        let path =
            std::env::temp_dir().join(format!("colibri-wic-orient-{}.jpg", std::process::id()));
        std::fs::write(&path, jpeg_with_orientation(6)).expect("escribir jpeg");
        let decoded = decode(&path);
        let _ = std::fs::remove_file(&path);
        let image = decoded.expect("WIC debe decodificar el JPEG");
        assert_eq!(image.dimensions(), (16, 32));
    }
}
