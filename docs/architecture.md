# Gmtext 架构设计

## 1. 分层结构

```text
gmtext
├── src/engine/        # 纯 Rust 超大文本核心引擎（无 UI 依赖，可独立单测）
│   ├── encoding.rs    # BOM + UTF-8 快速路径 + chardetng 检测 + encoding_rs 解码
│   ├── line_index.rs  # 稀疏行索引 (STRIDE=64) + 渐进式后台 memchr 索引
│   ├── document.rs    # InMemory/Mmap 混合存储 + 超长单行分段 + 选区范围提取
│   ├── search.rs      # 可取消后台流式搜索 (memmem / regex::bytes) + 视口即时高亮
│   ├── highlighter.rs # two-face + syntect (regex-fancy) 视口按需 LRU 高亮
│   └── selection.rs   # 跨虚拟行选区状态与词边界计算
├── src/markdown/      # Markdown GFM 解析与联动引擎（纯 Rust）
│   ├── blocks.rs      # 扁平化 MdBlock 模型 + 源码行范围 + TocItem
│   ├── parser.rs      # pulldown-cmark 偏移映射解析 + 本地图片解析 + 10MB 阈值常量
│   └── sync.rs        # 源码行 <-> 预览块二分映射与双向滚动防抖守卫
├── src/i18n.rs        # 简体中文 / English / 日本語 静态强类型词条表
├── src/config.rs      # JSON 偏好配置原子持久化 (%APPDATA%\gmtext\Gmtext\config\config.json)
├── src/actions.rs     # GPUI 全局 Actions 与快捷键绑定
├── src/ui/            # GPUI + gpui-component 桌面界面层
└── tests/             # 集成测试与 200MB 大文件性能基准
```

## 2. 超大文件核心不变量

1. **混合 BackingStore**：`<= 4 MB` 读入 `Arc<[u8]>` 避免小文件被外部覆盖截断时触发映射页错误；`> 4 MB` 采用只读 `memmap2::Mmap` 零拷贝映射。
2. **稀疏行索引 (`CHECKPOINT_STRIDE = 64`)**：每 64 行存储一个 `u64` 字节偏移（1 亿行约占 12.5 MB）。单行定位通过 `checkpoints[line / 64]` O(1) 定位后至多向前扫描 63 个换行符；UTF-16LE/BE 文件按 2 字节对齐扫描 `0x000A`，防止误切。
3. **首屏 4 MB 同步 + 后台分块**：文件打开时仅同步扫描前 4 MB（通常 < 3 ms），立即渲染首屏；其余部分在后台线程按 8 MB 分块增量合并，关闭标签页时通过 `AtomicBool` 立即取消线程。
4. **超长单行分段加载**：单行超过 `16 KB`（`MAX_DISPLAY_LINE_BYTES`）时，按合法 UTF-8 字符边界切成多条可滚动虚拟行。每段都完整显示，按顺序拼回去就是原来的整行，不会截掉内容。这样单行 100 MB 的压缩 JSON 也不会一次性送进文本 shaping。同一物理行的相邻虚拟段在复制时不插入换行。
5. **剪贴板安全上限**：选区复制最大限制 `32 MB`（`MAX_COPY_BYTES`），防止全选超大文件导致内存激增。

## 3. Markdown 大文件保护与分栏联动

- 小于等于 `10 MB` 的 `.md` 文件在后台线程解析为扁平化 `Vec<MdBlock>`，通过 `gpui::list` 实现块级虚拟滚动。
- 超过 `10 MB` 的 `.md` 文件默认以高性能 `Source` 模式打开，并在顶部呈现非阻塞提示条，用户可按需触发异步预览解析。
- 每一个 `MdBlock` 在解析期通过 `pulldown-cmark` 的 `into_offset_iter()` 记录精确 `source_lines: Range<usize>`，`Split` 分栏模式下两侧滚动通过二分查找 + 80ms `ScrollSyncGuard` 防回环完成双向联动。
- 本地图片在交给 GPUI `img` 之前检查文件大小、像素尺寸并完整解码。0 尺寸、超过 8192 边长，或超过 1600 万像素的图片只显示占位，避免布局除零或 GPU 纹理分配把进程打掉。远程图片不发起网络请求。
- 链接先分类再动作：文内锚点滚动，已存在的本地文件在应用内打开，缺失路径只提示错误，`http`/`https`/`mailto` 交给系统，其它协议忽略。嵌套深度上限为 32。
