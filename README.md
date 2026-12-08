<div align="center">
  <img src="assets/icons/gmtext.png" alt="Gmtext" width="72" height="72" />
  <h1>Gmtext</h1>
  <p><strong>轻量极速的原生文本编辑器与大文件阅读器</strong><br>基于 Rust 与 GPUI 原生渲染，秒开编辑、自动暂存、内置 Diff，无压力打开 GB 级日志与 Markdown。</p>
  <p>
    <img src="https://img.shields.io/badge/Platform-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-242424?style=flat-square&labelColor=161616" alt="Platform: Windows, macOS, Linux" height="20">
    <img src="https://img.shields.io/badge/License-MIT-242424?style=flat-square&labelColor=161616" alt="License: MIT" height="20">
  </p>

中文 · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md)

</div>

<p align="center">
  <img src="assets/screenshots/welcome.png" alt="欢迎页与快捷入口" width="100%">
</p>

## 核心特性

<p align="center">
  <img src="assets/screenshots/settings.png" alt="六分区设置弹窗与实时搜索" width="49%">
  <img src="assets/screenshots/diff-view.jpg" alt="并排文本 Diff 对比与总览标尺" width="49%">
</p>
<p align="center">
  <img src="assets/screenshots/markdown-preview.png" alt="Gmtext Markdown 预览" width="49%">
  <img src="assets/screenshots/csv-table.png" alt="CSV / TSV 虚拟化表格预览" width="49%">
</p>

- **即开即写与自动暂存（Hot Exit）**：10 MiB 以内普通文本与 `.md` 使用原生 GPU Rope 编辑器，支持中/日文 IME、撤销重做、自动配对、查找替换（`Ctrl+H`）以及保留原编码与 CRLF/LF 的原子保存；关窗静默暂存未保存草稿与无标题标签，外部修改时提供非阻塞冲突条。
- **内置文本与 Git Diff**：侧边栏集成 Git 变更面板（自动刷新、暂存/取消暂存、丢弃与单块还原）及文件树 M/U/D 角标；编辑器行号槽实时显示绿/蓝/红改动竖条；Diff 视图支持语法高亮、并排/行内切换、词级高亮、总览标尺、可拖拽中线分栏、`F7` / `Shift+F7` 跳转与一键跳转原文件。
- **秒开 GB 级大文件**：4 MiB 以上自动采用只读 `mmap` 零拷贝映射，首屏 4 MiB 同步索引 + 8 MiB 后台可取消分块构建，16 KiB 以上超长单行按 UTF-8 边界安全分段，支持编码自动检测与可取消后台普通/正则搜索。
- **Markdown、表格与图片**：10 MiB 以内 `.md` 支持源码 / 预览 / 分栏实时同步（YAML frontmatter、Mermaid、LaTeX）；JSON 支持只读格式化切换；CSV / TSV 支持虚拟化表格框选、搜索与复制；光栅图与 SVG 支持独立缩放预览。
- **原生桌面体验与四套主题**：支持 Chrome 风格可拖拽标签、命令面板、行内书签、文件树与大纲，内置 Notion / Vercel / Airbnb / SpaceX 四套独立深浅主题及简中/英/日三语切换；支持 GitHub Release 更新检查与 SHA-256 校验的应用内在线更新；Windows 另有系统托盘、`HKCU` 文件关联与单实例协同。

## 从源码构建

需要 Rust 稳定版（`edition = "2024"`，按 1.99 及以上验证），系统依赖与完整检查命令见 [参与贡献](CONTRIBUTING.md)。

```bash
cargo build --release
cargo run --release -- path/to/file.md
```

## 常用快捷键

macOS 上 `Ctrl` 对应 `Cmd`。完整快捷键说明见 [快捷键一览](docs/shortcuts.md)。

| 快捷键 | 作用 |
| --- | --- |
| `Ctrl+O` | 打开文件 |
| `Ctrl+N` | 新建无标题草稿 |
| `Ctrl+S` / `Ctrl+Shift+S` | 保存 / 另存为 |
| `Ctrl+F` / `Ctrl+H` | 文档搜索 / 查找替换 |
| `Alt+D` / `Ctrl+Shift+D` | 与已保存版本对比 / 新建 Diff 标签 |
| `F7` / `Shift+F7` | 下一处 / 上一处 Diff 变更 |
| `Ctrl+P` / `Ctrl+Shift+P` | 快速打开 / 命令面板 |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | 源码 / 预览 / 分栏 |
| `Alt+Z` / `Ctrl+,` | 自动换行 / 设置 |

## 文档与许可

- [架构设计](docs/architecture.md) — 分层架构图、核心不变量与关键边界阈值
- [快捷键一览](docs/shortcuts.md) — 完整快捷键映射与自动换行说明
- [参与贡献](CONTRIBUTING.md) — 构建依赖、本地检查与 Git Hooks
- [更新记录](CHANGELOG.md) · [中文日志](CHANGELOG.zh.md)
- [MIT License](LICENSE)
