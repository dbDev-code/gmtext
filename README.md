# Gmtext

中文 · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md)

**面向超大文本、日志、结构化数据、Markdown 与图片的高性能桌面阅读与编辑工具，基于 Rust 和 GPUI 构建，先画首屏且默认不改写源文件。**

Gmtext 将文件 I/O、索引、搜索、语法高亮初始化、Markdown / CSV / JSON 解析与图片解码全部隔离到后台线程，UI 线程仅负责虚拟化排版与交互。界面支持简体中文、English 和日本語，并在首次启动时自动匹配系统语言。

| ![欢迎页](assets/screenshots/welcome.png) | ![CSV 表格](assets/screenshots/csv-table.png) |
| :---: | :---: |
| 欢迎页与快捷入口 | CSV / TSV 虚拟化表格与截断提示 |
| ![JSON 格式化](assets/screenshots/json-pretty.png) | ![Gmtext Markdown 预览](assets/screenshots/markdown-preview.png) |
| JSON 只读格式化与长行换行 | Gmtext Markdown 预览（Frontmatter 与 LaTeX） |

## 核心能力

- **超大文本与日志。** 4 MiB 以内读入内存，以上采用只读 `mmap` 零拷贝映射；首屏 4 MiB 同步索引，其余内容按 8 MiB 可取消后台分块构建。默认开启自动换行，超过 16 KiB 的超长单行按 UTF-8 字符边界拆分为可滚动虚拟行；支持编码自动检测与可取消后台普通/正则搜索。
- **结构化数据浏览。** 5 MiB 以内的 `.json` 文件支持顶栏只读「原文 / 格式化」切换，并为长单行启用分段换行排版。1 MiB 以内的 CSV/TSV 支持虚拟化表格预览（超过 1,000 行或 128 列时提示截断），支持单元格/区域/整行框选、表内 `Ctrl+F` 搜索高亮与跳转，以及 `Ctrl+C`（TSV 复制）和 `Ctrl+A` 全选。
- **Markdown 与独立图片预览。** 10 MiB 以内的 Markdown 支持源码、预览、分栏三模式双向同步，支持 YAML frontmatter、Mermaid、LaTeX 与 GitHub 风格提示块；独立图片预览支持常见光栅格式与 SVG 缩放/平移及 `.svg` 源码切换。远程 `http`/`https` 图片默认关闭，可在「设置 → Markdown」开启。
- **工作区与平台集成。** 支持 Chrome 风格可拖拽弧形多标签、顶栏返回首页切换、文件树、虚拟化大纲、命令面板、带实时搜索的六分区设置弹窗、行内便签书签（`bookmarks.json`）、行号槽拖拽选行与会话恢复，并可在顶栏菜单和命令面板快速切换深色/浅色/跟随系统主题及 Notion / Vercel / Airbnb / SpaceX 四套独立界面风格。Windows 另有系统托盘、`HKCU` 文件关联和命名管道单实例协同。
- **编辑与暂存。** 10 MiB 以内的普通文本与 `.md` 使用原生 GPU Rope 编辑器，支持中/日文 IME、撤销/重做、块缩进、自动配对、查找替换（`Ctrl+H`）、Markdown 分栏实时预览与 CRLF/LF、编码保真保存；超过上限的文件继续使用只读 `mmap` 引擎。
- **Hot Exit 与冲突保护。** 关闭窗口时静默暂存未保存草稿（含无标题标签），下次启动完整恢复；手动关闭脏标签时询问「保存 / 不保存 / 取消」；磁盘文件被外部修改时显示非阻塞冲突条，可查看 Diff、覆盖保存或放弃草稿重载。
- **文本 Diff。** 「与已保存版本对比」支持并排/行内切换、行内词级高亮、`F7` / `Shift+F7` 跳转、单块还原与放弃全部修改；独立 Diff 标签可对比两个本地文件、剪贴板或双栏自由粘贴。

## 架构概览

核心引擎（`src/engine/`、`src/markdown/`）零 GPUI 依赖，可脱离窗口独立单测；界面层（`src/ui/`）只通过异步任务消费引擎快照。边界不变量详见 [架构设计](docs/architecture.md)。

```text
┌──────────────────────────────────────────────────────────────────────┐
│ GPUI UI Thread (src/ui/)                                             │
│   shell/          : GmtextApp, header, tabs, sidebar, palette, tray  │
│   document/       : text_viewport, markdown_view, table_view, image  │
│   settings_modal/ : 6-section settings dialog with live search       │
│   styles/         : Notion, Vercel, Airbnb, SpaceX (light & dark)    │
└───────────────────────────────┬──────────────────────────────────────┘
                                │ async jobs / cancellable workers
┌───────────────────────────────▼──────────────────────────────────────┐
│ Pure-Rust Core (no GPUI dependency, unit-tested headless)            │
│   src/engine/   : mmap/in-mem, index, search, highlight, JSON/CSV    │
│   src/markdown/ : pulldown-cmark, Mermaid, LaTeX, image safety gate  │
└──────────────────────────────────────────────────────────────────────┘
```

### 关键边界与保护阈值

| 机制 | 设计阈值与约束 |
| --- | --- |
| 混合存储与首屏索引 | `<= 4 MiB` 读入内存、`> 4 MiB` 只读 `mmap`；首屏 4 MiB 同步索引，后续 8 MiB 后台可取消分块 |
| 稀疏行索引 | `CHECKPOINT_STRIDE = 64`，每 64 行记录一次偏移，兼顾百万行级随机跳转与低内存占用 |
| 超长单行与剪贴板 | 单行超过 `16 KiB` 按 UTF-8 边界分段；单次复制上限 `32 MiB`，防止全选大文件内存激增 |
| 结构化与预览上限 | Markdown 预览 `10 MiB`、JSON 格式化 `5 MiB`、CSV/TSV 表格 `1 MiB`（`1,000` 行 / `128` 列） |
| 图片安全校验 | 进入 GPUI 渲染前解码校验：上限 `20 MiB`、`8192 px` 边长、`16M` 像素、SVG `512 KiB`，超限显示占位卡 |
| 解析与链接防护 | Markdown/数学嵌套上限 32 层（Windows 主线程保留 8 MiB 栈）；拦截 UNC、`\\?\` 与 `file://host/` 路径 |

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
| `Ctrl+N` | 新建无标题草稿 |
| `Ctrl+S` / `Ctrl+Shift+S` | 保存 / 另存为 |
| `Ctrl+H` / `Alt+D` | 查找替换 / 与已保存版本对比 |
| `F7` / `Shift+F7` | 下一处 / 上一处 Diff 变更 |
| `Ctrl+F` | 搜索 |
| `Ctrl+P` / `Ctrl+Shift+P` | 快速打开 / 命令面板 |
| `Alt+Z` | 切换自动换行 |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | 源码 / 预览 / 分栏 |
| `Ctrl+,` | 设置 |
| `F2` / `Shift+F2` | 下一个 / 上一个书签 |

## 文档

- [架构设计](docs/architecture.md)
- [快捷键一览](docs/shortcuts.md)
- [参与贡献](CONTRIBUTING.md)
- [更新记录](CHANGELOG.md) · [中文日志](CHANGELOG.zh.md)

## 许可

[MIT](LICENSE)
