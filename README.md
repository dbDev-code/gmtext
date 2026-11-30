# Gmtext

中文 · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md)

**只读打开超大文本和 Markdown，首屏快，内存占用低，滚动和搜索保持顺滑。**

Gmtext 是用 Rust 和 GPUI 做的桌面阅读器，不改写原文。常规 Markdown 直接预览，并渲染 Mermaid、LaTeX 和 GitHub 风格提示块。界面支持简体中文、English、日本語。

## 它能做什么

- **超大文件。** 小文件读入内存，大文件只读映射。打开时先画出首屏，其余在后台索引。默认自动换行；单行过长时按字符边界分段，可以滚完整行。
- **编码和搜索。** 自动检测编码，状态栏可切换。搜索在后台进行，可取消，支持普通文本和正则。
- **Markdown 预览。** 源码、预览、分栏可切换。代码块可复制和横向滚动。本地和远程图片都能显示，远程下载可在设置里关闭。
- **多标签和窗口。** 可打开文件或文件夹，有文件树、大纲、命令面板和会话恢复。Windows 另有托盘、文件关联和单实例。
- **按你的方式看。** 深色、浅色或跟随系统。快捷键、状态栏和设置里可以改换行、字号和语言。

## 构建

需要 Rust 稳定版（`edition = "2024"`，按 1.99 及以上验证）。Windows 需要 MSVC 与 Windows SDK，macOS 需要 Xcode Command Line Tools，Linux 依赖见 [参与贡献](CONTRIBUTING.md)。

```bash
cargo build --release
cargo run --release -- path/to/file.md
```

完整检查与基准命令见 [参与贡献](CONTRIBUTING.md)。

## 快捷键

macOS 上 `Ctrl` 对应 `Cmd`。完整列表见 [快捷键一览](docs/shortcuts.md)。

| 快捷键 | 作用 |
| --- | --- |
| `Ctrl+O` | 打开文件 |
| `Ctrl+F` | 搜索 |
| `Alt+Z` | 切换自动换行 |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | 源码 / 预览 / 分栏 |
| `Ctrl+,` | 设置 |
| `F2` / `Shift+F2` | 下一个 / 上一个书签 |

## 文档

- [架构设计](docs/architecture.md)
- [快捷键一览](docs/shortcuts.md)
- [参与贡献](CONTRIBUTING.md)
- [更新记录](CHANGELOG.md)

## 许可

[MIT](LICENSE)
