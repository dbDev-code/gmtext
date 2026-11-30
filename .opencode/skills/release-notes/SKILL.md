---
name: Release Notes
description: Use when preparing a Gmtext GitHub Release, including version choice, CHANGELOG updates, bilingual release notes, tagging, and publishing.
---

# Gmtext Release Notes

## 事实来源

- `Cargo.toml` 的 `version`。
- `CHANGELOG.md`，尤其是 `[Unreleased]`。
- `git tag --list` 和 `git log --oneline <last-tag>..HEAD`。
- 发布说明放在 `docs/release-notes/v<version>.md`。

不要凭记忆写版本号、默认值或平台行为。以当前代码和 CHANGELOG 为准。

## 版本规则

- 版本号先对齐 `Cargo.toml` 和 `CHANGELOG.md`，不要为了「第一个 Release」把 `0.1.2` 改成 `0.1.0`。
- 已有 tag 不能重复使用。先运行 `git tag --list`。
- 公开 Release 默认不是 pre-release；只有明确要测试版时才勾选。

## 流程

1. 读取事实来源，确认版本号和上一个 tag。
2. 把 `CHANGELOG.md` 的 `[Unreleased]` 并入即将发布的版本段，日期改成发布当天。
3. 写 `docs/release-notes/v<version>.md`，中英双语，结构一致。
4. 对照代码和 CHANGELOG 核实每条文案。不要写安装教程，不上传二进制。
5. 让用户先看文案；未经确认不打 tag、不发布。
6. 用户确认后提交并推送 `main`。
7. 创建 GitHub Release，最后检查 tag、正文渲染和 assets 为空。

## 发布说明格式

```md
[中文](#cn) | [English](#en)

<h2 id="cn">新增功能</h2>

- ...

<h2 id="cn-improvements">体验优化</h2>

- ...

<h2 id="cn-fixes">问题修复</h2>

- ...

<h2 id="en">New Features</h2>

...

完整变更记录 / Full changelog: [CHANGELOG.md](https://github.com/dbDev-code/gmtext/blob/main/CHANGELOG.md)
```

写作规范见 `../prose-standard/SKILL.md`：动词开头，一条一个变化，不写「秒开、丝滑、省心」这类无法验证的词。

## 发布方式

优先用 GitHub Release 页面或 GitHub CLI。`gh` 未安装时，用 REST API；一次请求会同时创建 tag 和 Release：

```powershell
$env:GITHUB_TOKEN = "<token>"

$body = @{
  tag_name = "v0.1.2"
  target_commitish = "main"
  name = "v0.1.2"
  body = Get-Content -Raw docs/release-notes/v0.1.2.md
  draft = $false
  prerelease = $false
} | ConvertTo-Json

Invoke-RestMethod `
  -Uri "https://api.github.com/repos/dbDev-code/gmtext/releases" `
  -Method Post `
  -Headers @{ Authorization = "Bearer $env:GITHUB_TOKEN"; Accept = "application/vnd.github+json" } `
  -ContentType "application/json; charset=utf-8" `
  -Body ([Text.Encoding]::UTF8.GetBytes($body))
```

- 必须保留 UTF-8 字节转换，否则中文正文可能乱码。
- token 需要 `repo` 权限；不要把它写进命令、日志或聊天记录。
- 不要附加二进制资产。README 负责说明构建方式。

## 完成后检查

- Release 的 tag 指向 `main` 的最新提交。
- 页面上的中文和英文都正常渲染。
- assets 为空。
- `CHANGELOG.md` 和 Release 正文的版本、日期、条目一致。
