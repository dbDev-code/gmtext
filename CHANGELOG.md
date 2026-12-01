# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.3] - 2026-11-30

### Changed
- The header overflow menu lists Dark, Light, and System themes with the active one checked, instead of cycling blindly. Bookmark actions are reachable from the text context menu and the command palette, and their shortcuts work even when the text view is not focused.
- Hovering the line-number gutter reveals a hollow bookmark dot with a tooltip; clicking it toggles the bookmark. Bookmarked lines keep a filled dot.
- Remote `http`/`https` images are off by default. Settings → Markdown turns on fetching and caching them.

### Added
- Markdown previews show leading YAML frontmatter as a key/value properties panel. Nested or block-scalar frontmatter falls back to a highlighted YAML block.
- The header bar has an "Open in Default App" button that hands the current file to the system handler.
- Dragging on the line-number gutter selects whole lines in either direction, including auto-scroll at the viewport edges. `Ctrl+C` copies the selected lines.
- Line bookmarks are stored per file in a `bookmarks.json` sidecar. `Ctrl+F2` toggles the current line, `F2` / `Shift+F2` jump to the next / previous bookmark, and a dot marks bookmarked lines in the gutter.
- CSV and TSV files up to 1 MiB open as a virtualized table with a source/table toggle. Larger files and tables past 1,000 rows or 128 columns stay in the source view or show a truncation notice.

### Fixed
- Line hit-testing used bounds one row below each line, so gutter clicks and text selection resolved to the previous line.
- A Markdown file can no longer make the viewer read a UNC share, a `\\?\` device path, or a `file://host/` URL, which on Windows sent the user's NTLM hash to the host.
- Inline math nesting is capped at 32 levels, so a crafted document renders literal text instead of overflowing the stack during preview.
- The search bar reads progress from the running job instead of copying up to 200,000 matches on every repaint.
- Reloading a file, from the menu, tail-follow, or the external-change watcher, reopens it on a background thread instead of blocking the window.
- In word-wrap mode, a wrapped row's line background no longer shows through the line-number column beside its wrapped visual lines.
- Command palette results scroll in a fixed-height list instead of being clipped at the bottom, and arrow-key selection keeps the active row in view. The search field renders as a single bordered control instead of a doubled focus ring.

## [0.1.2] - 2026-11-30

### Added
- Lines longer than 16 KB are split on UTF-8 character boundaries into scrollable virtual lines. The full line stays readable by scrolling; content is no longer truncated.

### Fixed
- Markdown preview no longer hands corrupt, empty, or oversized local images to GPUI. A 0×0 decode panics image layout, and a bitmap past the GPU limit can abort the process; those files now show a placeholder instead.
- Local images resolve relative paths, Windows drive paths, backslashes, `file://` URLs, percent-encoding, HTML `<img>`, wiki `![[...]]` embeds, and images inside lists and quotes.
- Remote `http`/`https` images are not downloaded. The preview shows an explicit placeholder; clicking it opens the URL in the browser.
- A Markdown link to a missing file shows an error. It is not passed to the system opener, and it does not panic. A link to another Markdown file opens in the app and scrolls to a heading anchor when the link has one.
- Deeply nested Markdown stops at a fixed depth instead of overflowing the stack. A parser panic becomes a preview error instead of killing the process.
- Tail-follow keeps scrolling until background indexing reaches the real end of files larger than 4 MB, instead of stopping at the first indexed prefix.
- When a memory-mapped file shrinks on disk, the tab reloads immediately so the view does not keep reading the stale mapping.
- Preview `Ctrl+A` / `Cmd+A` selects the preview text. macOS Command shortcuts are registered alongside Ctrl.

### Changed
- New installations default to word wrap on. An existing config that sets `word_wrap` to false stays off and is not rewritten. Toggle wrap with Alt+Z or the status bar. Settings → Word Wrap follows the same value, updates immediately, and is saved with the rest of the config.
- The default file opener setting is now a grouped list that shows the current handler for each text and configuration format.
- Settings navigation no longer shifts icons or labels when switching sections.
- The package version in `Cargo.toml` now matches the newest changelog section. `0.1.1` was already documented while the manifest still said `0.1.0`.

## [0.1.1] - 2026-11-28

### Fixed
- Replaced `gpui_component::TitleBar` with a custom `HeaderBar` where interactive buttons sit outside `WindowControlArea::Drag`, fixing Windows `WM_NCHITTEST` (`HTCAPTION`) swallowing top-bar button clicks.
- Replaced blocking `rfd::FileDialog` calls with GPUI's native asynchronous `cx.prompt_for_paths` for file and folder opening.
- Mounted overlay modals (`GotoLineModal`, `SettingsModal`, `SearchBar`, `EncodingPicker`) conditionally only when visible.

### Added
- Dedicated 4-section **Settings Modal** (`Ctrl+,`) covering Appearance & Language, Reading & Typography, Markdown, and Shortcuts & Data with live preview and reset-to-defaults.
- Three curated eye-friendly color palettes (`Charcoal`, `Midnight`, `Paper`) for both Dark and Light modes.
- Interactive StatusBar controls (click line number to jump, click wrap to toggle, click encoding to open the Encoding Picker popover, click font size to open Settings).
- Smart Welcome screen sidebar handling (hides empty sidebar until a folder or sidebar toggle is used) and auto-switching to Outline when opening a Markdown file without a folder.

## [0.1.0] - 2026-11-28

### Added
- Hybrid backing store (`Arc<[u8]>` up to 4 MB, read-only `memmap2::Mmap` above 4 MB) for instant opening of huge files.
- Progressive sparse line indexer (`CHECKPOINT_STRIDE = 64`, `memchr` SIMD scanning) with 4 MB synchronous first-screen indexing and cancellable 8 MB background chunks.
- Automatic character encoding detection (`UTF-8`, `UTF-8 BOM`, `UTF-16LE/BE`, `GB18030/GBK`, `Shift_JIS`, `EUC-JP`, `Windows-1252`) and one-click cycling.
- Huge single-line protection (> 16 KB safe UTF-8 boundary truncation) and 32 MB clipboard safety cap.
- Cancellable background streaming search (plain, case-sensitive, regex) with live match counter and viewport highlighting.
- Viewport-only LRU syntax highlighting (`syntect` + `two-face`, pure Rust `regex-fancy`).
- GFM Markdown renderer (`pulldown-cmark`) with **Source / Preview / Split** mode switching, block-level virtualization (`gpui::list`), fenced code block copy, local image resolution, TOC outline, bidirectional scroll sync, and 10 MB huge-Markdown protection banner.
- Multi-tab workspace, drag-and-drop file/folder opening, collapsible File Tree + Outline sidebar, Go-To-Line (`Ctrl+G`), Dark/Light/System theme switching, font zoom, trilingual UI (`zh-CN` / `en` / `ja`), and atomic JSON preference persistence.
