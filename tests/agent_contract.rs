//! Executable project contract for rules that used to live in prose.
//!
//! Each test fails with the action needed to restore the invariant, so the
//! failure message is the instruction. Keep this file free of crate imports:
//! it must stay fast enough to run on every documentation-only change.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const AGENTS_MD_BYTE_BUDGET: usize = 4096;

const READMES: [&str; 5] = [
    "README.md",
    "README.en.md",
    "README.ja.md",
    "README.ko.md",
    "README.es.md",
];

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn collect_rs(directory: &Path, output: &mut Vec<PathBuf>) {
    if !directory.is_dir() {
        return;
    }
    for entry in fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("read directory {}: {error}", directory.display()))
    {
        let path = entry
            .unwrap_or_else(|error| panic!("read {}: {error}", directory.display()))
            .path();
        if path.is_dir() {
            collect_rs(&path, output);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            output.push(path);
        }
    }
}

fn backticked(line: &str) -> impl Iterator<Item = &str> {
    line.split('`').skip(1).step_by(2)
}

fn is_chord(text: &str) -> bool {
    let text = text.trim();
    let modifier = ["Ctrl+", "Cmd+", "Alt+", "Shift+"]
        .iter()
        .any(|prefix| text.starts_with(prefix));
    let function_key = text
        .strip_prefix('F')
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()));
    modifier || function_key || text == "Escape"
}

fn normalize_chord(text: &str) -> String {
    text.trim().to_ascii_lowercase().replace('+', "-")
}

fn chords_in(text: &str) -> BTreeSet<String> {
    text.lines()
        .flat_map(backticked)
        .filter(|token| is_chord(token))
        .map(normalize_chord)
        .collect()
}

/// `(chord, action, is_unscoped)` for every `KeyBinding::new` in
/// `src/actions.rs::register_keybindings`.
fn registered_bindings(text: &str) -> Vec<(String, String, bool)> {
    let mut bindings = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if line.contains("fn register_keybindings") {
            inside = true;
            continue;
        }
        if !inside {
            continue;
        }
        if line == "}" {
            break;
        }
        let Some(rest) = line.trim().strip_prefix("KeyBinding::new(\"") else {
            continue;
        };
        let (chord, rest) = rest
            .split_once("\", ")
            .unwrap_or_else(|| panic!("unparsable KeyBinding line: {line}"));
        let (action, scope) = rest
            .split_once(", ")
            .unwrap_or_else(|| panic!("unparsable KeyBinding line: {line}"));
        bindings.push((
            normalize_chord(chord),
            action.trim().to_string(),
            scope.trim().starts_with("None"),
        ));
    }
    assert!(
        bindings.len() > 40,
        "expected the keybinding table, parsed only {}",
        bindings.len()
    );
    bindings
}

#[test]
fn core_modules_stay_ui_free() {
    let root = root();
    let lib = read(&root.join("src/lib.rs"));
    let modules: Vec<&str> = lib
        .lines()
        .filter_map(|line| line.trim().strip_prefix("pub mod "))
        .map(|name| name.trim_end_matches(';'))
        .collect();
    assert!(
        !modules.is_empty(),
        "src/lib.rs must export the UI-independent modules"
    );

    let mut files = Vec::new();
    for module in modules {
        let file = root.join("src").join(format!("{module}.rs"));
        if file.exists() {
            files.push(file);
        } else {
            collect_rs(&root.join("src").join(module), &mut files);
        }
    }

    let mut offenders = Vec::new();
    for file in files {
        if read(&file).contains("gpui") {
            offenders.push(
                file.strip_prefix(root)
                    .unwrap_or(&file)
                    .display()
                    .to_string(),
            );
        }
    }
    assert!(
        offenders.is_empty(),
        "modules exported from src/lib.rs must not mention gpui; move them under src/ui/:\n  {}",
        offenders.join("\n  ")
    );
}

#[test]
fn pinned_gpui_versions_match_the_build_contract() {
    let manifest = read(&root().join("Cargo.toml"));
    let line = |name: &str| {
        manifest
            .lines()
            .find(|line| line.trim_start().starts_with(name))
            .unwrap_or_else(|| panic!("Cargo.toml has no {name} dependency"))
    };
    assert!(
        line("gpui =").contains("version = \"=0.3.14\""),
        "pin the gpui-pre adapter with '=0.3.14'; bumping it requires adapting the UI"
    );
    assert!(
        line("gpui_platform =").contains("version = \"=0.3.14\""),
        "pin gpui-pre-platform with '=0.3.14' to match gpui"
    );
    assert!(
        line("gpui_platform =").contains("font-kit"),
        "enable gpui-pre-platform font-kit so macOS renders text"
    );
    assert!(
        line("gpui-component =").contains("version = \"0.11.0\""),
        "pin gpui-component to '0.11.0'; bumping it requires adapting the UI"
    );
}

#[test]
fn documented_shortcuts_match_registered_bindings() {
    let registered = registered_bindings(&read(&root().join("src/actions.rs")));
    let docs = read(&root().join("docs/shortcuts.md"));
    let documented = chords_in(&docs);

    let registered_scoped: BTreeSet<String> = registered
        .iter()
        .filter(|(chord, _, _)| !chord.starts_with("cmd-"))
        .map(|(chord, _, _)| chord.clone())
        .collect();

    let undocumented: Vec<&String> = documented.difference(&registered_scoped).collect();
    assert!(
        undocumented.is_empty(),
        "docs/shortcuts.md documents chords that no KeyBinding registers: {undocumented:?}\n\
         Add the binding in src/actions.rs or remove the row."
    );

    let mut action_chords: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (chord, action, unscoped) in &registered {
        if *unscoped && !chord.starts_with("cmd-") {
            action_chords
                .entry(action)
                .or_default()
                .insert(chord.clone());
        }
    }
    let undocumented_actions: Vec<String> = action_chords
        .iter()
        .filter(|(_, chords)| chords.is_disjoint(&documented))
        .map(|(action, chords)| format!("{action} ({chords:?})"))
        .collect();
    assert!(
        undocumented_actions.is_empty(),
        "these application-wide actions have no row in docs/shortcuts.md: {undocumented_actions:?}\n\
         Add a row (chord + zh label + English action label)."
    );
}

#[test]
fn readme_shortcut_tables_are_a_subset_of_the_shortcuts_doc() {
    let docs = chords_in(&read(&root().join("docs/shortcuts.md")));
    let registered: BTreeSet<String> = registered_bindings(&read(&root().join("src/actions.rs")))
        .into_iter()
        .map(|(chord, _, _)| chord)
        .collect();

    for name in READMES {
        let text = read(&root().join(name));
        let chords = chords_in(&text);
        let unsupported: Vec<&String> = chords
            .difference(&registered)
            .filter(|chord| !chord.starts_with("cmd-"))
            .collect();
        assert!(
            unsupported.is_empty(),
            "{name} documents unregistered chords: {unsupported:?}"
        );
        let missing: Vec<&String> = chords.difference(&docs).collect();
        assert!(
            missing.is_empty(),
            "{name} shortcut rows are missing from docs/shortcuts.md: {missing:?}"
        );
    }
}

#[test]
fn lib_exports_every_ui_independent_module() {
    let root = root();
    let lib = read(&root.join("src/lib.rs"));
    let exported: BTreeSet<&str> = lib
        .lines()
        .filter_map(|line| line.trim().strip_prefix("pub mod "))
        .map(|name| name.trim_end_matches(';'))
        .collect();

    for name in &exported {
        let path = root.join("src").join(format!("{name}.rs"));
        let directory = root.join("src").join(name).join("mod.rs");
        assert!(
            path.exists() || directory.exists(),
            "src/lib.rs exports `{name}` but src/{name}.rs and src/{name}/mod.rs are missing"
        );
    }

    assert!(
        !exported.contains("ui") && !exported.contains("actions"),
        "src/lib.rs must stay UI-free: `ui` and `actions` belong to the binary (src/main.rs)"
    );

    let mut modules = Vec::new();
    for entry in fs::read_dir(root.join("src")).expect("read src") {
        let path = entry.expect("read src entry").path();
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("");
        if path.is_dir() {
            let directory = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if directory != "ui" {
                modules.push(directory.to_string());
            }
        } else if path.extension().is_some_and(|extension| extension == "rs")
            && !matches!(name, "lib" | "main" | "actions")
        {
            modules.push(name.to_string());
        }
    }
    for module in modules {
        assert!(
            exported.contains(module.as_str()),
            "src/{module} is UI-independent but missing from src/lib.rs; expose it or move it under src/ui/"
        );
    }
}

#[test]
fn architecture_map_covers_source_modules() {
    let root = root();
    let architecture = read(&root.join("docs/architecture.md"));

    for pattern in ["src/engine", "src/markdown"] {
        let mut files = Vec::new();
        collect_rs(&root.join(pattern), &mut files);
        for file in files {
            let name = file
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if name == "mod.rs" {
                continue;
            }
            assert!(
                architecture.contains(name),
                "docs/architecture.md is missing src/{pattern}/{name}; add one line describing it"
            );
        }
    }

    for entry in fs::read_dir(root.join("src")).expect("read src") {
        let path = entry.expect("read src entry").path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if path.extension().is_some_and(|extension| extension == "rs")
            && !matches!(name, "lib.rs" | "main.rs")
        {
            assert!(
                architecture.contains(name),
                "docs/architecture.md is missing src/{name}; add it to the source map"
            );
        }
    }

    for token in backticked(&architecture) {
        let token = token.trim();
        if !token.starts_with("src/") || token.contains('*') {
            continue;
        }
        let resolved = root.join(token.trim_end_matches('/'));
        assert!(
            resolved.exists(),
            "docs/architecture.md points at a missing path: `{token}`"
        );
    }
}

#[test]
fn changelog_translations_list_the_same_versions() {
    let versions = |name: &str| -> Vec<String> {
        read(&root().join(name))
            .lines()
            .filter_map(|line| {
                let rest = line.trim().strip_prefix("## [")?;
                Some(rest.split(']').next().unwrap_or("").to_string())
            })
            .collect()
    };
    let english = versions("CHANGELOG.md");
    let chinese = versions("CHANGELOG.zh.md");
    assert_eq!(
        english, chinese,
        "CHANGELOG.md and CHANGELOG.zh.md must list the same release sections in the same order"
    );
}

#[test]
fn file_associations_never_write_userchoice() {
    let text = read(&root().join("src/file_assoc.rs"));
    for forbidden in ["FileExts", "UserChoice\\"] {
        assert!(
            !text.contains(forbidden),
            "src/file_assoc.rs must write HKCU\\Software\\Classes only; \
             it must not touch {forbidden:?} (UserChoice is owned by the Windows Default Apps UI)"
        );
    }
}

#[test]
fn agents_md_stays_within_its_context_budget() {
    let agents = root().join("AGENTS.md");
    let length = fs::metadata(&agents)
        .unwrap_or_else(|error| panic!("stat {}: {error}", agents.display()))
        .len() as usize;
    assert!(
        length <= AGENTS_MD_BYTE_BUDGET,
        "AGENTS.md is {length} bytes; the budget is {AGENTS_MD_BYTE_BUDGET}.\n\
         Move the rule into tests/agent_contract.rs or a doc, and delete the prose."
    );
}
