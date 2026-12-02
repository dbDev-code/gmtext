# Gmtext

[中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · Español

**Lector y editor de escritorio de alto rendimiento construido en Rust y GPUI para texto enorme, registros, datos estructurados, Markdown e imágenes: pinta la primera pantalla al momento y por defecto no modifica el archivo origen.**

Gmtext aísla la E/S de archivos, la indexación, la búsqueda, la inicialización de resaltado de sintaxis, el análisis de Markdown/CSV/JSON y la decodificación de imágenes en hilos en segundo plano, dejando el hilo de interfaz dedicado al diseño virtualizado y la interacción. La interfaz está en chino simplificado, English y japonés, con detección automática del idioma del sistema al primer inicio.

| ![Pantalla de bienvenida](assets/screenshots/welcome.png) | ![Tabla CSV](assets/screenshots/csv-table.png) |
| :---: | :---: |
| Pantalla de bienvenida y accesos rápidos | Tabla virtualizada CSV/TSV y aviso de truncado |
| ![JSON formateado](assets/screenshots/json-pretty.png) | ![Vista previa Markdown de Gmtext](assets/screenshots/markdown-preview.png) |
| Formateo JSON de solo lectura y ajuste por fragmentos | Vista previa Markdown de Gmtext (Frontmatter y LaTeX) |

## Capacidades

- **Texto y registros enormes.** Los archivos de hasta 4 MiB se cargan en memoria y los mayores se mapean en solo lectura con `mmap`; los primeros 4 MiB se indexan síncronamente y el resto avanza en bloques cancelables de 8 MiB. El ajuste de línea está activado de forma predeterminada, las líneas de más de 16 KiB se dividen en límites UTF-8, la codificación se detecta automáticamente y la búsqueda normal o regex en segundo plano puede cancelarse.
- **Datos estructurados.** Los archivos `.json` de hasta 5 MiB ofrecen alternancia de solo lectura `Raw` / `Pretty` en la barra superior con ajuste de línea fragmentado para líneas largas. Los archivos CSV y TSV de hasta 1 MiB se previsualizan en tabla virtualizada (truncada tras 1,000 filas o 128 columnas) con selección de celdas, rangos o filas, resaltado y salto de búsqueda `Ctrl+F` en tabla, copia TSV con `Ctrl+C` y `Ctrl+A`.
- **Markdown e imágenes independientes.** El Markdown de hasta 10 MiB admite modos fuente, vista previa y vista dividida con sincronización bidireccional, YAML frontmatter, Mermaid, LaTeX y bloques de alerta estilo GitHub. Las imágenes independientes (raster y SVG) admiten zoom, desplazamiento y alternancia fuente/imagen para `.svg`. Las imágenes remotas `http`/`https` están desactivadas por defecto y se activan en Ajustes -> Markdown.
- **Espacio de trabajo e integración.** Incluye pestañas curvas al estilo Chrome reordenables al arrastrar, botón Inicio en la barra superior, árbol de archivos, esquema virtualizado, paleta de comandos, modal de Ajustes de 6 secciones con búsqueda en vivo, marcadores y notas en línea por archivo (`bookmarks.json`), selección por arrastre en los números de línea, restauración de sesión y cambio rápido desde el menú superior y la paleta entre temas oscuro/claro/sistema y los 4 estilos independientes Notion / Vercel / Airbnb / SpaceX. En Windows añade bandeja del sistema, asociación de archivos en `HKCU` e instancia única por tubería con nombre.
- **Edición y borradores.** Los archivos de texto y `.md` de hasta 10 MiB se abren en un editor Rope nativo con IME chino/japonés, deshacer/rehacer, indentación por bloques, pares automáticos, buscar y reemplazar (`Ctrl+H`), vista previa Markdown dividida en vivo y guardado fiel a la codificación y a CRLF. Los archivos mayores siguen en el motor `mmap` de solo lectura.
- **Hot exit y protección de conflictos.** Al cerrar la ventana se conservan en silencio los borradores sin guardar (incluidas las pestañas sin título) y se restauran al siguiente inicio. Al cerrar una pestaña modificada se pregunta Guardar / No guardar / Cancelar. Si el archivo cambia en disco aparece una barra de conflicto no bloqueante con ver Diff, sobrescribir o descartar y recargar.
- **Diff de texto.** Comparar con lo guardado admite vista en paralelo o unificada, resaltado por palabra, navegación con `F7` / `Shift+F7`, restauración de un bloque y descartar todo. Las pestañas Diff independientes comparan dos archivos locales, el portapapeles o dos paneles pegados libremente.

## Arquitectura

El motor central (`src/engine/`, `src/markdown/`) no depende de GPUI y se prueba de forma independiente; la capa de interfaz (`src/ui/`) solo renderiza instantáneas asíncronas. Consulta [Arquitectura](docs/architecture.md) para ver todas las invariantes.

```text
┌──────────────────────────────────────────────────────────────────────┐
│ GPUI UI Thread (src/ui/)                                             │
│   shell/          : GmtextApp, header, tabs, sidebar, palette, tray  │
│   document/       : text_viewport, markdown_view, table_view, image  │
│   settings_modal/ : 6-section settings dialog with live search       │
│   styles/         : Notion, Vercel, Airbnb, SpaceX (light & dark)    │
└───────────────────────────────┬──────────────────────────────────────┘
                                │ async jobs / cancellable workers
┌───────────────────────────────▼──────────────────────────────────────┐
│ Pure-Rust Core (no GPUI dependency, unit-tested headless)            │
│   src/engine/   : mmap/in-mem, index, search, highlight, JSON/CSV    │
│   src/markdown/ : pulldown-cmark, Mermaid, LaTeX, image safety gate  │
└──────────────────────────────────────────────────────────────────────┘
```

### Límites y garantías

| Mecanismo | Límite y salvaguarda |
| --- | --- |
| Almacenamiento híbrido | `<= 4 MiB` en memoria `Arc<[u8]>`, `> 4 MiB` con `mmap` en solo lectura; primeros 4 MiB síncronos y bloques de 8 MiB |
| Índice disperso de líneas | `CHECKPOINT_STRIDE = 64` guarda un desplazamiento cada 64 líneas para saltos aleatorios con memoria mínima |
| Líneas largas y portapapeles | Las líneas de más de `16 KiB` se segmentan en límites UTF-8; la copia se limita a `32 MiB` para evitar picos |
| Límites de vista previa | Vista previa Markdown `10 MiB`, formateo JSON `5 MiB`, tabla CSV/TSV `1 MiB` (`1,000` filas / `128` columnas) |
| Puerta de seguridad de imagen | Decodificación previa a GPUI `img`: máx. `20 MiB`, lado `8192 px`, `16M` px, SVG `512 KiB`; muestra marcador si falla |
| Protección de análisis y rutas | Anidamiento Markdown/matemático limitado a 32 niveles (pila de 8 MiB en Windows); bloquea UNC, `\\?\` y `file://host/` |

## Compilación

Necesita Rust estable (`edition = "2024"`, verificado en 1.99 y posteriores). Windows necesita MSVC y el Windows SDK, macOS necesita Xcode Command Line Tools, y las dependencias de Linux están en [Contribuir](CONTRIBUTING.md).

```bash
cargo build --release
cargo run --release -- path/to/file.md
```

Los comandos completos de comprobación y de referencia están en [Contribuir](CONTRIBUTING.md).

## Atajos

En macOS, el `Ctrl` de esta lista es `Cmd`. La lista completa está en [Atajos de teclado](docs/shortcuts.md).

| Atajo | Acción |
| --- | --- |
| `Ctrl+O` | Abrir archivo |
| `Ctrl+N` | Nuevo borrador sin título |
| `Ctrl+S` / `Ctrl+Shift+S` | Guardar / Guardar como |
| `Ctrl+H` / `Alt+D` | Buscar y reemplazar / Comparar con lo guardado |
| `F7` / `Shift+F7` | Siguiente / anterior cambio de Diff |
| `Ctrl+F` | Buscar |
| `Ctrl+P` / `Ctrl+Shift+P` | Apertura rápida / paleta de comandos |
| `Alt+Z` | Alternar ajuste de línea |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Fuente / vista previa / dividida |
| `Ctrl+,` | Ajustes |
| `F2` / `Shift+F2` | Siguiente / anterior marcador |

## Documentación

- [Arquitectura](docs/architecture.md)
- [Atajos de teclado](docs/shortcuts.md)
- [Contribuir](CONTRIBUTING.md)
- [Registro de cambios](CHANGELOG.md) · [Registro en chino](CHANGELOG.zh.md)

## Licencia

[MIT](LICENSE)
