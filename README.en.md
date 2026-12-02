# Gmtext

[中文](README.md) · English · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md)

**A high-performance desktop reader and editor built with Rust and GPUI for very large text, logs, structured data, Markdown, and images: renders the first screen immediately and leaves source files untouched by default.**

Gmtext isolates file I/O, indexing, search, syntax highlighter initialization, Markdown/CSV/JSON parsing, and image decoding on background threads, leaving the UI thread dedicated to virtualized layout and interaction. The interface supports Simplified Chinese, English, and Japanese, matching the OS language on first launch.

| ![Welcome Screen](assets/screenshots/welcome.png) | ![CSV Table](assets/screenshots/csv-table.png) |
| :---: | :---: |
| Welcome screen and quick actions | Virtualized CSV/TSV table and truncation notice |
| ![JSON Pretty](assets/screenshots/json-pretty.png) | ![Gmtext Markdown Preview](assets/screenshots/markdown-preview.png) |
| Read-only JSON formatting and chunked wrap | Gmtext Markdown preview (Frontmatter and LaTeX) |

## Capabilities

- **Huge text and logs.** Files up to 4 MiB load into memory and larger files map read-only via `mmap`; the first 4 MiB indexes synchronously for immediate rendering while the rest builds in cancellable 8 MiB background chunks. Word wrap is on by default, lines over 16 KiB split on UTF-8 character boundaries into scrollable virtual lines, encoding is auto-detected, and background plain/regex search can be cancelled anytime.
- **Structured data viewing.** JSON files up to 5 MiB support a read-only `Raw` / `Pretty` header toggle with chunked wrap layout for multi-KB single lines. CSV and TSV files up to 1 MiB preview in a virtualized table (truncated past 1,000 rows or 128 columns) with cell, range, and row selection, in-table `Ctrl+F` search highlighting and jumping, plus `Ctrl+C` (TSV) and `Ctrl+A`.
- **Markdown and standalone images.** Markdown up to 10 MiB supports Source, Preview, and Split modes with bidirectional scroll sync, YAML frontmatter, Mermaid, LaTeX, and GitHub-style alerts. Standalone images (raster formats and SVG) open in a zoomable, pannable viewer with `Source` / `Image` switching for `.svg`. Remote `http`/`https` images are off by default and enabled in Settings -> Markdown.
- **Workspace and platform integration.** Includes Chrome-style draggable curved tabs, header Home toggle, a file tree, virtualized outline, command palette, a 6-section Settings modal with live search, per-file line bookmarks and notes (`bookmarks.json`), gutter drag-selection, session restore, and quick switching from the header menu and command palette across Dark/Light/System themes and Notion / Vercel / Airbnb / SpaceX UI styles. Windows adds a system tray, `HKCU` file associations, and single-instance named-pipe coordination.
- **Editing and drafts.** Text and `.md` files up to 10 MiB open in a native GPU Rope editor with Chinese/Japanese IME, undo/redo, block indent, auto-pairs, find and replace (`Ctrl+H`), live Markdown split preview, and encoding/CRLF-faithful saves. Larger files stay in the read-only `mmap` engine.
- **Hot exit and conflict protection.** Closing the window silently preserves unsaved drafts (including untitled tabs) and restores them next launch. Closing a dirty tab asks Save / Don't Save / Cancel. External disk changes show a non-blocking conflict bar with diff, overwrite, and discard-and-reload actions.
- **Text diff.** Compare with saved supports side-by-side or unified layout, word-level inline highlights, `F7` / `Shift+F7` navigation, single-hunk revert, and discard-all. Standalone diff tabs compare two local files, the clipboard, or two freely pasted panes.

## Architecture

The core engine (`src/engine/`, `src/markdown/`) has zero GPUI dependencies and unit-tests headless; the UI layer (`src/ui/`) renders asynchronous snapshots on demand. See [Architecture](docs/architecture.md) for all invariants.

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

### Engineering Boundaries

| Mechanism | Threshold & Guardrail |
| --- | --- |
| Hybrid store & first screen | `<= 4 MiB` in-memory `Arc<[u8]>`, `> 4 MiB` read-only `mmap`; 4 MiB sync first screen + 8 MiB background chunks |
| Sparse line index | `CHECKPOINT_STRIDE = 64` stores one offset every 64 lines for fast random access with low memory overhead |
| Long lines & clipboard | Lines over `16 KiB` segment on UTF-8 boundaries; copies cap at `32 MiB` to prevent memory spikes |
| Preview & format caps | Markdown preview `10 MiB`, JSON pretty-print `5 MiB`, CSV/TSV table `1 MiB` (`1,000` rows / `128` columns) |
| Image safety gate | Decoded and validated before GPUI `img`: max `20 MiB`, `8192 px` edge, `16M` pixels, `512 KiB` SVG; shows placeholder otherwise |
| Parser & path guards | Markdown/math nesting capped at 32 levels (8 MiB main stack on Windows); blocks UNC, `\\?\`, and `file://host/` paths |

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
| `Ctrl+N` | New untitled draft |
| `Ctrl+S` / `Ctrl+Shift+S` | Save / Save as |
| `Ctrl+H` / `Alt+D` | Find and replace / Compare with saved |
| `F7` / `Shift+F7` | Next / previous diff hunk |
| `Ctrl+F` | Search |
| `Ctrl+P` / `Ctrl+Shift+P` | Quick open / command palette |
| `Alt+Z` | Toggle word wrap |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Source / preview / split |
| `Ctrl+,` | Settings |
| `F2` / `Shift+F2` | Next / previous bookmark |

## Docs

- [Architecture](docs/architecture.md)
- [Keyboard shortcuts](docs/shortcuts.md)
- [Contributing](CONTRIBUTING.md)
- [Changelog](CHANGELOG.md) · [中文日志](CHANGELOG.zh.md)

## License

[MIT](LICENSE)
