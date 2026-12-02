# Changelog

English | [中文](CHANGELOG.zh.md)

## [0.1.3] - 2026-12-02

### New Features

- Preview standalone images (PNG/JPG/WebP/SVG, etc.) with zoom, pan, and SVG source toggle.
- Add a read-only `Raw` / `Pretty` toggle for JSON files up to 5 MiB, with chunked wrap for long single lines.
- Preview CSV/TSV files up to 1 MiB as virtualized tables (truncated past 1,000 rows or 128 columns) with in-table `Ctrl+F` search highlighting and jumping.
- Select cells, ranges, or rows in CSV/TSV tables and copy as TSV (`Ctrl+C`) or select all (`Ctrl+A`).
- Add per-file line bookmarks (`Ctrl+F2` / `F2`) with a Bookmarks & Notes sidebar for inline notes.
- Render Markdown YAML frontmatter as a properties panel (nested YAML falls back to a code block).
- Drag the line-number gutter to select whole lines with edge auto-scroll.
- Add "Open in Default App" in the header, virtualized Markdown outline, and a disk-change dot on tabs.
- Detect OS language automatically on first launch across Simplified Chinese, English, and Japanese.
- Add Chrome-style curved tabs with live horizontal drag-to-reorder and a header Home button to return to the Welcome screen without closing open tabs.
- Redesign the Settings modal with 6 sections, visual theme/style controls, and live bilingual keyword search.
- Add four independent UI styles (Notion, Vercel, Airbnb, SpaceX) with tuned light and dark palettes, switchable from the header menu and command palette; legacy `color_scheme` configs migrate to Notion automatically.
- Add a native GPU Rope editor for text and Markdown files up to 10 MiB (configurable), with IME, undo/redo, block indent, auto-pairs, `Ctrl+H` find/replace, Markdown live split preview, and encoding/CRLF-faithful saves; larger files keep the read-only `mmap` engine.
- Add Hot Exit drafts and session restore for unsaved files and untitled tabs, a Save / Don't Save / Cancel dialog when closing dirty tabs, and a non-blocking external-change conflict bar.
- Add Compare with Saved (side-by-side/unified, word-level inline highlights, `F7` / `Shift+F7`, single-hunk revert, discard all) and standalone diff tabs for two files, the clipboard, or two pasted panes.

### Improvements

- Streamline the Welcome screen to primary Open File and Open Folder actions with a wider Recent Files list and compact shortcuts rail, preserving sidebar recent-folder loading and startup session auto-restore.
- Refine header utility and window controls to uniform `28x28` rounded squares with a hairline divider, aligned header menu popover, and pointer cursors on interactive controls.
- Size the line-number gutter dynamically and show hover dots to toggle bookmarks.
- List Dark, Light, and System themes in the header menu; add bookmark actions to context menu and command palette.
- Turn remote `http`/`https` images off by default; enable caching in Settings → Markdown.
- Prefill search (`Ctrl+F` / `Cmd+F`) from a single-line selection and restore the last query on reopen.
- Move startup metadata, highlighting, and caching off the UI thread; switch tray/IPC to event queues and show OS-native `Cmd`/`Ctrl` tooltips.

### Bug Fixes

- Fix stack-overflow crashes on deeply nested Markdown blockquotes, lists, and math.
- Fix `Escape` not closing modals, lightboxes, or context menus when an input is focused.
- Fix `Ctrl+F` modal awareness and input interception, search bar click/scroll occlusion, Enter-during-debounce, word-wrap match centering, Markdown search headroom, encoding-change search re-run, and cancelling search jobs on tab close.
- Fix misleading hover fill on non-clickable Settings rows, reset Settings scroll offset when switching sections, and fix non-Windows `unused_mut` build warnings.
- Fix scrolling lag on blank or long lines by caching highlights and prefetching wrapped lines.
- Fix large Markdown images overflowing captions or overlapping adjacent blocks.
- Block UNC shares, `\\?\` paths, and `file://host/` URLs in Markdown (prevents Windows NTLM leaks).
- Cap inline math nesting at 32 levels so oversized expressions fall back to plain text.
- Fix line-number clicks and text selection shifting by one row.
- Fix reloads blocking the UI, closing tabs leaking indexers, and stale parses overwriting reloads or encoding switches.
- Fix wrapped backgrounds bleeding into the gutter, active tab top bar clipping, and CSV vertical scrollbar drifting.
- Fix command palette clipping, doubled search focus rings, off-screen context menus, and Windows bookmark path casing.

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
