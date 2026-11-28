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
cargo clippy --all-targets -- -D warnings

# Unit + integration tests
cargo test --locked

# 200 MB huge-file & 15 MB Markdown benchmark
cargo test --release --test huge_file_bench -- --ignored --nocapture

# Release binary
cargo build --release
```

## Pull Request Guidelines

1. Keep `src/engine/` and `src/markdown/` decoupled from GPUI UI types so core logic remains fast and independently testable.
2. Add unit or integration tests for new engine/parser features and update all three locales (`ZhCn`, `En`, `Ja`) in `src/i18n.rs` for any UI text changes.
3. Ensure `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test --locked` pass before opening a PR.
