# AGENTS.md

Gmtext is a Rust 2024 GPUI desktop editor and large-file viewer. `cargo test` is the
executable contract: structure, shortcuts, pins, doc parity, and changelog shape are
checked by tests. When this file and a test disagree, the test wins and this file is
wrong. `docs/architecture.md` carries the design rationale; do not restate it here.

## Rules a test cannot express

- **Never lose user data.** Saves stay atomic and preserve encoding, BOM, and EOL.
  File associations write `HKCU\Software\Classes` only. If a change could destroy
  unsaved work, stop and ask.
- **Keep the UI thread free.** File I/O, indexing, Markdown parsing, image decoding,
  and network work run off the GPUI thread, and cancellation must be honored when a
  tab closes or a newer request supersedes an older one.
- **Treat inputs as hostile.** File bytes, paths, regexes, Markdown, and image
  dimensions must not panic, slice UTF-8 mid-character, or allocate without a bound.
- **Thresholds are product decisions.** Do not change a limit or default to make a
  test pass; change it only with a behavior test and a changelog entry.
- **Platforms are part of the contract.** Windows-only code stays behind `cfg`;
  non-Windows builds keep compiling stubs.
- **Never game a check.** Fix the cause. Do not delete assertions, add `#[ignore]`,
  or use `git --no-verify` to get green.

## Judgment calls that need a human

- Ask before changing a public default, bumping a pinned GPUI version, or publishing
  a release.
- A user-visible change also updates the five READMEs, `docs/shortcuts.md`,
  `src/i18n.rs`, and `CHANGELOG.md` in the same change; the parity test catches
  drift but cannot tell that a new feature is missing.
- Report exactly which commands ran and what they printed. Never claim an unrun
  check passed.

## Where to look

- Failing test first, then the owning module under `src/engine/`, `src/markdown/`, or
  `src/ui/`.
- Build and platform prerequisites: `CONTRIBUTING.md`.
- Unfamiliar project skill: read its `SKILL.md` before applying it.
