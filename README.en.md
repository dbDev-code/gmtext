# Gmtext

[中文](README.md)

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-Edition%202024-orange.svg)](https://www.rust-lang.org/)

**Gmtext 0.1.2 opens very large text immediately, stays low on memory, and keeps scrolling and search smooth.** It is a read-only desktop viewer built with Rust and GPUI (`gpui-pre` / `gpui-component`). Markdown preview renders Mermaid, LaTeX, and GitHub-style alerts in the app. The UI is Simplified Chinese, English, and Japanese.

## Huge files

Opens files read-only. It does not rewrite them.

- Files up to 4 MB load into memory. Larger files use a read-only `memmap2` mapping and stay in that mapping.
- A sparse line index stores one byte offset every 64 lines (`CHECKPOINT_STRIDE = 64`, scanned with `memchr`). One hundred million lines cost about 12.5 MB of index. The first 4 MB is indexed synchronously and the first screen paints at once. The rest merges in 8 MB background chunks and cancels when the tab closes.
- Word wrap is on by default. The viewport uses `gpui::list`. Turn it off with Alt+Z or the status bar; with wrap off, the viewport uses `gpui::uniform_list` and lays out only visible lines, so scrolling stays smooth.
- Lines longer than 16 KB are split on UTF-8 character boundaries into scrollable virtual lines. Scrolling shows the whole line; nothing is dropped. Copy is capped at 32 MB.

### Encoding and search

- Encoding is detected automatically and can be switched from the status bar: UTF-8, UTF-8 BOM, UTF-16 LE, UTF-16 BE, GB18030 / GBK, Shift_JIS, EUC-JP, Windows-1252.
- Search streams in the background and can be cancelled. Modes: plain, case-sensitive, and regex. Matches highlight in the viewport. `F3` / `Shift+F3` jump between them.
- Syntax highlighting covers visible lines only (`syntect` + `two-face`, 2048-line LRU), chosen from the file name, extension, or shebang. `.log` files get level and timestamp colors.
- An external change shows on the status bar; click it to reload. Tail follow reloads and scrolls to the end. `F5` reloads manually.

## Markdown

A normal `.md` file opens in preview. Settings can change that default to source or split. `Ctrl+1` / `Ctrl+2` / `Ctrl+3` switch **source / preview / split**. Split view scrolls both panes together. Preview virtualizes blocks with `gpui::list`. Past the threshold (10 MB by default, adjustable) the file opens as source, with a non-blocking control to render preview anyway.

- GFM: H1–H6, bold, italic, strikethrough, inline code, nested lists and task lists, quotes, tables, horizontal rules, and a heading outline. Headings can carry `{#anchor}`.
- Code blocks are highlighted by language and can be copied. Wide code scrolls horizontally inside the block and is not clipped by the preview.
- GitHub-style alert blocks: `[!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]`, `[!CAUTION]`.
- Local images accept relative paths, absolute paths, `file://`, HTML `<img>`, and `![[...]]`. Size, edge length, and pixel count are checked before decode. Broken, missing, or oversized images show a placeholder. `http` / `https` images, including SVG badges, download and cache in the background by default; turn that off in settings. While disabled, loading, or failed, the placeholder opens the URL in the browser.
- In-document anchors scroll in the preview. An existing local file opens in the app and scrolls to a heading anchor. A missing path shows an error. `http`, `https`, and `mailto` go to the system. Other schemes are ignored.

### Mermaid

Parsed and drawn in pure Rust. Each diagram auto-fits the reading column so the whole figure stays visible. Click the diagram or the zoom button to open a lightbox: scroll to zoom, drag to pan, and fit the window in one step. Toggle between diagram and source. An unrecognized diagram stays as source.

- Flowcharts: `flowchart` / `graph` (`LR`, `RL`, `TD`, `TB`, `BT`), with node shapes, subgraphs, edge labels, and solid, dashed, and thick arrows.
- State diagrams: `stateDiagram` / `stateDiagram-v2`.
- Sequence diagrams: `sequenceDiagram`, with participants, solid and dashed messages, self-calls, and notes.

### LaTeX

Inline math uses `$...$`. Block math uses `$$...$$`, a paragraph that is only `\[...\]`, or a fence tagged `math`, `latex`, or `tex`. Rendering covers fractions, roots, superscripts and subscripts, stacked limits on sums and limits, delimiters, matrices, and `cases`, plus common Greek letters and operators. A block formula can copy its source.

## Tabs and interface

- Multiple tabs. Drop a file or folder on the window, or pass a path on the command line. A directory opens the file tree.
- The sidebar switches between the file tree and the outline, and it collapses. A headed Markdown file opened with no folder switches the sidebar to the outline.
- `Ctrl+P` searches open tabs, recent files, and workspace files. `Ctrl+Shift+P`, `F1`, or a leading `>` opens the command palette.
- `Ctrl+G` jumps to a line. `Alt+Z` toggles word wrap. Line numbers, font size, and line height are adjustable. The status-bar line, wrap, encoding, and font size are clickable.
- Themes: dark, light, and follow system. Palettes: Charcoal, Midnight, Paper. UI languages: Simplified Chinese, English, and Japanese, applied immediately.

### Settings

`Ctrl+,`. Sections: General, Appearance, Reading & Typography, Markdown, Shortcuts & Data, About.

- Adjust the default Markdown view, preview max width, huge-Markdown threshold, remote images, and the monospace font.
- Startup can restore the last tabs, view mode, and reading position.
- Preferences are written atomically as JSON in the OS config directory. On Windows: `%APPDATA%\gmtext\Gmtext\config\config.json`.
- The welcome screen lists recent files and common shortcuts. It remembers up to 20 recent files.
- Window position and size are remembered.

## Windows

Tray, file association, and single-instance forwarding are Windows-only. Linux and macOS use the same reader and preview.

- With “minimize to tray on close” enabled, the close button stays in the notification area. The menu shows the window, opens a file, or quits. A left click brings the window forward.
- File association is under Settings → General → System integration. Extensions: `.txt`, `.log`, `.md`, `.json`, `.toml`, `.yaml`. Registration is per-user under `HKCU`. Windows still confirms the default app; Gmtext opens that settings page.
- The Explorer context menu “Open with Gmtext” is a separate switch.
- The association stores the absolute path of the running executable. Moving from `target\debug` to a release directory prompts to update that path.
- Single-instance: if Gmtext is already running, including in the tray, a later launch hands its paths to that window, opens them in a new tab or switches to the open file, and the new process exits.

## Shortcuts

On macOS, `Ctrl` in this list is `Cmd`. `Alt+Z`, `F3`, `F5`, and `Escape` stay the same. The full list is in [Keyboard shortcuts](docs/shortcuts.md).

### Open and find

| Shortcut | Action |
| --- | --- |
| `Ctrl+O` | Open file |
| `Ctrl+Shift+O` | Open folder |
| `Ctrl+P` | Quick open |
| `Ctrl+F` | Search |
| `F3` / `Shift+F3` | Next / previous match |

### View

| Shortcut | Action |
| --- | --- |
| `Ctrl+G` | Go to line |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Source / preview / split |
| `Ctrl+B` | Collapse or expand the sidebar |
| `Alt+Z` | Toggle word wrap |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Zoom in / out / reset |

### Tabs

| Shortcut | Action |
| --- | --- |
| `Ctrl+Shift+P` / `F1` | Command palette |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+W` | Close the active tab |
| `Ctrl+,` | Settings |
| `F5` | Reload |

### Selection

| Shortcut | Action |
| --- | --- |
| `Ctrl+C` | Copy selection |
| `Ctrl+A` | Select all |
| `Escape` | Close search or an overlay |

## Build and run

Requires stable Rust (`edition = "2024"`; the repo is verified on 1.99 and later) plus `clippy` and `rustfmt`. CI covers Windows, Linux, and macOS.

- Windows: Visual Studio Build Tools (MSVC and the Windows SDK).
- Linux (Debian / Ubuntu):

  ```bash
  sudo apt-get install -y \
    libxcb-shape0-dev libxcb-xfixes0-dev \
    libxkbcommon-dev libxkbcommon-x11-dev \
    libfontconfig1-dev libasound2-dev libwayland-dev
  ```

- macOS: Xcode Command Line Tools.

1. `cargo check --all-targets`
2. `cargo test --locked`
3. Optional huge-file benchmark: `cargo test --release --test huge_file_bench -- --ignored --nocapture` (about a 200 MB log and 15 MB of Markdown).
4. `cargo build --release`. The binary is `target/release/gmtext` (`gmtext.exe` on Windows).
5. `cargo run --release -- path\to\file.md`. Pass a file or a directory.

The version is the `version` field in `Cargo.toml`, and it matches the newest section of `CHANGELOG.md`. Release tags are `vX.Y.Z`.

## Docs

- [Architecture](docs/architecture.md)
- [Keyboard shortcuts](docs/shortcuts.md)
- [Contributing](CONTRIBUTING.md)
- [Changelog](CHANGELOG.md)

## License

[MIT](LICENSE)
