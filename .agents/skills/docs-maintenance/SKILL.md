---
name: docs-maintenance
description: Use when editing or auditing Gmtext documentation, README files, CHANGELOG, shortcuts, architecture notes, or release notes. Keeps each fact in one owner and checks links, versions, and commands.
---

# Gmtext Docs Maintenance

## 文档地图

| 文件 | 负责什么 |
| --- | --- |
| `README.md` | 中文入口；产品能力、构建、快捷键摘要、文档链接 |
| `README.en.md` 等 4 份 | `README.md` 的逐行翻译 |
| `CONTRIBUTING.md` | 开发环境、构建和检查命令、版本规则、PR 要求 |
| `CHANGELOG.md` | 版本变更记录，遵循 Keep a Changelog |
| `docs/shortcuts.md` | 完整快捷键表 |
| `docs/architecture.md` | 分层结构和核心不变量 |
| `docs/release-notes/` | GitHub Release 正文 |

翻译规则见 `../docs-translation/SKILL.md`；发布说明见 `../release-notes/SKILL.md`。

## 单一事实来源

- **版本号**：`Cargo.toml` 的 `version`。`CHANGELOG.md` 必须有同版本段落。不要在文档里再维护第二个版本常量。
- **快捷键**：`src/actions.rs` 的 `register_keybindings`。`docs/shortcuts.md` 和 README 的快捷键表是它的投影。
- **模块结构**：`src/engine/`、`src/markdown/`、`src/ui/` 的实际目录。`docs/architecture.md` 跟随代码，不反过来。
- **构建和检查命令**：`CONTRIBUTING.md` 与 `.github/workflows/ci.yml`。文档里的命令要能直接运行。
- **平台支持**：代码里的 `#[cfg(target_os = ...)]`。Windows 专属功能要标明 Windows。
- **UI 文案**：`src/i18n.rs` 的 zh-CN / en / ja 三套字符串。

## 编辑流程

1. 先读目标文件和它的事实来源，确认要改的是哪一层。
2. 改事实来源或最近的 owner，再改投影文档。不要在 README 里修一个只属于 `docs/shortcuts.md` 的表。
3. 同步受影响的文件：
   - 改 README 任意一行 → 同步 4 份翻译，运行 `cargo test --test readme_translation_parity`。
   - 改快捷键 → 同步 `docs/shortcuts.md` 和 README 快捷键表。
   - 改版本 → 同步 `CHANGELOG.md` 和发布说明。
   - 改 UI 文案 → 同步 `src/i18n.rs` 三套语言。
4. 检查相对链接指向真实文件；检查代码块语言标记和闭合围栏。
5. 最后运行 `git diff --check`，再浏览完整 diff，确认没有把限制、平台差异或失败提示删掉。

## 审计清单

- 有没有同一事实写在两处，且已经不一致？
- README 的快捷键表是否是 `docs/shortcuts.md` 的真子集？
- `CHANGELOG.md` 最新版本是否等于 `Cargo.toml`？
- 文档里的命令是否仍在 CI 或 `CONTRIBUTING.md` 中存在？
- 平台说明是否和 `cfg` 一致？
- 相对链接是否都能打开？
- 翻译文件是否仍是 49 行结构？

## 不要做

- 不引入 dsh 的 YAML 元数据、文档网站或 `pnpm` 校验。
- 不复制 `AGENTS.md`、Agent Notes 或 dsh 的内部链接。
- 不为了凑字数删除限制、默认值、失败行为或兼容性说明。
