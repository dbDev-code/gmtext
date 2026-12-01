# AGENTS.md

Gmtext is a read-only desktop viewer for very large text and Markdown. It is a Rust 2024 application built with GPUI (`gpui-pre`) and `gpui-component`. Read `README.md` and `docs/architecture.md` before changing `src/engine/` or `src/markdown/`.

## Entry points

- `src/lib.rs` exports only UI-independent modules: `config`, `engine`, `file_assoc`, `i18n`, `markdown`, `pathnorm`, `single_instance`.
- `src/main.rs` owns the binary-only `actions` and `ui` modules. Integration tests cannot reach UI code through `gmtext::`.
- `src/ui/shell/` is one window's chrome: `shell/app_shell/` is the root view (`GmtextApp`), with the command palette, side panels, tray and welcome page. `src/ui/document/` holds everything drawn inside a tab (`tab_session/`, `text_viewport/`, `markdown_view/`, tables, search, split view). `src/ui/common/` holds widgets shared by both. `src/ui/settings_modal/` is split by section.
- `src/actions.rs` is the source of truth for keybindings. `docs/shortcuts.md` and the README shortcut tables must follow it.
- `build.rs` embeds `assets/icons/gmtext.ico` as Windows resource id `1`. Moving or removing the icon breaks the taskbar and Explorer icon build.

## Commands

```sh
cargo run --release -- path/to/file.md
cargo build --release
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo test --locked <test_name>            # single test
cargo test --locked --test engine_integration
cargo test --release --test huge_file_bench -- --ignored --nocapture
```

- `huge_file_bench` is ignored and allocates roughly 200 MB of text plus 15 MB of Markdown. Run it only for engine, indexing, or Markdown performance changes.
- `single_instance_handshake` is Windows-only and skips when an instance already owns the named pipe.
- CI is `.github/workflows/ci.yml`: rustfmt on Ubuntu; clippy and tests on Windows, Linux, and macOS. Do not claim a platform works without checking its `cfg`.

## Git hooks

Enable the repository hooks once per clone:

```bash
git config core.hooksPath .githooks
```

- `pre-commit` checks whitespace, runs rustfmt for staged Rust files, and runs documentation tests when README, CHANGELOG, docs, or skills change.
- `pre-push` runs rustfmt, clippy, and the full test suite.
- On Windows with `core.autocrlf=true`, plain `cargo fmt --all -- --check` reports every file as the wrong newline style. The hooks pass `--config newline_style=Windows`; do not renormalize the repository to silence it.

## Engine and Markdown limits

- Keep `src/engine/` and `src/markdown/` free of GPUI types. Core logic must stay testable without a window.
- Files up to 4 MiB use an in-memory backing store; larger files use a read-only `memmap2::Mmap`. Do not load large files into a `Vec` for display or search.
- The first 4 MiB is indexed synchronously for the first screen; the rest is indexed in background chunks. Closing a tab must cancel its indexer.
- `MAX_DISPLAY_LINE_BYTES` is 16 KiB. Longer physical lines become scrollable virtual segments; never slice UTF-8 at a non-character boundary.
- `MAX_COPY_BYTES` is 32 MiB and `CHECKPOINT_STRIDE` is 64.
- Markdown preview is limited to 10 MiB; larger files open in source mode with an explicit preview action.
- Validate images before handing them to GPUI `img`: 20 MiB, 8192 px edge, 16 M pixels, and 512 KiB SVG. Invalid images render a placeholder.
- Markdown nesting stops at depth 32. Parser failures become preview errors, not process panics.

## UI and platform

- GPUI versions are pinned: `gpui-pre = 0.3.14` and `gpui-component 0.11.0`. Do not bump them without adapting every affected API.
- File I/O, indexing, Markdown parsing, image decoding, and network work must not run on the GPUI UI thread.
- Windows-only features: file associations, tray, and single-instance named-pipe coordination. Non-Windows builds must keep their compiling stubs.
- File associations write `HKCU` only. Never write Windows `UserChoice` directly; the final binding is owned by the system Default Apps UI.
- The settings "default file opener" buttons register associations and open Windows Default Apps. Do not promise per-row direct default changes.
- UI strings live in `src/i18n.rs`. Update `ZhCn`, `En`, and `Ja` together; the locale test rejects empty strings. Keep the existing tone and capitalization of the English table.

## Documentation and releases

- Five READMEs are line-aligned: `README.md`, `README.en.md`, `README.ja.md`, `README.ko.md`, `README.es.md`. Edit the same line numbers in all five.
- `cargo test --test readme_translation_parity` checks line count, headings, fences, table/list rows, link targets, and code blocks.
- `README.md` is the Chinese canonical file. Use `docs-translation` for README work and `docs-maintenance` for links, versions, shortcuts, and architecture facts.
- `CHANGELOG.md` must contain a section for the `Cargo.toml` version. `cargo test --test repo_consistency` enforces that and checks relative Markdown links.
- The version lives only in `Cargo.toml`; release tags are `vX.Y.Z` and there is no publish script. Releases currently attach source only: no binaries and no installation section.
- Use the `release-notes` skill before preparing a GitHub Release, and `prose-standard` for user-facing copy.

## Before finishing

- Match checks to the change: docs-only changes need the parity and repo-consistency tests plus `git diff --check`; engine or Markdown changes need focused tests and `cargo test --locked`; UI or i18n changes need the i18n test and a visual check when possible.
- `cargo test --locked` includes the parity and repository consistency tests. CI runs it on all three platforms.
- Load `code-review` for reviews and `pre-push-checks` before pushing. Report the exact commands run and their results; never claim an unrun check passed.
