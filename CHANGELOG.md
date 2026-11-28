# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
