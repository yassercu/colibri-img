# Colibri IMG

Visor y editor de imágenes rápido para Windows (Rust + egui).

## Modos

- **Vista** (por defecto): la imagen ocupa casi toda la ventana. Una barra flotante con iconos
  (anterior, siguiente, contador, ajustar/100 %, galería, editar y ajustes ⚙) se atenúa tras 3 s sin
  mover el ratón y reaparece al moverlo.
- **Edición**: barra superior de herramientas, panel lateral de propiedades (colapsable) y barra
  inferior con deshacer, rehacer, copiar, formato, guardar, guardar como y cancelar.

Al salir de Edición con cambios pendientes se pregunta si guardar, descartar o seguir editando.
Las flechas navegan en ambos modos; en Edición avisan antes si hay cambios sin guardar.

## Atajos

| Tecla | Acción |
|---|---|
| `E` | Entrar o salir del modo Edición |
| `Esc` | Cancelar la acción en curso; en Edición vuelve a Vista |
| `H` | Ocultar o mostrar la barra flotante (modo Vista) |
| `← / →`, `Inicio / Fin` | Imagen anterior / siguiente, primera / última |
| `G` | Alternar visor y galería |
| `+` / `-`, `0`, `1` | Zoom, ajustar a ventana, tamaño real |
| `Ctrl+O` | Abrir imagen |
| `Ctrl+C` | Copiar la imagen (con anotaciones) |
| `F11` | Pantalla completa |
| `F1` | Ayuda de atajos |

Solo en Edición:

| Tecla | Acción |
|---|---|
| `V A R O L P M T` | Seleccionar, flecha, rectángulo, elipse, línea, lápiz, resaltador, texto |
| `C` | Recortar (`Enter` aplica) |
| `Ctrl+←` / `Ctrl+→` | Girar 90° |
| `Mayús+H` / `Mayús+V` | Voltear horizontal / vertical |
| `Ctrl+R` | Redimensionar (px, cm, % y DPI) |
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

## Desarrollo

```
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```
