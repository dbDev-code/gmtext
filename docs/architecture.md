# Gmtext 架构设计

## 1. 线程与分层结构

核心引擎（`src/engine/`、`src/markdown/`、`src/session.rs`）零 GPUI 依赖，可脱离窗口独立单测；界面层（`src/ui/`）只通过异步任务消费引擎快照。

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ GPUI UI Thread (src/ui/)                                                     │
│   shell/          : GmtextApp, header, tabs, sidebar, palette, tray, hot_exit│
│   document/       : editor_view, diff_view, text_viewport, markdown_view,    │
│                     table_view, image_view                                   │
│   settings_modal/ : 6-section settings dialog with live search               │
│   styles/         : Notion, Vercel, Airbnb, SpaceX (light & dark)            │
└───────────────────────────────────────┬──────────────────────────────────────┘
                                        │ async jobs / cancellable workers
┌───────────────────────────────────────▼──────────────────────────────────────┐
│ Pure-Rust Core (no GPUI dependency, unit-tested headless)                    │
│   src/engine/   : mmap/in-mem, index, search, highlight, buffer, diff,       │
│                   JSON/CSV                                                   │
│   src/markdown/ : pulldown-cmark, Mermaid, LaTeX, image safety gate          │
│   src/session.rs: Hot Exit manifest, atomic drafts, disk conflict probe      │
└──────────────────────────────────────────────────────────────────────────────┘
```

### 关键边界与保护阈值

| 机制 | 设计阈值与约束 |
| --- | --- |
| 混合存储与首屏索引 | `<= 4 MiB` 读入内存、`> 4 MiB` 只读 `mmap`；首屏 4 MiB 同步索引，后续 8 MiB 后台可取消分块 |
| 稀疏行索引 | `CHECKPOINT_STRIDE = 64`，每 64 行记录一次偏移，兼顾百万行级随机跳转与低内存占用 |
| 超长单行与剪贴板 | 单行超过 `16 KiB` 按 UTF-8 边界分段；单次复制上限 `32 MiB`，防止全选大文件内存激增 |
| 双引擎编辑上限 | `edit_max_file_mb`（默认 `10 MiB`，可调 1–64）以内使用原生 Rope 编辑器，超限回退只读 `mmap` |
| 结构化与预览上限 | Markdown 预览 `10 MiB`、JSON 格式化 `5 MiB`、CSV/TSV 表格 `1 MiB`（`1,000` 行 / `128` 列） |
| 图片安全校验 | 进入 GPUI 渲染前解码校验：上限 `20 MiB`、`8192 px` 边长、`16M` 像素、SVG `512 KiB`，超限显示占位卡 |
| 解析与链接防护 | Markdown/数学嵌套上限 32 层（Windows 主线程保留 8 MiB 栈）；拦截 UNC、`\\?\` 与 `file://host/` 路径 |

### 源码目录结构

```text
gmtext
├── src/engine/        # 纯 Rust 超大文本核心引擎（无 UI 依赖，可独立单测）
│   ├── encoding.rs    # BOM + UTF-8 快速路径 + chardetng 检测 + encoding_rs 解码
│   ├── buffer.rs      # 行尾探测、多编码保存、原子写盘、字数统计与内容指纹
│   ├── diff.rs        # Myers 行级 Diff + CJK/拉丁词级行内高亮 + 单块还原
│   ├── line_index.rs  # 稀疏行索引 (CHECKPOINT_STRIDE=64) + 渐进式后台 memchr 索引
│   ├── document.rs    # InMemory/Mmap 混合存储 + 超长单行分段 + 选区范围提取 + 无标题文档
│   ├── search.rs      # 可取消后台流式搜索 (memmem / regex::bytes) + 视口即时高亮
│   ├── highlighter.rs # two-face + syntect (regex-fancy) 视口按需 LRU 高亮
│   ├── selection.rs   # 跨虚拟行选区状态与词边界计算
│   ├── json_format.rs # <= 5 MiB 只读 JSON 格式化与行映射
│   └── delimited.rs   # <= 1 MiB CSV/TSV 解析（1,000 行 / 128 列截断上限）
├── src/markdown/      # Markdown GFM 解析、图表/公式与安全边界（纯 Rust）
│   ├── blocks.rs      # 扁平化 MdBlock 模型 + 源码行范围 + TocItem
│   ├── parser.rs      # pulldown-cmark 偏移映射 + YAML frontmatter + 32 层嵌套上限
│   ├── preview.rs     # 后台异步预览加载与 10 MiB 大文件阈值
│   ├── paths.rs       # 本地图片解析 + UNC/\\?\/file://host/ 拦截 + 图片尺寸安全校验
│   ├── remote_image.rs# 默认关闭、可选开启的 http/https 远程图片后台拉取与磁盘缓存
│   ├── mermaid.rs     # Mermaid 流程图 / 时序图 / 状态图解析
│   ├── math.rs        # LaTeX 行内/块级公式排版（32 层嵌套保护）
│   └── sync.rs        # 源码行 <-> 预览块二分映射与双向滚动防抖守卫
├── src/i18n.rs        # 简体中文 / English / 日本語 静态强类型词条表
├── src/config.rs      # JSON 偏好配置原子持久化 (%APPDATA%\gmtext\Gmtext\config\config.json)
├── src/session.rs     # Hot Exit 会话清单、原子草稿写入与磁盘冲突检测（零 GPUI 依赖）
├── src/bookmarks.rs   # 按文件规范化键保存的行内书签与便签（bookmarks.json）
├── src/pathnorm.rs    # Windows/POSIX 路径规范化与比较
├── src/file_assoc.rs  # Windows HKCU 文件关联读写（非 Windows 为空桩实现）
├── src/single_instance.rs # Windows 命名管道单实例协同（非 Windows 为空桩实现）
├── src/actions.rs     # GPUI 全局 Actions 与快捷键绑定
├── src/ui/            # GPUI + gpui-component 桌面界面层
│   ├── shell/         # 主窗口骨架：app_shell（Chrome 曲线拖拽标签、首页切换）、welcome、sidebar、command_palette、goto_line、tray
│   ├── document/      # 标签页视图：tab_session、editor_view、diff_view、text_viewport、markdown_view、table_view、image_view、search_bar、split_view、math_view、mermaid_view
│   ├── settings_modal/# 六分区设置弹窗：实时搜索、分组表单与默认打开方式
│   ├── styles/        # 零耦合界面风格：Notion / Vercel / Airbnb / SpaceX（深浅双色板与 WCAG 校验）
│   └── common/        # 公共组件：file_icons 与虚拟滚动条
└── tests/             # 集成测试、一致性校验与 200 MiB 大文件性能基准
```

## 2. 超大文件核心不变量

1. **混合 BackingStore**：`<= 4 MiB` 读入 `Arc<[u8]>` 避免小文件被外部覆盖截断时触发映射页错误；`> 4 MiB` 采用只读 `memmap2::Mmap` 零拷贝映射。
2. **稀疏行索引 (`CHECKPOINT_STRIDE = 64`)**：每 64 行存储一个 `u64` 字节偏移（1 亿行约占 12.5 MiB）。单行定位通过 `checkpoints[line / 64]` O(1) 定位后至多向前扫描 63 个换行符；UTF-16LE/BE 文件按 2 字节对齐扫描 `0x000A`，防止误切。
3. **首屏 4 MiB 同步 + 后台分块**：文件打开时仅同步扫描前 4 MiB（通常 < 3 ms），立即渲染首屏；其余部分在后台线程按 8 MiB 分块增量合并，关闭标签页时通过 `AtomicBool` 立即取消线程。
4. **超长单行分段加载**：单行超过 `16 KiB`（`MAX_DISPLAY_LINE_BYTES`）时，按合法 UTF-8 字符边界切成多条可滚动虚拟行。每段都完整显示，按顺序拼回去就是原来的整行，不会截掉内容。这样单行 100 MiB 的压缩 JSON 也不会一次性送进文本 shaping。同一物理行的相邻虚拟段在复制时不插入换行。
5. **剪贴板安全上限**：选区复制最大限制 `32 MiB`（`MAX_COPY_BYTES`），防止全选超大文件导致内存激增。

## 3. Markdown 大文件保护与分栏联动

- 小于等于 `10 MiB` 的 `.md` 文件在后台线程解析为扁平化 `Vec<MdBlock>`，通过 `gpui::list` 实现块级虚拟滚动。
- 超过 `10 MiB` 的 `.md` 文件默认以高性能 `Source` 模式打开，并在顶部呈现非阻塞提示条，用户可按需触发异步预览解析。
- 每一个 `MdBlock` 在解析期通过 `pulldown-cmark` 的 `into_offset_iter()` 记录精确 `source_lines: Range<usize>`，`Split` 分栏模式下两侧滚动通过二分查找 + 80ms `ScrollSyncGuard` 防回环完成双向联动。
- 本地图片在交给 GPUI `img` 之前检查文件大小、像素尺寸并完整解码：上限 `20 MiB`、`8192 px` 边长、`16M` 像素、SVG `512 KiB`，0 尺寸或超限图片只显示占位卡，避免布局除零或 GPU 纹理分配把进程打掉。
- 远程 `http`/`https` 图片默认关闭，未开启时不发起任何网络请求，仅显示可点击用浏览器打开的占位提示；在「设置 → Markdown」开启后才于后台线程拉取、缓存并通过相同的尺寸与体积安全校验。
- 链接先分类再动作：文内锚点滚动，已存在的本地文件在应用内打开，缺失路径只提示错误，`http`/`https`/`mailto` 交给系统，UNC、`\\?\`、`file://host/` 及其他协议拦截或忽略。Markdown 与数学公式嵌套深度上限为 32。

## 4. 结构化数据与独立图片视图边界

- **JSON 格式化**：`<= 5 MiB` 的 `.json` 支持在顶栏切换只读「原文 / 格式化」，并在后台完成解析与长单行分段。
- **CSV / TSV 虚拟化表格**：`<= 1 MiB` 自动识别分隔符预览（截断上限 `1,000` 行 / `128` 列），支持表内 `Ctrl+F` 搜索高亮与跳转、单元格/区域/整行选区，以及 `Ctrl+C`（TSV 复制）和 `Ctrl+A` 全选。
- **独立图片预览**：直接打开常见光栅图片或 `.svg` 时渲染可缩放、平移的独立画布，`.svg` 可切换查看源码；解码前同样受 `20 MiB` / `8192 px` / `16M` 像素 / SVG `512 KiB` 安全门保护。

## 5. 双引擎编辑

- `edit_max_file_mb`（默认 10 MiB，可调 1–64）以内的非二进制文本进入 `editor_view`，其底层是 `gpui-component` 的 Rope `EditorState`；草稿、撤销、IME、自动配对与块缩进由组件维护，`EditorView` 只负责光标轮询、查找替换和偏好同步。
- 超过阈值的文件继续使用现有只读 `TextViewport`（`mmap` + `SparseLineIndex`），顶部显示只读提示条。`huge_file_bench` 路径不经过 Rope，因此不触发整块加载或索引退化。
- 保存流程为 `normalize_to_lf` → `encode_for_save`（保留原编码、BOM 与 CRLF/LF）→ 同目录临时文件 `sync_all` → 原子 rename；失败不会破坏原文件。保存完成后后台重开 `Document` 刷新索引。
- Markdown 在 `Preview` / `Split` 下收到编辑变更后，200 ms 防抖把缓冲区文本送到后台线程重新解析，使用 `md_generation` 丢弃过期结果。

## 6. Hot Exit 与会话

- `SessionStore` 位于 `ProjectDirs::data_local_dir()/session/`：`session.json` 保存标签清单、光标、视图模式与 `DiskBaseline`，`drafts/<tab-id>.draft` 保存规范化 UTF-8/LF 正文。两者都使用临时文件 + rename。
- 编辑停止 800 ms 后异步写草稿；关窗前同步 flush 所有脏标签与无标题标签。启动时按清单恢复文件、草稿、Diff 标签与无标题标签，恢复完成后删除孤儿草稿。
- `DiskBaseline` 记录 mtime、长度与 FNV-1a 内容指纹。外部修改先比 mtime/len，再比内容哈希；仅 `touch` 未改内容不会误报。
- 脏标签遇到外部修改时禁止自动重载，顶部冲突条提供查看 Diff、覆盖保存、放弃草稿并重载。手动关闭脏标签时才弹出「保存 / 不保存 / 取消」；关窗且 Hot Exit 开启时静默暂存。

## 7. 文本 Diff

- `engine::diff` 用 `similar::TextDiff::from_lines` 生成 Myers 行级 diff，并把成对替换行按拉丁词/CJK 单字切分后做二次行内 diff；结果同时产出 `side_by_side`、`unified` 与 `hunks` 三套视图。
- 单侧上限 `10 MiB`，超限直接返回 `DiffError::TooLarge`，不分配大数组。`revert_hunk` 只替换目标块，返回 LF 文本并通过编辑器的 undoable 替换写回源标签。
- `DiffView` 支持并排/行内切换、右侧 Overview 标尺（红删/绿增位置指示 + 视口带点击拖拽定位）、可拖拽中线调节左右列宽（`20%..80%`，双击重置）、`F7` / `Shift+F7` 跳转、单块还原、放弃全部修改、会话打开初始基线对比，以及独立的双文件、剪贴板和双栏自由粘贴 Diff 标签。
