# Fixtures de pruebas

Cada archivo `tests/fixtures/<ext>.<ext>` es una muestra real y pequeña del formato con extensión
`<ext>` usada por `tests/formats.rs` para recorrer todas las extensiones de `src/formats.rs`.

## Origen

- **Sintéticos** (PNG, JPEG/JPG/JFIF, WebP, BMP, GIF, TIFF/TIF, ICO, TGA, PNM/PBM/PGM/PPM/PAM,
  QOI, Farbfeld/FF, HDR, EXR, DDS DXT1, PSD, SVG/SVGZ, CUR y JXR): generados con las propias
  crates de codificación de Colibri IMG (`image`), con el codificador JPEG XR de Windows Imaging
  Component y con `gzip` para SVGZ. Los alias (p. ej. `jpeg.jpeg`, `tif.tif`, `heif.heif`,
  `wdp.wdp`, `hdp.hdp`, `farbfeld.farbfeld`) son copias del mismo formato.
- **AVIF y HEIC**: `examples/example.avif` y `examples/example.heic` del repositorio oficial
  [strukturag/libheif](https://github.com/strukturag/libheif).
- **JPEG XL**: `jxl/blending/cropped_traffic_light.jxl` del repositorio oficial
  [libjxl/testdata](https://github.com/libjxl/testdata).
- **WMF**: `test-data/slideshow/64716_image1.wmf` de [apache/poi](https://github.com/apache/poi)
  (Apache-2.0).
- **EMF**: metarchivo generado con GDI+ (`System.Drawing.Imaging.Metafile`) en Windows.
- **RAW** (`dng`, `cr2`, `cr3`, `nef`, `arw`, `orf`, `rw2`, `raf`, `pef`, `srw`): muestras públicas
  de [raw.pixls.us](https://raw.pixls.us) (las más pequeñas disponibles de cada formato):
  Canon EOS 60D (DNG), Canon EOS 40D (CR2), Canon EOS R6 CRAW (CR3), Nikon D2H (NEF),
  Sony ILCE-7S (ARW), Olympus C5050Z (ORF), Panasonic DMC-LX7 (RW2), Fujifilm FinePix S5000
  (RAF), Pentax K10D (PEF) y Samsung NX500 (SRW). Se incluyen solo como datos de prueba; los
  derechos de las fotografías son de sus autores.

Los RAW son las únicas muestras grandes (~68 MB en total) porque `rawloader` necesita el archivo
completo para decodificar el sensor.
