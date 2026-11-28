# Gmtext

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-Edition%202024-orange.svg)](https://www.rust-lang.org/)

**Gmtext** 是一个基于 **Rust + GPUI (`gpui-pre` / `gpui-component`)** 构建的高性能只读文本与 Markdown 桌面查看器，专为秒开超大文本文件、低内存占用与流畅阅读体验而设计。

## 核心特性

- **超大文本秒开与虚拟滚动**：
  - 小于 4 MB 的文件使用内存切片，大于 4 MB 的文件通过 `memmap2` 零拷贝只读映射。
  - 渐进式稀疏行索引（`CHECKPOINT_STRIDE = 64`，`memchr` SIMD 扫描）：打开时同步索引前 4 MB 秒出首屏，后台分块异步完成剩余 GB 级内容索引并支持即时取消。
  - `gpui::uniform_list` 虚拟化视口，每帧仅渲染可见行；超长单行（> 16 KB）自动在 UTF-8 字符边界分段展示，避免排版卡死。
- **多编码自动检测与切换**：支持 UTF-8 / UTF-8 BOM / UTF-16LE / UTF-16BE / GB18030(GBK) / Shift_JIS / EUC-JP / Windows-1252，支持一键切换编码。
- **Markdown 三模式切换与 GFM 渲染**：
  - 支持 **源码 (Source)** / **预览 (Preview)** / **左右分栏同步 (Split)** 一键切换（`Ctrl+1` / `Ctrl+2` / `Ctrl+3`）。
  - 完整支持 GFM：H1–H6 标题、粗斜体/删除线/行内代码、嵌套列表与任务列表、引用块、表格、代码块语法高亮与一键复制、分割线、外链点击打开、本地图片与大纲 TOC。
  - 本地图片（相对路径、绝对路径、`file://`、HTML `<img>`）会在通过尺寸与解码检查后显示。损坏、缺失或过大的图片显示占位，不会让进程退出。`http`/`https` 图片不会被下载，预览里给出占位，点击后用系统浏览器打开。
  - 指向其他本地文件的链接在应用内打开；文件不存在时提示错误，不会崩溃。未知协议不会交给系统打开。
  - Preview 采用 `gpui::list` 块级虚拟滚动；超过 10 MB 的 Markdown 文件默认以高性能源码模式打开，并提供非阻塞“强制渲染预览”按钮。
- **检索与阅读工具**：
  - 可取消后台流式大文件搜索（普通/大小写敏感/正则表达式），支持视口实时高亮与 `F3` / `Shift+F3` 跳转。
  - 按需可视区语法高亮（`syntect` + `two-face`，2048 行 LRU 缓存）。
  - 多标签页、拖拽文件/文件夹打开、命令行传参、可折叠文件树与大纲侧栏、跳转行号 (`Ctrl+G`)、软换行切换 (`Alt+Z`)、主题切换、字体缩放。
- **三语界面与偏好持久化**：内置 **简体中文 / English / 日本語** 实时切换，自动保存主题、语言、字号、换行、行号、侧栏及最近打开文件记录。

## 构建与运行

```powershell
# 编译检查
cargo check --all-targets

# 运行单元测试与集成测试
cargo test

# 运行 200 MB 超大文件性能基准（需显式指定 --ignored）
cargo test --release --test huge_file_bench -- --ignored --nocapture

# 启动应用（可选传入文件或目录路径）
cargo run --release -- path\to\file.md
```

当前版本见 `Cargo.toml` 的 `version`（与 `CHANGELOG.md` 最新一节一致）。发布时打 git 标签 `vX.Y.Z`。

## 文档

- [架构设计文档](docs/architecture.md)
- [快捷键一览](docs/shortcuts.md)
