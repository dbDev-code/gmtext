# Gmtext

[English](README.en.md)

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-Edition%202024-orange.svg)](https://www.rust-lang.org/)

**Gmtext 0.1.2 秒开超大文本，内存占用低，滚动和搜索保持顺滑。** 它是 Rust + GPUI（`gpui-pre` / `gpui-component`）的桌面只读阅读器。Markdown 预览直接渲染 Mermaid、LaTeX 和 GitHub 风格提示块。界面为简体中文、English、日本語。

## 超大文件

只读打开，不改写原文。

- 不超过 4 MB 读入内存；更大的文件用 `memmap2` 只读映射，字节留在映射里。
- 稀疏行索引每 64 行一个偏移（`CHECKPOINT_STRIDE = 64`，`memchr` 扫描）。一亿行索引大约 12.5 MB。打开时同步索引前 4 MB 并画出首屏，其余按 8 MB 后台合并，关闭标签即取消。
- 默认自动换行，视口用 `gpui::list`。可按 Alt+Z 或点状态栏关闭；关闭后改用 `gpui::uniform_list`，只排版可见行，滚动保持顺滑。
- 单行超过 16 KB 时按 UTF-8 字符边界切成可滚动的虚拟行，滚动可以看完整内容，不会截掉后半段。复制上限 32 MB。

### 编码与搜索

- 编码自动检测，状态栏可切换：UTF-8、UTF-8 BOM、UTF-16 LE、UTF-16 BE、GB18030 / GBK、Shift_JIS、EUC-JP、Windows-1252。
- 搜索在后台流式进行，可取消。支持普通文本、区分大小写和正则。匹配在视口里高亮，`F3` / `Shift+F3` 跳转。
- 语法高亮只覆盖可见行（`syntect` + `two-face`，2048 行 LRU），按文件名、扩展名或 shebang 选语言。`.log` 另有级别与时间戳着色。
- 外部改动显示在状态栏，点击即重新加载。尾部追踪会重载并滚到末尾。`F5` 手动重载。

## Markdown

常规 `.md` 默认预览，设置里可改为源码或分栏。`Ctrl+1` / `Ctrl+2` / `Ctrl+3` 切换。分栏双向同步滚动。预览用 `gpui::list` 按块虚拟滚动。超过阈值（默认 10 MB，可调）以源码打开，需要时再强制渲染预览。

- GFM：H1–H6、粗体、斜体、删除线、行内代码、嵌套列表与任务列表、引用、表格、分割线、标题大纲。标题可带 `{#锚点}`。
- 代码块按语言高亮，可一键复制。超宽代码在代码块内横向滚动，预览不再裁切。
- GitHub 风格提示块：`[!NOTE]`、`[!TIP]`、`[!IMPORTANT]`、`[!WARNING]`、`[!CAUTION]`。
- 本地图片支持相对路径、绝对路径、`file://`、HTML `<img>` 和 `![[...]]`。先检查大小、边长和像素数再解码；损坏、缺失或过大则显示占位。`http` / `https`（含 SVG 徽章）默认后台下载并缓存，可在设置里关闭；未加载或失败时显示占位，点击用浏览器打开。
- 文内锚点在预览里滚动。已存在的本地文件在应用内打开，并滚到标题锚点；路径不存在只提示错误。`http`、`https`、`mailto` 交给系统，其余协议忽略。

### Mermaid

纯 Rust 解析并绘制。图按阅读栏宽度自动缩放到完整可见。点击图或放大按钮打开灯箱：滚轮缩放、拖拽平移，并可一键适应窗口。可在图与源码之间切换；无法识别的图仍显示源码。

- 流程图 `flowchart` / `graph`（`LR`、`RL`、`TD`、`TB`、`BT`），含节点形状、子图、边标签，以及实线、虚线、粗箭头。
- 状态图 `stateDiagram` / `stateDiagram-v2`。
- 时序图 `sequenceDiagram`：参与者、实线与虚线消息、自调用、注释。

### LaTeX

行内公式用 `$...$`。块级公式用 `$$...$$`、单独成段的 `\[...\]`，或语言为 `math` / `latex` / `tex` 的围栏代码块。支持分数、根式、上下标、求和与极限的堆叠、定界符、矩阵和 `cases`，以及常用希腊字母与运算符。块级公式可复制源码。

## 多标签与界面

- 多标签。拖入文件或文件夹，或在命令行传入路径。目录会打开文件树。
- 侧栏在文件树和大纲之间切换，可折叠。只打开带标题的 Markdown、且没有文件夹时，侧栏切到大纲。
- `Ctrl+P` 搜索已打开标签、最近文件和工作区文件。`Ctrl+Shift+P`、`F1` 或输入 `>` 打开命令面板。
- `Ctrl+G` 跳行，`Alt+Z` 切换换行。可调行号、字号和行距。状态栏上的行号、换行、编码和字号可点击。
- 主题：深色、浅色、跟随系统。配色：Charcoal、Midnight、Paper。界面语言：简体中文、English、日本語，切换后立即生效。

### 设置

`Ctrl+,`。分区：通用、外观、阅读与排版、Markdown、快捷键与数据、关于。

- 可调默认 Markdown 视图、预览最大宽度、超大 Markdown 阈值、远程图片和等宽字体。
- 启动时可恢复上次的标签、模式和阅读位置。
- 偏好以 JSON 原子写入系统配置目录。Windows 路径：`%APPDATA%\gmtext\Gmtext\config\config.json`。
- 欢迎页列出最近文件和常用快捷键，最多记住 20 条。
- 记住窗口位置与大小。

## Windows

托盘、文件关联和单实例只在 Windows 上提供。Linux 与 macOS 使用同一套阅读和预览。

- 打开「关闭窗口时最小化到托盘」后，关闭会留在通知区域。菜单：显示窗口、打开文件、退出。左键点击回到前台。
- 文件关联在设置 → 通用 → 系统集成。扩展名：`.txt`、`.log`、`.md`、`.json`、`.toml`、`.yaml`。写在当前用户的 `HKCU`。默认程序仍在 Windows「默认应用」里确认，Gmtext 会打开该页。
- 可单独打开资源管理器右键「使用 Gmtext 打开」。
- 关联绑定当前可执行文件的绝对路径。从 `target\debug` 换到发布目录后，设置页提示更新注册路径。
- 单实例：已在运行（含托盘）时，再次启动把路径交给已有窗口，用新标签打开或切到已打开的文件，然后新进程退出。

## 快捷键

macOS 上 `Ctrl` 对应 `Cmd`。`Alt+Z`、`F3`、`F5`、`Escape` 不变。完整列表见 [快捷键一览](docs/shortcuts.md)。

### 打开与查找

| 快捷键 | 作用 |
| --- | --- |
| `Ctrl+O` | 打开文件 |
| `Ctrl+Shift+O` | 打开文件夹 |
| `Ctrl+P` | 快速打开 |
| `Ctrl+F` | 搜索 |
| `F3` / `Shift+F3` | 下一个 / 上一个匹配 |

### 视图

| 快捷键 | 作用 |
| --- | --- |
| `Ctrl+G` | 跳转到行 |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | 源码 / 预览 / 分栏 |
| `Ctrl+B` | 折叠或展开侧栏 |
| `Alt+Z` | 自动换行 |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | 放大 / 缩小 / 重置字号 |

### 标签

| 快捷键 | 作用 |
| --- | --- |
| `Ctrl+Shift+P` / `F1` | 命令面板 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 下一个 / 上一个标签 |
| `Ctrl+W` | 关闭当前标签 |
| `Ctrl+,` | 设置 |
| `F5` | 重新加载 |

### 选区

| 快捷键 | 作用 |
| --- | --- |
| `Ctrl+C` | 复制选区 |
| `Ctrl+A` | 全选 |
| `Escape` | 关闭搜索栏或浮层 |

## 构建与运行

需要 Rust 稳定版（`edition = "2024"`，仓库按 1.99 及以上验证）以及 `clippy`、`rustfmt`。持续集成覆盖 Windows、Linux、macOS。

- Windows：Visual Studio Build Tools（MSVC 与 Windows SDK）。
- Linux（Debian / Ubuntu）：

  ```bash
  sudo apt-get install -y \
    libxcb-shape0-dev libxcb-xfixes0-dev \
    libxkbcommon-dev libxkbcommon-x11-dev \
    libfontconfig1-dev libasound2-dev libwayland-dev
  ```

- macOS：Xcode Command Line Tools。

1. `cargo check --all-targets`
2. `cargo test --locked`
3. 可选大文件基准：`cargo test --release --test huge_file_bench -- --ignored --nocapture`（约 200 MB 日志与 15 MB Markdown）。
4. `cargo build --release`。产物在 `target/release/gmtext`（Windows 为 `gmtext.exe`）。
5. `cargo run --release -- path\to\file.md`。可传入文件或目录。

版本号以 `Cargo.toml` 的 `version` 为准，与 `CHANGELOG.md` 最新一节一致。发布标签用 `vX.Y.Z`。

## 文档

- [架构设计](docs/architecture.md)
- [快捷键一览](docs/shortcuts.md)
- [参与贡献](CONTRIBUTING.md)
- [更新记录](CHANGELOG.md)

## 许可

[MIT](LICENSE)
