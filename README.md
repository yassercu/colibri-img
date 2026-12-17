# Colibri IMG

Visor y editor de imágenes rápido para Windows (Rust + egui).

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
| `F1` | Ayuda de atajos |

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
  derecho de PNG, JPG, JPEG, WebP, BMP, GIF, TIF, TIFF e ICO, y registra la app en «Abrir con». El
  estado inicial se lee del registro. Si moviste el programa, las entradas apuntan a la ruta vieja:
  aparece **Actualizar rutas** (o pulsa de nuevo el botón de predeterminada).
- **Establecer como predeterminada para imágenes**: registra todo lo anterior y abre la
  Configuración de Windows en la página de Colibri IMG. Windows 10/11 **no permite** fijar la app
  predeterminada desde un programa (la elección del usuario está protegida), así que Windows pedirá
  que confirmes el cambio. Si no puede abrir la página de la app, abre la lista general de
  *Aplicaciones predeterminadas*: busca «Colibri IMG» y elígela para cada tipo de imagen.
- Aviso visible si el programa se ejecuta desde una carpeta temporal o de compilación (`target`):
  la asociación apuntaría a esa ruta. Copia antes `ColibriIMG.exe` a una carpeta fija.

Todo se escribe solo en `HKCU\Software` (sin administrador):

| Clave (bajo `HKCU\Software`) | Para qué |
|---|---|
| `Classes\ColibriIMG.Image` (+ `DefaultIcon`, `shell\open\command`) | ProgID «Imagen de Colibri IMG» |
| `Classes\.ext\OpenWithProgids` (valor `ColibriIMG.Image`) | Aparece en «Abrir con» |
| `Classes\SystemFileAssociations\image\shell\ColibriIMG` y `...\.webp`, `.ico`, `.tif`, `.tiff\shell\ColibriIMG` | Menú contextual clásico |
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
