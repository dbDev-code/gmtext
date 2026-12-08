<div align="center">
  <img src="assets/icons/gmtext.png" alt="Gmtext" width="72" height="72" />
  <h1>Gmtext</h1>
  <p><strong>Fast native text editor &amp; huge-file viewer</strong><br>Built with Rust and GPUI — instant editing, hot-exit drafts, built-in diff, and effortless GB-scale log &amp; Markdown viewing.</p>
  <p>
    <img src="https://img.shields.io/badge/Platform-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-242424?style=flat-square&labelColor=161616" alt="Platform: Windows, macOS, Linux" height="20">
    <img src="https://img.shields.io/badge/License-MIT-242424?style=flat-square&labelColor=161616" alt="License: MIT" height="20">
  </p>

[中文](README.md) · English · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md)

</div>

<p align="center">
  <img src="assets/screenshots/welcome.png" alt="Welcome view and quick entry points" width="100%">
</p>

## Highlights

<p align="center">
  <img src="assets/screenshots/settings.png" alt="Six-section settings modal with live search" width="49%">
  <img src="assets/screenshots/diff-view.jpg" alt="Side-by-side text diff with overview ruler" width="49%">
</p>
<p align="center">
  <img src="assets/screenshots/markdown-preview.png" alt="Gmtext Markdown preview" width="49%">
  <img src="assets/screenshots/csv-table.png" alt="Virtualized CSV and TSV table preview" width="49%">
</p>

- **Instant Editing & Hot Exit**: Plain text and `.md` files up to 10 MiB open in the native GPU Rope editor with CJK/IME input, undo/redo, auto-pairs, find & replace (`Ctrl+H`), and atomic saves preserving encoding and CRLF/LF. Unsaved buffers and untitled drafts persist silently across restarts, with non-blocking conflict bars if disk files change externally.
- **Built-in Text & Git Diff**: Sidebar Git panel with auto-refresh, stage/unstage, discard, and per-hunk revert alongside file-tree status badges and editor gutter change bars. The syntax-highlighted diff view supports side-by-side/inline layouts, word-level emphasis, overview ruler, draggable split divider, `F7` / `Shift+F7` navigation, and one-click jump to source.
- **Instant GB-Scale Viewing**: Files above 4 MiB switch automatically to read-only zero-copy `mmap` with synchronous 4 MiB first-screen indexing, cancellable 8 MiB background chunking, 16 KiB UTF-8-safe long-line segmentation, encoding auto-detection, and streaming plain/regex search.
- **Markdown, Tables & Images**: Live-synced Source, Preview, and Split modes for `.md` up to 10 MiB (YAML frontmatter, Mermaid, LaTeX), read-only JSON pretty-printing, virtualized CSV/TSV selection and search, and standalone raster/SVG zoomable image preview.
- **Native Desktop & 4 Themes**: Chrome-style draggable tabs, command palette, gutter bookmarks, file tree, and outline, paired with Notion, Vercel, Airbnb, and SpaceX light/dark themes plus Chinese/English/Japanese UI. Supports GitHub Release update checks with SHA-256 verified in-app updates, and Windows adds system tray, `HKCU` file associations, and single-instance IPC.

## Build from Source

Requires stable Rust (`edition = "2024"`, verified on Rust 1.99+). See [CONTRIBUTING.md](CONTRIBUTING.md) for OS dependencies and full test commands.

```bash
cargo build --release
cargo run --release -- path/to/file.md
```

## Key Shortcuts

`Ctrl` maps to `Cmd` on macOS. See [docs/shortcuts.md](docs/shortcuts.md) for the full list.

| Shortcut | Action |
| --- | --- |
| `Ctrl+O` | Open File |
| `Ctrl+N` | New Untitled Draft |
| `Ctrl+S` / `Ctrl+Shift+S` | Save / Save As |
| `Ctrl+F` / `Ctrl+H` | Find / Find & Replace |
| `Alt+D` / `Ctrl+Shift+D` | Compare with Saved / New Diff Tab |
| `F7` / `Shift+F7` | Next / Previous Diff Hunk |
| `Ctrl+P` / `Ctrl+Shift+P` | Quick Open / Command Palette |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Source / Preview / Split |
| `Alt+Z` / `Ctrl+,` | Word Wrap / Settings |

## Documentation & License

- [Architecture](docs/architecture.md) — Thread model, core invariants, and safety limits
- [Shortcuts](docs/shortcuts.md) — Full shortcut reference and word-wrap behavior
- [Contributing](CONTRIBUTING.md) — Prerequisites, local checks, and Git hooks
- [Changelog](CHANGELOG.md) · [中文日志](CHANGELOG.zh.md)
- [MIT License](LICENSE)
