# Contributing to Gmtext

Thank you for your interest in contributing to **Gmtext**!

## Development Prerequisites

- **Rust**: Stable toolchain (`edition = "2024"`, tested with Rust `1.99+`) with `clippy` and `rustfmt`.
- **Windows**: Visual Studio Build Tools (MSVC + Windows SDK).
- **Linux**: `libxcb-shape0-dev`, `libxcb-xfixes0-dev`, `libxkbcommon-dev`, `libxkbcommon-x11-dev`, `libfontconfig1-dev`, `libasound2-dev`, `libwayland-dev`.
- **macOS**: Xcode Command Line Tools.

## Local Workflow

```powershell
# Format check
cargo fmt --all -- --check

# Lint (CI treats warnings as errors)
cargo clippy --all-targets --locked -- -D warnings

# Unit + integration tests
cargo test --locked

# 200 MB huge-file & 15 MB Markdown benchmark
cargo test --release --test huge_file_bench -- --ignored --nocapture

# Release binary
cargo build --release
```

## Git Hooks

Enable the repository hooks once per clone:

```bash
git config core.hooksPath .githooks
```

- `pre-commit` checks whitespace, runs `cargo fmt` when Rust files are staged, and checks README/CHANGELOG/docs consistency when documentation changes.
- `pre-push` runs `cargo fmt`, `cargo clippy`, and `cargo test`.

CI still owns the full Windows/Linux/macOS matrix.

## Versioning

Gmtext uses [semantic versions](https://semver.org/spec/v2.0.0.html). This follows the lightweight half of what [dbx](https://github.com/t8y2/dbx) does for its app: one version number, and git tags named `vX.Y.Z`.

- The version is the `version` field in `Cargo.toml`. Do not keep a second copy in code.
- `CHANGELOG.md` must contain a `## [x.y.z]` section for that same version before the change is merged. The file already follows Keep a Changelog.
- A release is a git tag `vX.Y.Z` on the commit whose `Cargo.toml` version is `X.Y.Z`. There is no publish script.

## Pull Request Guidelines

1. Keep `src/engine/` and `src/markdown/` decoupled from GPUI UI types so core logic remains fast and independently testable.
2. Add unit or integration tests for new engine/parser features and update all three locales (`ZhCn`, `En`, `Ja`) in `src/i18n.rs` for any UI text changes.
3. Ensure `cargo fmt --all -- --check`, `cargo clippy --all-targets --locked -- -D warnings`, and `cargo test --locked` pass before opening a PR.
