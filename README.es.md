# Gmtext

[中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · Español

**Un visor de solo lectura para texto y Markdown muy grandes: la primera pantalla es rápida, la memoria se mantiene baja, y el desplazamiento y la búsqueda siguen siendo fluidos.**

Gmtext es un visor de escritorio hecho con Rust y GPUI. No reescribe tus archivos. El Markdown habitual se abre en vista previa y renderiza Mermaid, LaTeX y bloques de alerta al estilo GitHub. La interfaz está en chino simplificado, English y japonés.

## Qué puedes hacer

- **Archivos enormes.** Los archivos pequeños se cargan en memoria; los grandes se asignan en solo lectura. Al abrir, primero se pinta la primera pantalla y el resto del índice se construye en segundo plano. El ajuste de línea está activado de forma predeterminada. Las líneas demasiado largas se parten en límites de carácter para que puedas desplazarte por toda la línea.
- **Codificación y búsqueda.** La codificación se detecta automáticamente y se puede cambiar desde la barra de estado. La búsqueda se ejecuta en segundo plano, se puede cancelar y admite texto normal y expresiones regulares.
- **Vista previa de Markdown.** Cambia entre fuente, vista previa y vista dividida. Los bloques de código se pueden copiar y desplazar horizontalmente. Se muestran imágenes locales y remotas; las descargas remotas se pueden desactivar en ajustes.
- **Pestañas y ventanas.** Abre un archivo o una carpeta, con árbol de archivos, esquema, paleta de comandos y restauración de sesión. En Windows también hay icono de bandeja, asociación de archivos e instancia única.
- **Tu forma de leer.** Oscuro, claro o seguir el sistema. El ajuste de línea, el tamaño de fuente y el idioma se pueden cambiar desde atajos, la barra de estado o ajustes.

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
| `Ctrl+F` | Buscar |
| `Alt+Z` | Alternar ajuste de línea |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Fuente / vista previa / dividida |
| `Ctrl+,` | Ajustes |
| `F2` / `Shift+F2` | Siguiente / anterior marcador |

## Documentación

- [Arquitectura](docs/architecture.md)
- [Atajos de teclado](docs/shortcuts.md)
- [Contribuir](CONTRIBUTING.md)
- [Registro de cambios](CHANGELOG.md)

## Licencia

[MIT](LICENSE)
