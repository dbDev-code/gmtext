//! Line-level parity for the five README translations.
//!
//! The localized READMEs are intentionally line-aligned: line N in every file
//! describes the same section, bullet, table row, or code block.

use std::fs;
use std::path::Path;

const LANGUAGE_SWITCHER_LINE: usize = 10;

const READMES: [&str; 5] = [
    "README.md",
    "README.en.md",
    "README.ja.md",
    "README.ko.md",
    "README.es.md",
];

fn heading_level(line: &str) -> Option<usize> {
    let text = line.trim_start();
    let level = text.chars().take_while(|&c| c == '#').count();
    (level > 0 && text[level..].starts_with(' ')).then_some(level)
}

fn is_fence(line: &str) -> bool {
    line.trim_start().starts_with("```")
}

fn is_table_row(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

fn is_list_item(line: &str) -> bool {
    let text = line.trim_start();
    text.starts_with("- ")
        || text.starts_with("* ")
        || text
            .split_once(". ")
            .is_some_and(|(number, _)| number.chars().all(|c| c.is_ascii_digit()))
}

fn link_targets(line: &str) -> Vec<&str> {
    line.match_indices("](")
        .filter_map(|(index, _)| {
            let rest = &line[index + 2..];
            let end = rest.find(')')?;
            Some(rest[..end].trim())
        })
        .collect()
}

#[test]
fn readmes_stay_line_aligned() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let docs = READMES
        .iter()
        .map(|name| {
            let text = fs::read_to_string(root.join(name))
                .unwrap_or_else(|error| panic!("read {name}: {error}"));
            (*name, text.lines().map(str::to_owned).collect::<Vec<_>>())
        })
        .collect::<Vec<_>>();

    let (base_name, base) = &docs[0];
    for (name, lines) in &docs[1..] {
        assert_eq!(
            lines.len(),
            base.len(),
            "{name} has {} lines; {base_name} has {}. Keep translations line-aligned.",
            lines.len(),
            base.len()
        );

        let mut in_fence = false;
        for (index, (source, target)) in base.iter().zip(lines).enumerate() {
            let line = index + 1;
            assert_eq!(
                source.trim().is_empty(),
                target.trim().is_empty(),
                "{name}:{line} blank-line mismatch"
            );
            assert_eq!(
                heading_level(source),
                heading_level(target),
                "{name}:{line} heading level mismatch\nsource: {source}\ntarget: {target}"
            );
            assert_eq!(
                is_fence(source),
                is_fence(target),
                "{name}:{line} code fence mismatch"
            );
            assert_eq!(
                is_table_row(source),
                is_table_row(target),
                "{name}:{line} table-row mismatch\nsource: {source}\ntarget: {target}"
            );
            assert_eq!(
                is_list_item(source),
                is_list_item(target),
                "{name}:{line} list-item mismatch\nsource: {source}\ntarget: {target}"
            );

            if is_fence(source) {
                in_fence = !in_fence;
            } else if in_fence {
                assert_eq!(
                    source, target,
                    "{name}:{line} code block content must stay identical"
                );
            }

            // The language switcher line links to the other four translations,
            // so the target set intentionally differs per file.
            if line != LANGUAGE_SWITCHER_LINE {
                assert_eq!(
                    link_targets(source),
                    link_targets(target),
                    "{name}:{line} link targets differ\nsource: {source}\ntarget: {target}"
                );
            }
        }
    }

    for (name, lines) in &docs {
        let targets = link_targets(&lines[LANGUAGE_SWITCHER_LINE - 1]);
        assert_eq!(
            targets.len(),
            4,
            "{name}: language switcher must link four translations"
        );
        assert!(
            !targets.iter().any(|target| target == name),
            "{name}: language switcher must not link itself"
        );
        for target in targets {
            assert!(
                target.starts_with("README.") && target.ends_with(".md"),
                "{name}: unexpected language switcher target {target}"
            );
        }
    }
}
