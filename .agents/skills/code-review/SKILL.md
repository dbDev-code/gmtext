---
name: Code Review
description: Use when reviewing a Gmtext pull request or local diff. Focuses on Rust and GPUI correctness, large-file safety, UI-thread blocking, platform differences, i18n, and test coverage.
---

# Gmtext Code Review

先确认审查范围：`git diff --stat`、`git diff`，再读被改函数和调用方，不能只看 diff。优先看正确性、数据安全、UI 卡顿和跨平台行为；风格问题放最后。

## 必查项

1. **用户输入不能触发 panic**
   检查 `unwrap`、`expect`、切片索引、`[..n]`、除零和 UTF-8 字符边界。文件内容、路径、正则、Markdown 和图片尺寸都视为不可信输入。

2. **大文件路径**
   检查 mmap 边界、文件在磁盘上变化、行索引溢出、超长单行分段、复制上限和后台索引取消。改动 `src/engine/` 时，必须有对应测试或说明为什么不需要。

3. **UI 线程不能阻塞**
   文件读取、索引、Markdown 解析、图片解码和网络请求不能放在 GPUI 主线程。检查取消标志、任务生命周期和标签页关闭后的回调。

4. **GPUI 生命周期和重入**
   检查 `Context` / `Entity` 更新是否在正确线程，回调是否在销毁后仍触发，设置弹窗、搜索栏和 picker 是否正确挂载和卸载。

5. **平台差异**
   Windows 专属代码放在 `#[cfg(target_os = "windows")]` 下；macOS 快捷键要有 `cmd-*` 绑定；Linux 构建不能引用 Windows API。检查托盘、文件关联和单实例逻辑。

6. **错误处理**
   失败要保留原因并给用户可见反馈。不能空 `catch`/忽略 `Result` 后继续使用无效状态。注册表写入、文件打开、配置持久化和剪贴板操作要有失败路径。

7. **i18n**
   新增 UI 文案必须同时更新 `src/i18n.rs` 的 zh-CN、en、ja 三套字符串，并保持 i18n 非空测试通过。不要硬编码用户可见文本。

8. **测试**
   非平凡分支、解析器、编码、搜索、行索引和设置行为要有测试。测试要覆盖边界，不依赖时间或执行顺序。

9. **文档同步**
   README、`docs/shortcuts.md`、`docs/architecture.md`、`CHANGELOG.md` 的事实要跟代码一致；翻译文件保持逐行对齐。

## 审查流程

1. 读 `CONTRIBUTING.md` 和 `.github/workflows/ci.yml`，确认项目要求。
2. 读 diff 和相关调用方，画出数据流。
3. 按上面的必查项找阻断问题，记录 `文件:行号` 和触发条件。
4. 运行最小相关检查：
   - `cargo fmt --all -- --check`
   - `cargo clippy --all-targets --locked -- -D warnings`
   - 相关 `cargo test --locked <name>`
5. 输出分三组：阻断、建议、未验证。不要把没有证据的猜测写成结论。

## 明确不作为问题

- 纯格式差异，如果 `cargo fmt` 已经覆盖。
- 与本次改动无关的旧代码。
- 没有复现路径的性能猜测。
- 为了“更简洁”要求删掉错误处理、限制说明或平台判断。
