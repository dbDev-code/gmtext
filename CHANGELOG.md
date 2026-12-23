# Changelog

English | [中文](CHANGELOG.zh.md)

## [Unreleased]

### Bug Fixes

- Enable the GPUI `font-kit` feature on macOS so the desktop window renders text instead of opening with blank labels.

## [0.1.4] - 2026-12-09

### New Features

- Add GitHub Release update checking (24-hour throttled auto-check, Settings → About card, and Command Palette `Check for Updates`) and SHA-256 verified in-app online self-update with Hot Exit–safe restart.
- Add lightweight VS Code–style Git diff workflow: Git Changes sidebar panel (branch, +/- stats, staged/unstaged groups, auto-refresh on focus and every 2s, reusable preview Diff tabs, stage/unstage/discard, per-hunk revert), file-tree M/A/U/D badges, syntax highlighting in Diff view with one-click Open File jump, and live editor gutter diff bars.

### Improvements

- Improve dark-mode Diff row and word-level highlight contrast and keep the active dark flag in sync across all four UI styles (Notion, Vercel, Airbnb, SpaceX).
- Harden the Windows single-instance graceful shutdown handshake so in-app self-update restarts avoid file-lock conflicts with the exiting process.
- Add a cross-platform GitHub Actions release build workflow (`.github/workflows/release.yml`).

### Bug Fixes

- Fix Unified Diff rendering tinting syntax-highlighted code solid red or green; tint only the `+`/`-` marker column and preserve syntax colors in code text.
- Fix blank inserted lines painting a deletion tick instead of a full-line green gutter bar, and recompute editor Git gutter marks after reload, edits, and hunk reverts.
- Fix Git status and Diff background refresh races by queueing overlapping refreshes, guarding async loads with generation counters, and refreshing open tabs after discarding changes.
- Unify size-bounded reads across working files and Git objects so missing working files are no longer misclassified as too large.
- Normalize Windows drive casing and path separators to fix file-tree Git badge matching and Git sidebar layout issues.

## [0.1.3] - 2026-12-02

### New Features

- Add a native GPU Rope editor for text and Markdown files up to 10 MiB (configurable 5–50 MiB), supporting IME, undo/redo, auto-pairs, Tab/spaces indentation, `Ctrl+H` find/replace, live Markdown split preview, configurable default line ending for new files, optional trim-trailing-whitespace / ensure-final-newline save hygiene, and encoding/CRLF-faithful atomic saves; larger files continue using the zero-copy `mmap` engine.
- Add Hot Exit session drafts and crash-safe restore for unsaved files and untitled tabs, a Save / Don't Save / Cancel dialog when closing dirty tabs, and a non-blocking conflict bar when files change on disk.
- Add built-in Text Diff: Compare with Saved (and session-opened baseline) with side-by-side or unified layouts (configurable default), word-level inline highlights, VS Code–style overview ruler, draggable split divider (double-click to reset), `F7` / `Shift+F7` navigation, per-hunk revert, and standalone diff tabs for two files, clipboard text, or scratch paste panes.
- Add four independent UI styles (Notion, Vercel, Airbnb, SpaceX) with tuned light & dark palettes, switchable from the header menu and command palette; legacy `color_scheme` configs migrate automatically to Notion.
- Add Chrome-style curved draggable tabs, a header Home button that keeps tabs open while returning to Welcome, and a redesigned 6-section Settings modal (`Ctrl+,`) with live bilingual keyword search.
- Add structured and media views: standalone raster/SVG image preview (zoom, pan, SVG source toggle), read-only JSON `Raw` / `Pretty` toggle (<= 5 MiB), virtualized CSV/TSV tables (<= 1 MiB) with selection/search/TSV copy, and Markdown YAML frontmatter property cards.
- Add per-file line bookmarks & inline notes (`Ctrl+F2` / `F2`), bidirectional gutter drag selection, virtualized Markdown outline highlighting, "Open in Default App", and first-launch OS language detection (Simplified Chinese, English, Japanese).

### Improvements

- Update the Welcome screen with quick action buttons (`Open File`, `Open Folder`, `New Document`, `Compare Text`), responsive narrow-window layout, wider Recent Files list, and closed-tab number reuse for untitled/diff tabs.
- Unify header controls, popover alignment, pointer cursors, and Desktop Comfortable sizing across all four UI styles.
- Dynamically size the line-number gutter with hover bookmark toggles, and expose Dark/Light/System theme switching in the header menu.
- Keep remote `http`/`https` Markdown images off by default (opt-in caching in Settings → Markdown); prefill `Ctrl+F` search from single-line selections and restore the previous query.
- Move startup metadata, highlighting, and caching off the UI thread; switch Windows tray/IPC to event queues and show native `Cmd`/`Ctrl` shortcut hints.

### Bug Fixes

- Harden Markdown and math rendering: cap nested blockquotes/lists/math at 32 levels to prevent stack overflows and block UNC, `\\?\`, and `file://host/` paths against NTLM leaks.
- Fix search and modal ergonomics: `Escape` closing overlays when inputs are focused, modal-aware `Ctrl+F`, Enter during search debounce, word-wrap match centering, re-searching on encoding change, and cancelling search/indexer jobs on tab close.
- Fix layout and scrolling bugs: smooth wrapped-line scrolling with highlight caching, prevent large image overflow, fix active-tab clipping, CSV scrollbar drift, and gutter/line-selection row alignment.
- Fix file lifecycle and platform quirks: non-blocking reloads, stale parse race guards, Windows bookmark path casing, and non-Windows build warnings.
- Fix Settings navigation and search UX: reset scroll on section switches, remove misleading hover highlights on static rows, and index all editing/hot-exit/diff options.

## [0.1.2] - 2026-11-30

### New Features

- Split lines over 16 KB on UTF-8 boundaries into scrollable virtual lines instead of truncating.

### Improvements

- Enable word wrap by default on new installs while keeping existing configs intact.
- Group the default file opener settings list by format with the current handler shown.
- Keep Settings navigation icons and labels stationary when switching sections.
- Align `Cargo.toml` version with the latest changelog section.

### Bug Fixes

- Show placeholders instead of crashing on corrupt, empty, or oversized local images in Markdown.
- Fix local image resolution for relative paths, Windows drives, `file://` URLs, HTML `<img>`, and wiki embeds.
- Block unrequested remote `http`/`https` images behind a click-to-open-in-browser placeholder.
- Open valid Markdown file links in-app with heading-anchor scrolling, and show errors for missing targets.
- Cap deeply nested Markdown parsing and turn parser panics into preview errors.
- Fix tail-follow stopping at 4 MB instead of following files to the true end.
- Reload memory-mapped tabs immediately when the backing file shrinks on disk.
- Fix `Ctrl+A` / `Cmd+A` in Markdown preview and add macOS `Cmd` shortcuts.

## [0.1.1] - 2026-11-28

### New Features

- Add a 4-section Settings modal (`Ctrl+,`) with live preview and reset-to-defaults.
- Add Dark and Light eye-friendly palettes (`Charcoal`, `Midnight`, `Paper`).
- Make status bar items clickable to jump to lines, toggle wrap, switch encoding, or change font size.
- Auto-hide the empty sidebar on Welcome and switch to Outline for standalone Markdown files.

### Bug Fixes

- Fix Windows header drag area swallowing top-bar button clicks.
- Use asynchronous native file and folder dialogs so the window stays responsive.
- Mount overlay modals only while visible.

## [0.1.0] - 2026-11-28

### New Features

- Open multi-GB text and log files with immediate first-screen display and cancellable background indexing.
- Auto-detect and switch encodings (`UTF-8`, `UTF-16`, `GB18030/GBK`, `Shift_JIS`, `EUC-JP`, `Windows-1252`).
- Protect against huge single lines (> 16 KB) and cap clipboard copies at 32 MB.
- Search in the background (plain, case-sensitive, regex) with live match counts and viewport highlights.
- Highlight visible lines on demand with LRU-cached syntax highlighting.
- Preview GFM Markdown in Source / Preview / Split modes with TOC outline, scroll sync, and a 10 MB huge-file guard.
- Provide multi-tab browsing, drag-and-drop, collapsible sidebar, Go-To-Line (`Ctrl+G`), themes, font zoom, and `zh-CN` / `en` / `ja` UI.
