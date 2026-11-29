# Gmtext

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-Edition%202024-orange.svg)](https://www.rust-lang.org/)

**Gmtext** 是用 **Rust** 与 **GPUI**（`gpui-pre` / `gpui-component`）编写的桌面只读阅读器，用来打开超大文本、日志和 Markdown。大文件走内存映射和稀疏行索引，界面只排版可见区域；Markdown 预览里可以直接看图表、公式和 GitHub 风格提示块。

当前版本 **0.1.2**。

## 特性一览

- **大文件也能马上读**：不超过 4 MB 的文件读入内存，更大的文件用 `memmap2` 只读映射。打开时先索引开头并画出首屏，其余在后台补齐。
- **编码、搜索、高亮**：自动识别常见编码，可取消的流式搜索，视口内按需语法高亮，日志可以尾部追踪。
- **Markdown 三种视图**：源码、预览、左右分栏。预览包含 GFM、Mermaid、LaTeX 和提示块。
- **随手切换**：多标签、文件树与大纲、快速打开和命令面板，界面为简体中文 / English / 日本語。
- **Windows 日常集成**：系统托盘、用户级文件关联、资源管理器右键，以及单实例复用已打开的窗口。

## 大文件阅读

Gmtext 只读打开文件，不改写原文。

- 不超过 4 MB 时使用内存切片；超过 4 MB 时使用 `memmap2` 只读映射，文件字节留在映射里。
- 稀疏行索引每 64 行记录一个字节偏移（`CHECKPOINT_STRIDE = 64`），用 `memchr` 扫描换行。一亿行的索引大约 12.5 MB。打开时同步索引前 4 MB，其余按 8 MB 在后台分块合并；关闭标签页会取消尚未完成的索引。
- 默认关闭自动换行，文本视口用 `gpui::uniform_list` 只排版可见行。打开自动换行后改用 `gpui::list`，按视口宽度折行。单行超过 16 KB 时按合法 UTF-8 边界分段显示。复制选区上限为 32 MB。
- 编码自动检测，也可在状态栏里切换：UTF-8、UTF-8 BOM、UTF-16 LE、UTF-16 BE、GB18030 / GBK、Shift_JIS、EUC-JP、Windows-1252。
- 搜索在后台流式进行，可以取消，支持普通文本、区分大小写和正则。匹配会在视口里高亮，用 `F3` / `Shift+F3` 上下跳转。
- 语法高亮只覆盖可视区域（`syntect` + `two-face`，2048 行 LRU），按文件名、扩展名和 shebang 选择语言。`.log` 使用专门的级别与时间戳着色。
- 文件在外部被修改时，状态栏会提示，点击即可重新加载。打开尾部追踪后，会在变更时重载并滚到文件末尾，适合盯日志。`F5` 随时手动重载。

## Markdown 预览

常规体积的 `.md` 默认进入预览，可在设置里改成源码或分栏。`Ctrl+1` / `Ctrl+2` / `Ctrl+3` 随时切换 **源码 / 预览 / 分栏**。分栏默认双向同步滚动：一侧滚动时，另一侧定位到对应段落。

预览按块虚拟滚动（`gpui::list`）。超过保护阈值的 Markdown（默认 10 MB，可在设置中调整）直接以源码模式打开，顶部有非阻塞提示，需要时再强制渲染预览。

**GFM。** 支持 H1–H6、粗体、斜体、删除线、行内代码、嵌套列表与任务列表、引用、表格、分割线，以及根据标题生成的大纲。标题可以带 `{#锚点}`。

**代码块。** 按语言做语法高亮，可一键复制。超宽代码可以在代码块内横向滚动。

**Mermaid。** 用纯 Rust 解析并绘制：

- 流程图 `flowchart` / `graph`，方向 `LR`、`RL`、`TD`、`TB`、`BT`，含节点形状、子图、边标签，以及实线、虚线和粗箭头
- 状态图 `stateDiagram` / `stateDiagram-v2`
- 时序图 `sequenceDiagram`，含参与者、实线与虚线消息、自调用和注释

图会按阅读栏宽度等比缩放到完整可见。点击图或工具栏上的放大，打开全窗口灯箱：滚轮缩放、拖拽平移，也可一键适应窗口。同一代码块可以在图和源码之间切换；无法识别的图仍以源码显示。

**LaTeX。** 行内公式用 `$...$`，块级公式用 `$$...$$` 或单独成段的 `\[...\]`，也可以把围栏代码块的语言写成 `math`、`latex` 或 `tex`。渲染覆盖分数、根式、上下标、求和与极限的堆叠、定界符、矩阵和 `cases`，以及常用希腊字母与运算符。块级公式可以复制 LaTeX 源码。

**GitHub 提示块。** 引用里的 `[!NOTE]`、`[!TIP]`、`[!IMPORTANT]`、`[!WARNING]`、`[!CAUTION]` 会渲染成带标题的提示。

**图片。** 本地图片支持相对路径、绝对路径、`file://`、HTML `<img>` 和 wiki 嵌入 `![[...]]`。交给界面之前会检查文件大小、边长和像素数并完整解码；损坏、缺失或过大的图片显示占位。`http` / `https` 图片（含 SVG 徽章）默认在后台下载并缓存，带超时和同样的尺寸校验；可在设置里关闭。未开启、加载中或失败时显示占位，点击后用系统浏览器打开。

**链接。** 文内锚点在当前预览里滚动。已经存在的本地文件在应用内打开，带标题锚点时滚到对应标题；路径不存在时只提示错误。`http`、`https` 和 `mailto` 交给系统打开，其余协议忽略。

## 工作区

- 多标签页。把文件或文件夹拖进窗口，或在命令行传入路径，即可打开。传入目录会打开文件树。
- 左侧栏可以在文件树和大纲之间切换，也可以折叠。只打开带标题的 Markdown、且没有文件夹时，侧栏会切到大纲。快速打开（`Ctrl+P`）搜索已打开的标签、最近文件和工作区里的文件。命令面板（`Ctrl+Shift+P` 或 `F1`，也可在快速打开中输入 `>`）运行常用命令。
- 跳转到行（`Ctrl+G`）、自动换行（`Alt+Z`）、行号、字体缩放和行距。状态栏上的行号、换行、编码和字号都可以点击。
- 主题有深色、浅色和跟随系统，配色为 Charcoal、Midnight、Paper。界面语言为简体中文、English、日本語，切换后立即生效。
- 设置（`Ctrl+,`）分为通用、外观、阅读与排版、Markdown、快捷键与数据、关于。可以调整默认 Markdown 视图、预览最大宽度、超大 Markdown 阈值、远程图片、等宽字体，以及是否在启动时恢复上次的标签、模式和阅读位置。偏好以 JSON 原子写入系统配置目录；在 Windows 上路径为 `%APPDATA%\gmtext\Gmtext\config\config.json`。
- 欢迎页列出最近打开的文件和常用快捷键。最多记住 20 条最近文件，并记住窗口的位置与大小。

## Windows 集成

托盘、文件关联和单实例转发在 Windows 上提供。Linux 与 macOS 使用同一套阅读与预览。

- **托盘**：在设置里打开「关闭窗口时最小化到托盘」后，点关闭会留在通知区域。托盘菜单可以显示窗口、打开文件或退出，左键点击会把窗口带回前台。
- **文件关联**：设置 → 通用 → 系统集成。可注册的扩展名是 `.txt`、`.log`、`.md`、`.json`、`.toml`、`.yaml`。注册写在当前用户的 `HKCU`，使用当前账户即可完成。真正的默认程序仍在 Windows「默认应用」里确认，Gmtext 会打开对应的系统设置页。
- **右键菜单**：可以单独打开资源管理器里的「使用 Gmtext 打开」。
- **路径变更**：关联绑定的是当前可执行文件的绝对路径。从 `target\debug` 换到发布目录后，设置页会提示更新注册路径。
- **单实例**：Gmtext 已在运行（包括缩在托盘里）时，再次启动会把要打开的路径交给已有窗口，在新标签中打开，或切换到已经打开的文件，然后新进程退出。

## 常用快捷键

macOS 上，下表中的 `Ctrl` 对应 `Cmd`。`Alt+Z`、`F3`、`F5` 和 `Escape` 不变。完整列表见 [快捷键一览](docs/shortcuts.md)。

| 快捷键 | 作用 |
| --- | --- |
| `Ctrl+O` | 打开文件 |
| `Ctrl+Shift+O` | 打开文件夹 |
| `Ctrl+P` | 快速打开 |
| `Ctrl+Shift+P` / `F1` | 命令面板 |
| `Ctrl+F` | 在当前文件中搜索 |
| `F3` / `Shift+F3` | 下一个 / 上一个匹配 |
| `Ctrl+G` | 跳转到指定行 |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | 源码 / 预览 / 分栏 |
| `Ctrl+B` | 折叠或展开侧栏 |
| `Alt+Z` | 自动换行 |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | 放大 / 缩小 / 重置字号 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 下一个 / 上一个标签 |
| `Ctrl+W` | 关闭当前标签 |
| `Ctrl+,` | 设置 |
| `F5` | 重新加载当前文件 |
| `Ctrl+C` / `Ctrl+A` | 复制选区 / 全选 |
| `Escape` | 关闭搜索栏或浮层 |

## 构建与运行

需要 Rust 稳定版（`edition = "2024"`；仓库按 1.99 及以上验证），以及 `clippy` 与 `rustfmt`。持续集成覆盖 Windows、Linux 与 macOS。

- **Windows**：Visual Studio Build Tools（MSVC 与 Windows SDK）。
- **Linux**（以 Debian / Ubuntu 为例）：

```bash
sudo apt-get install -y \
  libxcb-shape0-dev libxcb-xfixes0-dev \
  libxkbcommon-dev libxkbcommon-x11-dev \
  libfontconfig1-dev libasound2-dev libwayland-dev
```

- **macOS**：Xcode Command Line Tools。

```powershell
# 编译检查
cargo check --all-targets

# 单元测试与集成测试
cargo test --locked

# 被忽略的大文件基准：约 200 MB 日志与 15 MB Markdown
cargo test --release --test huge_file_bench -- --ignored --nocapture

# 发布构建
cargo build --release

# 启动，并可传入文件或目录
cargo run --release -- path\to\file.md
```

发布版可执行文件在 `target/release/gmtext`（Windows 上为 `gmtext.exe`）。版本号以 `Cargo.toml` 的 `version` 为准，并与 `CHANGELOG.md` 最新一节一致。打发布标签时使用 `vX.Y.Z`。

## 文档

- [架构设计](docs/architecture.md)
- [快捷键一览](docs/shortcuts.md)
- [参与贡献](CONTRIBUTING.md)
- [更新记录](CHANGELOG.md)

## 许可

[MIT](LICENSE)
