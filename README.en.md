# Gmtext

[中文](README.md) · English · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md)

**A read-only viewer for very large text and Markdown: first screen is fast, memory stays low, and scrolling and search stay smooth.**

Gmtext is a desktop reader built with Rust and GPUI. It does not rewrite your files. Normal Markdown opens in preview and renders Mermaid, LaTeX, and GitHub-style alerts. The UI is Simplified Chinese, English, and Japanese.

## What you get

- **Huge files.** Small files load into memory; larger files are mapped read-only. The first screen paints first, and the rest of the index is built in the background. Word wrap is on by default. Lines that are too long are split on character boundaries so you can scroll the whole line.
- **Encoding and search.** Encoding is detected automatically and can be switched from the status bar. Search runs in the background, can be cancelled, and supports plain text and regex.
- **Markdown preview.** Switch between source, preview, and split. Code blocks can be copied and scrolled horizontally. Local and remote images are shown; remote downloads can be turned off in settings.
- **Tabs and windows.** Open a file or a folder, with a file tree, outline, command palette, and session restore. On Windows there is also a tray icon, file association, and single-instance opening.
- **Your reading setup.** Dark, light, or follow system. Wrap, font size, and language can be changed from shortcuts, the status bar, or settings.

## Build

Needs stable Rust (`edition = "2024"`, verified on 1.99 and later). Windows needs MSVC and the Windows SDK, macOS needs Xcode Command Line Tools, and Linux dependencies are in [Contributing](CONTRIBUTING.md).

```bash
cargo build --release
cargo run --release -- path/to/file.md
```

Full check and benchmark commands are in [Contributing](CONTRIBUTING.md).

## Shortcuts

On macOS, `Ctrl` in this list is `Cmd`. The full list is in [Keyboard shortcuts](docs/shortcuts.md).

| Shortcut | Action |
| --- | --- |
| `Ctrl+O` | Open file |
| `Ctrl+F` | Search |
| `Alt+Z` | Toggle word wrap |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Source / preview / split |
| `Ctrl+,` | Settings |
| `F2` / `Shift+F2` | Next / previous bookmark |

## Docs

- [Architecture](docs/architecture.md)
- [Keyboard shortcuts](docs/shortcuts.md)
- [Contributing](CONTRIBUTING.md)
- [Changelog](CHANGELOG.md)

## License

[MIT](LICENSE)
