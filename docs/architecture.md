# Gmtext 架构设计

本文只保留代码和测试无法表达的取舍。目录、快捷键、版本号、阈值和文档一致性由
`tests/agent_contract.rs`、`tests/readme_translation_parity.rs`、
`tests/repo_consistency.rs` 和单元测试锁定；事实以代码为准。

## 1. 线程与分层

```text
GPUI UI thread (src/ui/)
  shell/          GmtextApp、标签、侧栏、命令面板、托盘、热退出
  document/       编辑器、Diff、文本视口、Markdown、表格、图片
  settings_modal/ 六分区设置与实时搜索
  styles/         Notion / Vercel / Airbnb / SpaceX 深浅色板

Pure Rust core (no GPUI types, headless tests)
  src/engine/     mmap/内存存储、行索引、搜索、高亮、Diff、JSON/CSV
  src/markdown/   GFM、Mermaid、LaTeX、图片安全门
  src/session.rs  Hot Exit 清单、原子草稿、磁盘冲突检测
```

界面层只消费引擎快照。这样大文件、解析和编码逻辑可以脱离窗口测试，UI 线程只做
绘制和事件分发。

## 2. 源码地图

| 路径 | 职责 |
| --- | --- |
| `src/lib.rs` / `src/main.rs` | 库导出与二进制入口；`ui`、`actions` 只属于二进制 |
| `src/engine/` | 纯 Rust 文本核心，见下表 |
| `src/markdown/` | Markdown 解析、同步与渲染安全边界 |
| `src/i18n.rs` | 简中 / 英 / 日强类型词条表；结构体保证三套语言字段一致 |
| `src/config.rs` | JSON 偏好配置的原子持久化 |
| `src/session.rs` | Hot Exit 会话清单与草稿 |
| `src/bookmarks.rs` | 按规范化路径保存的行内书签 |
| `src/pathnorm.rs` | Windows / POSIX 路径规范化 |
| `src/file_assoc.rs` | Windows `HKCU\Software\Classes` 文件关联；非 Windows 空桩 |
| `src/single_instance.rs` | Windows 命名管道单实例；非 Windows 空桩 |
| `src/updater.rs` | 更新检查与下载，不依赖 UI |
| `src/git.rs` | Git 仓库状态查询、Diff 读取与暂存/还原操作，不依赖 UI |
| `src/actions.rs` | GPUI Action 与快捷键注册的唯一来源 |
| `src/ui/` | GPUI 界面层，见上方分层 |

引擎模块：

| 文件 | 职责 |
| --- | --- |
| `encoding.rs` | BOM、UTF-8 快速路径、chardetng 检测、encoding_rs 解码 |
| `buffer.rs` | 行尾探测、多编码保存、原子写盘、内容指纹 |
| `diff.rs` | Myers 行级 Diff、词级行内高亮、单块还原 |
| `line_index.rs` | 稀疏行索引与渐进式后台索引 |
| `document.rs` | 混合存储、超长单行分段、选区提取 |
| `search.rs` | 可取消的后台流式搜索与视口高亮 |
| `highlighter.rs` | 视口按需 LRU 语法高亮 |
| `selection.rs` | 跨虚拟行选区与词边界 |
| `json_format.rs` | 只读 JSON 格式化与行映射 |
| `delimited.rs` | CSV / TSV 解析与截断上限 |

Markdown 模块：`blocks.rs`（扁平块模型）、`parser.rs`（偏移映射与
frontmatter）、`preview.rs`（异步预览）、`paths.rs`（本地图片与链接拦截）、
`remote_image.rs`（默认关闭的远程图片）、`mermaid.rs`、`math.rs`、
`sync.rs`（源码行与预览块双向映射）。

## 3. 核心不变量

1. **混合存储**：小文件读入内存，避免外部覆盖导致映射页错误；大文件只读 mmap，
   不复制整份内容。阈值是 `engine` 中的命名常量。
2. **稀疏行索引**：每 `CHECKPOINT_STRIDE` 行记录一个字节偏移，定位是 O(1) 后至多
   扫描一个 checkpoint 区间；UTF-16 按代码单元边界扫描换行，避免误切。
3. **首屏优先**：打开时只同步索引首屏，其余在后台分块合并；关闭标签页必须取消
   后台索引，否则线程会继续占用内存。
4. **超长单行**：超过 `MAX_DISPLAY_LINE_BYTES` 时按合法 UTF-8 边界切成虚拟行；
   同一条物理行复制回去不能插入换行。
5. **复制上限**：选区复制受 `MAX_COPY_BYTES` 约束，避免全选大文件造成内存激增。

这些边界都有单元测试；改常量时先补行为测试，再改文档。

## 4. Markdown 与外部输入

- 预览有体积上限，超限先以源码模式打开，由用户显式触发解析，避免误点大文件卡顿。
- 每个块记录源码行范围；分栏滚动用二分查找加防回环守卫做双向同步。
- 图片交给 GPUI 前校验字节数、像素尺寸并完整解码；无效图片只显示占位卡，避免
  布局除零或 GPU 纹理分配失败。
- 远程图片默认关闭；未开启时不发起网络请求。链接先分类再动作：文内锚点、本地
  文件、缺失路径、外部协议分别处理；UNC、`\\?\` 与 `file://host/` 一律拦截。
- Markdown 与公式嵌套有深度上限；解析失败返回预览错误，不 panic。

## 5. 编辑、会话与 Diff

- 小文件使用 Rope 编辑器，超过阈值的文件回退只读视口，避免整块加载。
- 保存流程是规范化换行、按原编码编码、同目录临时文件、`sync_all`、原子 rename；
  失败不破坏原文件。
- Hot Exit 在停止编辑后异步写草稿，关窗前同步 flush；外部修改先比元数据再比内容
  指纹，仅 `touch` 不误报。冲突时禁止自动重载，由用户选择。
- Diff 用 Myers 行级算法，替换行再做词级 diff；超限返回错误而不分配大数组。

## 6. 文档契约

- 五份 README 逐行对齐，`README.md` 是中文基准；语言切换器是唯一允许链接目标
  不同的行。
- `docs/shortcuts.md` 和 README 快捷键表是 `src/actions.rs` 的投影。
- `CHANGELOG.md` 与 `CHANGELOG.zh.md` 版本段一致，最新版本等于 `Cargo.toml`。
- 相对链接必须能解析；模块地图必须覆盖真实源码文件。
