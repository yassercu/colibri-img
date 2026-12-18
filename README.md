# Colibri IMG

Visor y editor de imágenes rápido para Windows (Rust + egui).

## Instalación y primer uso

Colibri IMG es **un único `ColibriIMG.exe` portable**: no necesita instalador, permisos de
administrador ni el «Visual C++ Redistributable» (el runtime de C va enlazado de forma estática).

1. Descarga y descomprime `ColibriIMG.exe` donde quieras (Descargas, Escritorio…) y haz doble clic.
2. La **primera vez** aparece un diálogo de bienvenida. **«Instalar y establecer como
   predeterminada»** instala el programa *solo para tu usuario*:
   - copia el `.exe` a `%LOCALAPPDATA%\Programs\ColibriIMG\ColibriIMG.exe`;
   - crea el acceso directo `Colibri IMG` en el menú Inicio (`%APPDATA%\Microsoft\Windows\Start Menu\Programs`);
   - registra la integración con Windows (ver más abajo) apuntando a la copia instalada;
   - guarda `%LOCALAPPDATA%\ColibriIMG\installed.json` (versión y ruta);
   - abre la Configuración de Windows para que confirmes Colibri IMG como aplicación
     predeterminada (Windows no permite fijarlo por código) y, al pulsar **Continuar**, reabre la
     copia instalada (con la misma imagen, si se abrió una).
3. **«Solo usar portable»** no instala nada y no vuelve a preguntar (`portable.json`). Siempre se
   puede instalar después desde ⚙ → *Integración con Windows…* → **Instalar en mi cuenta**.

El diálogo no se repite en cada arranque: solo aparece si no hay instalación válida (marcador y
copia instalada presentes), no se eligió «portable» y no se ejecuta ya la copia instalada o una
compilación de desarrollo. `COLIBRI_NO_INSTALL=1` lo desactiva. Para actualizar, la propia
aplicación comprueba GitHub cada día y también desde ⚙ → *Buscar actualizaciones* o *Acerca de (F2)*
(ver [Actualizaciones](#actualizaciones)).

Sin administrador y sin UAC: nunca se escribe en `Program Files` ni en `HKLM`.

### Línea de comandos

| Orden | Efecto |
|---|---|
| `ColibriIMG.exe [imagen]` | Abre la aplicación (así la invoca Windows con `"<exe>" "%1"`; admite rutas con espacios y acentos) |
| `ColibriIMG.exe --safe [imagen]` (o `ColibriIMG-modo-seguro.cmd`) | Abre con el motor por software (WARP): útil si el equipo tiene drivers problemáticos y no aparece la ventana |
| `ColibriIMG.exe --diagnostico [imagen]` (o `--diagnose`) | Guarda un informe en `%LOCALAPPDATA%\ColibriIMG\logs\diagnostico.txt` y lo muestra en un cuadro de diálogo |
| `ColibriIMG.exe --install [imagen]` | Instala para el usuario actual sin diálogo y termina (código de salida 0 = correcto). Si se indica una imagen, la abre con la copia instalada al terminar |
| `ColibriIMG.exe --uninstall` | Quita el acceso directo, las entradas de registro propias, `installed.json` y la copia instalada |
| `ColibriIMG.exe --check-updates` (o `--comprobar-actualizaciones`) | Comprueba GitHub y muestra el resultado en la consola (y en `%LOCALAPPDATA%\ColibriIMG\logs\update_check.txt`); código 0 si la comprobación tuvo éxito |
| `ColibriIMG.exe --update` | Comprueba, descarga y aplica la actualización disponible; si ya está al día lo indica y termina |

`--uninstall` **nunca** borra tus imágenes, tus ajustes ni tu elección de aplicación
predeterminada (`UserChoice`) y solo borra la carpeta de instalación si queda vacía. También está
en ⚙ → *Integración con Windows…* → **Desinstalar**. Como es una aplicación de ventana, desde
PowerShell hay que esperarla: `Start-Process -Wait -PassThru .\ColibriIMG.exe --install`. El
resultado queda en `%LOCALAPPDATA%\ColibriIMG\logs\install.log`.

### Requisitos

- Windows 10 u 11 de **64 bits (x64)**. Para ARM64: `rustup target add aarch64-pc-windows-msvc` y
  `cargo build --release --target aarch64-pc-windows-msvc` (la configuración de
  `.cargo/config.toml` ya enlaza el CRT de forma estática; no se ha probado en ARM).
- Windows 10/11 con DirectX 12 (hardware), OpenGL o DirectX 12 por software (WARP, incluido en
  el sistema). El motor hardware fuerza DX12 para evitar cuelgues con drivers Vulkan/GL defectuosos.
- Todo lo necesario va dentro del `.exe` (logo, icono, fuentes); no escribe junto al `.exe`.
  Ajustes en `%APPDATA%\ColibriIMG`, cachés e informes en `%LOCALAPPDATA%\ColibriIMG`.

## Actualizaciones

La aplicación se actualiza desde las releases de GitHub (`yassercu/colibri-img`):

- **Comprobación diaria automática**: al arrancar y cada 24 horas consulta la última release.
  El resultado se muestra siempre con un aviso (versión al día, actualización disponible o error).
- **Comprobación manual**: botón **Buscar actualizaciones** en ⚙ y en *Acerca de* (`F2`).
- Si hay una versión más nueva, se propone actualizar con un diálogo **"Nueva versión
  disponible"** (`vActual → vNueva`). Al aceptar, se descarga el nuevo `ColibriIMG.exe` en segundo
  plano (sin bloquear la interfaz) y, al terminar, un script sustituye el ejecutable y relanza la
  aplicación actualizada. No requiere administrador.
- La fecha de la última comprobación se guarda en `settings.json` (`last_update_check`), de modo
  que no se repite la consulta hasta el día siguiente.

## Formatos admitidos

Colibri IMG abre más de 40 extensiones de imagen. La tabla completa y los decodificadores viven en
`src/formats.rs` (fuente única para la navegación, los diálogos, la exportación y la integración
con Windows).

| Grupo | Extensiones | Cómo se decodifica | Exportar |
|---|---|---|---|
| Raster clásicos | `png` `jpg` `jpeg` `jfif` `webp` `bmp` `gif` `tif` `tiff` `ico` | crate `image` (JPEG por la ruta rápida `zune-jpeg`) | PNG, JPG, WebP, BMP, TIFF |
| Otros raster | `tga` `pnm` `pbm` `pgm` `ppm` `pam` `qoi` `ff` `farbfeld` `hdr` `exr` `dds` | crate `image` | TGA, QOI, PPM (P6); el resto solo lectura |
| JPEG XL | `jxl` | `jxl-oxide` (puro Rust), con respaldo WIC | solo lectura |
| SVG | `svg` `svgz` | `resvg` + `usvg` + `tiny-skia`; tamaño intrínseco o 1024 px, conserva transparencia | solo lectura |
| Photoshop | `psd` | crate `psd`: combina las capas visibles sobre el compuesto | solo lectura |
| RAW de cámara | `dng` `cr2` `cr3` `nef` `arw` `orf` `rw2` `raf` `pef` `srw` | `rawloader` + demosaico bilineal; CR3 y cámaras no reconocidas: extensión RAW de Windows y, si no, la vista previa JPEG embebida más grande | solo lectura |
| AVIF | `avif` | `oxideav-avif` (AV1 puro en Rust), con respaldo WIC | solo lectura |
| HEIC/HEIF | `heic` `heif` | Windows Imaging Component | solo lectura |
| JPEG XR | `jxr` `wdp` `hdp` | Windows Imaging Component | solo lectura |
| Metarchivos | `wmf` `emf` | crate `metafile` (WMF/EMF/EMF+ → SVG) y rasterizado con `resvg` | solo lectura |
| Cursores | `cur` | Windows Imaging Component | solo lectura |

Notas:

- **Animaciones** (GIF, WebP, APNG, AVIF animado…): se muestra el primer fotograma.
- **Orientación EXIF**: se aplica en JPEG, WebP y TIFF (y en TIFF/RAW vía sus etiquetas); en los
  formatos WIC (HEIC/HEIF, JPEG XR, CUR…) se lee `System.Photo.Orientation` y se gira o voltea.
- **HEIC/HEIF** necesita los códecs de Windows: «Extensiones de imagen HEIF» y «Extensiones de
  vídeo HEVC» (Microsoft Store). **JPEG XR** y **CUR** usan el códec integrado de Windows. Si WIC
  no encuentra el códec, la aplicación muestra un error claro en español indicando qué instalar.
- **AVIF** no depende de códecs externos: se decodifica en Rust puro; si fallara, se intenta WIC
  (que requiere la «Extensión de vídeo AV1»).
- **RAW**: las fotos se revelan con niveles negro/blanco, balance de blancos, curva sRGB y
  demosaico bilineal; se limita la memoria (150 Mpx) y nunca se usa `unwrap` con datos del
  archivo. `rawloader` no soporta Canon CR3: para `.cr3` se intenta la extensión RAW de Windows y,
  si no está, se muestra la vista previa JPEG embebida del propio archivo.
- **DDS**: la crate `image` solo decodifica texturas comprimidas DXT1/DXT3/DXT5 (BC1–BC3).
- **Límites de memoria**: 4 GB para la crate `image`, 512 MB en HDR/EXR, 150 Mpx en
  RAW/PSD/JXL/AVIF/WIC y 8192 px de lado (64 Mpx) al rasterizar SVG. Los errores de archivos
  dañados o demasiado grandes se muestran en español sin cerrar la aplicación.
- La ayuda (`F1`) incluye la lista resumida de formatos.

### Solución de problemas

**Si no aparece ninguna ventana** (el proceso sigue en el Administrador de tareas):

1. Ejecuta **`ColibriIMG-modo-seguro.cmd`** desde la carpeta donde descomprimiste el zip (o
   `ColibriIMG.exe --safe`). Fuerza el motor por software WARP y suele resolver el problema.
2. Revisa **`%LOCALAPPDATA%\ColibriIMG\logs\startup.log`**. Se escribe **siempre**, desde la
   primera línea de `main`, con la versión, la arquitectura, el build de Windows, los argumentos y
   cada etapa (`cadena de motores`, `antes de run_native`, `ventana creada`, `primer frame pintado`).
   - Si contiene `cuelgue detectado antes del primer frame con motor X`, el watchdog relanzó
     automáticamente la aplicación con el siguiente motor de la cadena.
   - Si contiene `ventana creada` pero no `primer frame pintado`, el cuelgue ocurre ya dentro del
     bucle de la interfaz.
3. Ejecuta `ColibriIMG.exe --diagnostico` para generar `diagnostico.txt` con el sistema, los
   motores probados y el contenido de los logs; envíalo si necesitas ayuda.
4. **Si `startup.log` NO existe**, Windows (SmartScreen/Defender) o tu antivirus bloqueó el
   archivo **antes de que se ejecutara**. Haz clic derecho en `ColibriIMG.exe` → Propiedades →
   pestaña General → **Desbloquear** → Aplicar, o permite el archivo en Defender, y vuelve a
   intentarlo. Un exe descargado de GitHub no está firmado y Windows puede advertirlo.

Si la aplicación muestra un cuadro de error, el motivo también queda en
`%LOCALAPPDATA%\ColibriIMG\logs\crash.log`. La cadena de arranque es **DX12 hardware (`wgpu`) →
OpenGL (`glow`) → DX12 software (`wgpu-warp`)**; un watchdog de 12 s detecta cuelgues sin ventana
y salta al siguiente motor. El motor que funcionó se recuerda en
`%LOCALAPPDATA%\ColibriIMG\renderer.txt`.

| Variable de entorno | Para qué |
|---|---|
| `COLIBRI_RENDERER=glow` (o `wgpu-warp`, `wgpu`; admite lista `wgpu-warp,glow`) | Forzar el motor gráfico; `wgpu` restablece el recordado |
| `COLIBRI_LOG=1` | Añade líneas de detalle a `startup.log` (las líneas mínimas se escriben siempre) |
| `COLIBRI_NO_INSTALL=1` | No ofrecer la instalación |
| `COLIBRI_TRACE=1` | Tiempos de carga en `stderr` |
| `COLIBRI_TEST_HANG=1` | Prueba/soporte: acorta el watchdog a 250 ms para simular un cuelgue |
## Modos

- **Vista** (por defecto): la imagen ocupa casi toda la ventana. Una barra flotante con iconos
  (anterior, siguiente, contador, ajustar/100 %, galería, editar y ajustes ⚙) se atenúa tras 3 s sin
  mover el ratón y reaparece al moverlo.
- **Edición**: barra superior de herramientas, panel lateral de propiedades (colapsable) y barra
  inferior con deshacer, rehacer, copiar, formato, guardar, guardar como y cancelar.

## Ventana sin barra de título

La ventana no usa la barra nativa de Windows. El título («Colibri IMG · archivo», con el logo) flota
arriba a la izquierda y los botones minimizar / maximizar-restaurar / cerrar (rojo al pasar el
ratón) arriba a la derecha. En modo Vista se atenúan junto con la barra tras 3 s de inactividad.

- Arrastrar el título o cualquier zona libre de la franja superior mueve la ventana; doble clic
  la maximiza o restaura.
- Se redimensiona desde los 4 bordes y las 4 esquinas.
- En Edición los botones de ventana van en el extremo derecho de la barra de herramientas.
- `F11` (pantalla completa) oculta título y botones.

## Clic derecho

- **Sobre la imagen (modo Vista)**: copiar imagen o ruta, abrir con… (selector de Windows),
  mostrar en el Explorador, **Señalizar** (flecha, rectángulo, elipse, línea, lápiz, resaltador,
  texto), recortar, redimensionar, girar y voltear, guardar como / convertir formato,
  propiedades, galería, pantalla completa e integración con Windows. Las acciones de edición
  abren el modo Edición con la herramienta ya elegida; girar y voltear quedan pendientes de
  guardar. En modo Edición no se abre este menú.
- **Sobre una miniatura (galería)**: abrir, copiar, copiar ruta, abrir con…, mostrar en el
  Explorador, guardar como… (convierte sin abrir la imagen) y propiedades.

## Esc

Cada pulsación hace solo lo primero que corresponda: cerrar el menú o diálogo abierto → cancelar
la herramienta o selección en curso (Edición) → salir de Edición (pregunta si hay cambios sin
guardar, nunca los pierde) → volver de la galería a la vista → salir de pantalla completa →
**cerrar la ventana** (modo Vista).

Al salir de Edición con cambios pendientes se pregunta si guardar, descartar o seguir editando.
Las flechas navegan en ambos modos; en Edición avisan antes si hay cambios sin guardar.

## Atajos

| Tecla | Acción |
|---|---|
| `E` | Entrar o salir del modo Edición |
| `Esc` | Cierra menú o diálogo; cancela; Edición/galería → Vista; en Vista cierra la ventana |
| `H` | Ocultar o mostrar la barra flotante (modo Vista) |
| `← / →`, `Inicio / Fin` | Imagen anterior / siguiente, primera / última |
| `G` | Alternar visor y galería |
| `+` / `-`, `0`, `1` | Zoom, ajustar a ventana, tamaño real |
| `Ctrl+O` | Abrir imagen |
| `Ctrl+C` | Copiar la imagen (con anotaciones) |
| `Ctrl+Mayús+C` | Copiar la ruta del archivo |
| `Ctrl+R` | Girar 90° a la derecha (en Vista; entra en Edición) |
| `Ctrl+E` | Abrir con… (selector de Windows) |
| Clic derecho | Menú contextual de la imagen o miniatura |
| `F11` | Pantalla completa |
| `F1` | Ayuda de atajos y formatos admitidos |

Solo en Edición:

| Tecla | Acción |
|---|---|
| `V A R O L P M T` | Seleccionar, flecha, rectángulo, elipse, línea, lápiz, resaltador, texto |
| `C` | Recortar (`Enter` aplica) |
| `Ctrl+←` / `Ctrl+→` | Girar 90° |
| `Mayús+H` / `Mayús+V` | Voltear horizontal / vertical |
| `Ctrl+R` | Redimensionar (px, cm, % y DPI); en Vista, girar a la derecha |
| `Ctrl+Z`, `Ctrl+Y` | Deshacer, rehacer |
| `Ctrl+S`, `Ctrl+Mayús+S` | Guardar, guardar como |
| `Supr` | Eliminar la anotación seleccionada |

> La elipse pasó de `E` a `O` para reservar `E` al cambio de modo.

## Posición de la barra flotante

Se elige en el menú ⚙ (Arriba, Abajo, Izquierda, Derecha) o arrastrando el asa de puntos de la
barra hasta un borde: una guía muestra dónde se anclará. En los laterales la barra es vertical.

## Ajustes

Se guardan en `%APPDATA%\ColibriIMG\settings.json`: tema claro/oscuro, posición de la barra,
autoocultado, tamaño de miniaturas y calidad JPEG. Si el archivo no es válido se usan los valores
por defecto y se avisa.

## Integración con Windows

En el menú ⚙ de la barra flotante, **Integración con Windows…** abre un diálogo con:

- **Añadir al menú contextual de imágenes**: instala (o quita) «Abrir con Colibri IMG» en el clic
  derecho de todas las extensiones admitidas (PNG, JPG, WebP, GIF, TIFF, SVG, PSD, RAW, AVIF,
  HEIC, JXL, WMF/EMF…) y registra la app en «Abrir con». El estado inicial se lee del registro. Si
  moviste el programa, las entradas apuntan a la ruta vieja: aparece **Actualizar rutas** (o pulsa
  de nuevo el botón de predeterminada).
- **Establecer como predeterminada para imágenes**: registra todo lo anterior y abre la
  Configuración de Windows en la página de Colibri IMG. Windows 10/11 **no permite** fijar la app
  predeterminada desde un programa (la elección del usuario está protegida), así que Windows pedirá
  que confirmes el cambio. Si no puede abrir la página de la app, abre la lista general de
  *Aplicaciones predeterminadas*: busca «Colibri IMG» y elígela para cada tipo de imagen.
- Aviso visible si el programa se ejecuta desde una carpeta temporal o de compilación (`target`):
  la asociación apuntaría a esa ruta. Usa **Instalar en mi cuenta** (copia el programa a tu carpeta de usuario).

Todo se escribe solo en `HKCU\Software` (sin administrador):

| Clave (bajo `HKCU\Software`) | Para qué |
|---|---|
| `Classes\ColibriIMG.Image` (+ `DefaultIcon`, `shell\open\command`) | ProgID «Imagen de Colibri IMG» |
| `Classes\.ext\OpenWithProgids` (valor `ColibriIMG.Image`) | Aparece en «Abrir con» |
| `Classes\SystemFileAssociations\image\shell\ColibriIMG` y `...\.<ext>\shell\ColibriIMG` (una por cada extensión admitida) | Menú contextual clásico |
| `Classes\Applications\ColibriIMG.exe` | Nombre, icono y comando para «Abrir con» |
| `ColibriIMG\Capabilities` y `RegisteredApplications\ColibriIMG` | Aplicaciones predeterminadas |

Al desinstalar solo se borra lo anterior (los valores `ColibriIMG` y `ColibriIMG.Image` dentro de
claves compartidas, sin borrar esas claves); nunca se tocan claves ajenas ni `UserChoice`. En
Windows 11 el elemento aparece en el menú clásico («Mostrar más opciones», Mayús+F10).

## Rendimiento y caché

Abrir y navegar nunca bloquea la interfaz: todo el trabajo pesado va a hilos de fondo y la
interfaz solo sube a la GPU píxeles ya preparados.

- **Vista previa primero.** Cada imagen se decodifica una sola vez en un hilo de fondo; justo
  después se reduce (remuestreador SIMD `fast_image_resize`) al tamaño de la ventana (entre 1600 y
  3072 px de lado largo), se premultiplica el alfa y se envía *antes* que la imagen completa. La
  interfaz solo llama a `load_texture`. Mientras llega la completa se puede ver, hacer zoom y
  navegar; las acciones que editan, guardan o copian esperan a la completa y avisan.
- **Textura nítida bajo demanda.** Al acercar más allá de la resolución de la vista previa (por
  ejemplo 100 %), un hilo de fondo prepara la textura a tamaño completo (hasta 8192 px o el límite
  de la GPU) y se sustituye sin parpadeo. Al volver a «ajustar» se recupera la vista previa.
- **Precarga y cachés acotadas.** Con la imagen actual en pantalla se precargan en segundo plano
  las vecinas (dos en la dirección de avance y una detrás). Hay un hilo dedicado a la petición
  actual que nunca espera a una precarga; las precargas obsoletas se descartan y las que ya no
  interesan se abandonan antes de empezar. Cachés: texturas de vista previa (8 imágenes, 256 MB) e
  imágenes completas (8 imágenes, 384 MB); volver a una imagen reciente es instantáneo.
- **Marcador de miniatura.** Si hay una miniatura en la caché de disco, se pinta estirada hasta
  que llega la vista previa nítida; si no, el aviso «Cargando…».
- **Miniaturas en disco.** La galería guarda cada miniatura (PNG de 256 px) en
  `%LOCALAPPDATA%\ColibriIMG\thumbs`, con clave = ruta + tamaño + fecha de modificación + lado, de
  modo que editar el archivo la invalida. Una entrada corrupta se descarta y se regenera; al pasar
  de 256 MB se borran las más antiguas hasta 192 MB. Los JPEG se decodifican con IDCT reducida
  (`zune-jpeg`, 1/8).
- **JPEG.** Se decodifica con `zune-jpeg` directamente a RGBA (sin pasos intermedios, orientación
  EXIF incluida). Se midió la IDCT reducida (escalas `n/8`) para las vistas previas y **no
  compensa**: solo 1/8 es algo más rápida que la decodificación completa con SIMD (64 frente a
  76 ms en 24 MP) y 1/2 ya tarda ~120 ms, así que solo se usa en miniaturas.

### Medir

`COLIBRI_TRACE=1` escribe en `stderr` los milisegundos de cada etapa (lectura, decodificación,
reducción, subida de textura, tiempo hasta el primer fotograma con imagen y fotogramas lentos):

```
set COLIBRI_TRACE=1
ColibriIMG.exe C:\fotos\imagen.jpg 2> traza.txt
```

Benchmark con imágenes sintéticas (JPEG 6000×4000 y 4000×3000, PNG 4000×3000; compara con el
pipeline de la 0.3.0):

```
cargo test --release bench_ -- --ignored --nocapture --test-threads=1
```

Cifras de referencia (Ryzen AI 7 350, mediana de 5): JPEG de 24 MP, decodificación 92 ms + 17 ms
de conversión **en el hilo de la interfaz** antes; ahora ~98 ms hasta tener la vista previa lista
en un hilo de fondo y 0 ms de conversión en la interfaz. En uso real, con la precarga, pasar a la
imagen siguiente se pinta en < 1 ms. Miniatura de un JPEG de 24 MP: 120 ms → 66 ms generada y
0,35 ms desde la caché de disco.

## Desarrollo

```
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

Comprobar que el ejecutable no depende del runtime de Visual C++ (lista sus DLL importadas):

```powershell
powershell -File scripts\list-imports.ps1 target\release\colibri-img.exe
```
