---
name: pre-push-checks
description: Use before pushing a Gmtext branch or claiming checks pass. Selects the smallest cargo checks that cover the diff, then reports exactly what ran and what did not.
---

# Gmtext Pre-Push Checks

## 先看改动范围

```powershell
git status --short --branch
git diff --stat
git diff --check
```

按改动选择检查，不无脑跑全套。CI 的完整矩阵在 `.github/workflows/ci.yml`，本地只补最小证据。

## 选择检查

| 改动 | 至少运行 |
| --- | --- |
| 只有文档、README、CHANGELOG | `cargo test --test readme_translation_parity`、`git diff --check` |
| 任意 Rust 代码 | `cargo fmt --all -- --check` |
| Rust 代码 | `cargo clippy --all-targets --locked -- -D warnings` |
| 单个模块或函数 | `cargo test --locked <相关测试名>` |
| `src/engine/`、`src/markdown/`、配置、搜索、编码 | `cargo test --locked` |
| UI 文案 / i18n | `cargo test --locked i18n`，并检查三套语言 |
| Windows 文件关联、托盘、单实例 | 相关单元测试；无法自动验证的写清手动检查项 |
| 发布说明 | 对照 `CHANGELOG.md`，运行 `git diff --check` |

完整命令参考 `CONTRIBUTING.md`：

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

## 规则

- 不能声称“检查通过”而实际没跑；报告里列出运行的命令和结果。
- 测试失败时先定位原因，不要为了过检查删断言或加忽略。
- 新增非平凡逻辑要有测试或说明为什么不需要。
- 大文件基准测试默认忽略；只有改动 `src/engine/` 的性能路径时才运行：

```powershell
cargo test --release --test huge_file_bench -- --ignored --nocapture
```

- 不用 `--no-verify` 绕过钩子；不 force-push 别人的分支。

## 完成报告

```text
改动范围：...
已运行：...
结果：...
未运行：...（原因）
```
