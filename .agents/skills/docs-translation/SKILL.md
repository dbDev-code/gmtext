---
name: docs-translation
description: Use when updating or translating Gmtext README translations. Keeps README.md, README.en.md, README.ja.md, README.ko.md, and README.es.md line-aligned and fact-identical.
---

# Gmtext Docs Translation

## 契约

- 基准文件：`README.md`（简体中文）。
- 翻译文件：`README.en.md`、`README.ja.md`、`README.ko.md`、`README.es.md`。
- 五份文件保持相同的物理行数。第 N 行在所有文件中描述同一段内容；不能只在一个文件里增删或重排行。
- 逐行翻译的是命题，不是词。目标语言要自然，但事实、链接、命令、默认值、平台差异和限制必须一致。
- 标题级别、列表标记、空行、表格行列、代码围栏和链接目标逐行对齐。
- 代码块和行内命令保持字节一致，不翻译、不换行。
- 第 3 行是语言切换器，是唯一允许链接目标不同的行；每份文件链接其余四份，且不链接自己。

## 流程

1. 先读 `README.md` 的目标段落和同一标题下的上下文。
2. 列出该行的命题：谁做什么、在什么条件下、默认值、限制、下一步链接。
3. 修改基准行，然后在其他四份文件的同一行写入对应翻译。
4. 新增或删除行时，五份文件必须在同一次修改里完成；同时检查语言切换器和文末链接。
5. 对照代码、`CONTRIBUTING.md` 和 `CHANGELOG.md` 核实事实，不凭记忆翻译。
6. 运行：

```bash
cargo test --test readme_translation_parity
git diff --check
```

测试会报告具体文件和行号。

## 行级规则

- 一行对应一行。源文件一行是一个完整列表项，译文也保持一行，不要因为目标语言更长就拆行。
- 表格行数、列数和分隔行一致。单元格文字可以翻译，链接目标不能变。
- 代码围栏内的行必须完全相同；围栏本身的位置也必须相同。
- 链接目标逐行相同。语言切换器除外，规则见上。
- 空行位置相同。空行是对齐结构的一部分，不要为了排版挪动。
- 标题文字可以翻译，`#` 数量和位置必须一致。
- 列表标记保持一致：源文件用 `-`，译文也用 `-`。

## 术语表

固定不翻译：

`Gmtext`、`Markdown`、`Mermaid`、`LaTeX`、`GitHub`、`Windows`、`macOS`、`Linux`、`Rust`、`GPUI`、`MSVC`、`SDK`、`MIT`、`CHANGELOG`、`README`。

固定译法（中文 → 英文）：

- 超大文件 → huge files
- 只读打开 → open read-only
- 自动换行 → word wrap
- 分栏 → split view
- 大纲 → outline
- 命令面板 → command palette
- 会话恢复 → session restore
- 文件关联 → file association
- 单实例 → single instance
- 资源管理器右键菜单 → Explorer context menu

日语、韩语、西班牙语沿用现有文件中的术语，不要另造同义词。

## 完成标准

- 五份 README 行数相同。
- `cargo test --test readme_translation_parity` 通过。
- 没有新增未翻译的英文段落，也没有漏掉限制或平台说明。
- 没有把中文标点、全角字符带进非中文文件。
