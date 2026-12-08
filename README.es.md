<div align="center">
  <img src="assets/icons/gmtext.png" alt="Gmtext" width="72" height="72" />
  <h1>Gmtext</h1>
  <p><strong>Editor de texto nativo ultrarrápido y visor de archivos gigantes</strong><br>Renderizado nativo con Rust y GPUI: edición instantánea, borradores Hot Exit, Diff integrado y apertura fluida de logs y Markdown de varios GB.</p>
  <p>
    <img src="https://img.shields.io/badge/Platform-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-242424?style=flat-square&labelColor=161616" alt="Platform: Windows, macOS, Linux" height="20">
    <img src="https://img.shields.io/badge/License-MIT-242424?style=flat-square&labelColor=161616" alt="License: MIT" height="20">
  </p>

[中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · Español

</div>

<p align="center">
  <img src="assets/screenshots/welcome.png" alt="Pantalla de bienvenida y accesos rápidos" width="100%">
</p>

## Características principales

<p align="center">
  <img src="assets/screenshots/settings.png" alt="Modal de configuración de 6 secciones con búsqueda en vivo" width="49%">
  <img src="assets/screenshots/diff-view.jpg" alt="Comparación Diff en paralelo con regla de resumen" width="49%">
</p>
<p align="center">
  <img src="assets/screenshots/markdown-preview.png" alt="Vista previa de Markdown en Gmtext" width="49%">
  <img src="assets/screenshots/csv-table.png" alt="Vista previa de tabla CSV y TSV virtualizada" width="49%">
</p>

- **Edición instantánea y Hot Exit**: Los archivos de texto y `.md` de hasta 10 MiB usan el editor Rope nativo en GPU con IME CJK, deshacer/rehacer, autocompletado de pares, buscar y reemplazar (`Ctrl+H`) y guardado atómico conservando codificación y CRLF/LF. Los borradores sin guardar persisten al cerrar la ventana y los cambios externos muestran una barra de conflicto no bloqueante.
- **Diff integrado de texto y Git**: Panel lateral de Git con actualización automática, stage/unstage, descartar y reversión por bloques, junto con insignias en el árbol de archivos y barras de cambio en el margen del editor. La vista Diff con resaltado sintáctico ofrece modo paralelo/unificado, énfasis por palabras, regla lateral, divisor arrastrable, `F7` / `Shift+F7` y salto al archivo fuente.
- **Archivos gigantes al instante**: Por encima de 4 MiB cambia automáticamente a `mmap` de solo lectura sin copias, con indexación síncrona de los primeros 4 MiB, fragmentación en segundo plano cancelable de 8 MiB, segmentación UTF-8 segura para líneas > 16 KiB, detección de codificación y búsqueda literal/regex.
- **Markdown, tablas e imágenes**: Sincronización en tiempo real entre Código, Vista previa y Dividida hasta 10 MiB (frontmatter YAML, Mermaid, LaTeX), formato JSON de solo lectura, tablas CSV/TSV virtualizadas con selección/búsqueda y visor de imágenes ráster/SVG con zoom.
- **Escritorio nativo y 4 temas**: Pestañas arrastrables estilo Chrome, paleta de comandos, marcadores en margen, árbol de archivos y esquema, con temas claro/oscuro Notion, Vercel, Airbnb y SpaceX e interfaz en chino/inglés/japonés, además de comprobación y actualización integrada desde GitHub Release con verificación SHA-256. Windows incluye bandeja del sistema, asociaciones `HKCU` e instancia única.

## Compilar desde el código fuente

Requiere Rust estable (`edition = "2024"`, verificado en Rust 1.99+). Consulta [CONTRIBUTING.md](CONTRIBUTING.md) para ver las dependencias del sistema y todos los comandos de prueba.

```bash
cargo build --release
cargo run --release -- path/to/file.md
```

## Atajos principales

En macOS, `Ctrl` equivale a `Cmd`. Consulta la lista completa en [docs/shortcuts.md](docs/shortcuts.md).

| Atajo | Acción |
| --- | --- |
| `Ctrl+O` | Abrir archivo |
| `Ctrl+N` | Nuevo borrador sin título |
| `Ctrl+S` / `Ctrl+Shift+S` | Guardar / Guardar como |
| `Ctrl+F` / `Ctrl+H` | Buscar / Reemplazar |
| `Alt+D` / `Ctrl+Shift+D` | Comparar con guardado / Nueva pestaña Diff |
| `F7` / `Shift+F7` | Siguiente / Anterior bloque Diff |
| `Ctrl+P` / `Ctrl+Shift+P` | Apertura rápida / Paleta de comandos |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Código / Vista previa / Dividida |
| `Alt+Z` / `Ctrl+,` | Ajuste de línea / Configuración |

## Documentación y licencia

- [Arquitectura](docs/architecture.md) — Diagrama por capas, invariantes y límites de seguridad
- [Atajos de teclado](docs/shortcuts.md) — Referencia completa y ajuste de línea
- [Contribuir](CONTRIBUTING.md) — Requisitos, comprobaciones locales y Git hooks
- [Historial de cambios](CHANGELOG.md) · [中文日志](CHANGELOG.zh.md)
- [Licencia MIT](LICENSE)
