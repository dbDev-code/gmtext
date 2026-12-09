//! Repository-level consistency checks that run with `cargo test`.
//!
//! Manifest and changelog versions agree, relative Markdown links resolve,
//! release notes keep their bilingual shape, and project skills (when present)
//! keep discoverable metadata.

use std::fs;
use std::path::{Path, PathBuf};

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn package_version(manifest: &str) -> String {
    let mut in_package = false;
    for line in manifest.lines() {
        let text = line.trim();
        if text.starts_with('[') {
            in_package = text == "[package]";
            continue;
        }
        if in_package
            && text.starts_with("version")
            && let Some(version) = text.split('"').nth(1)
        {
            return version.to_string();
        }
    }
    panic!("Cargo.toml has no [package] version");
}

fn changelog_version(changelog: &str) -> String {
    changelog
        .lines()
        .find_map(|line| {
            let text = line.trim();
            let rest = text.strip_prefix("## [")?;
            let end = rest.find(']')?;
            let version = &rest[..end];
            (version != "Unreleased").then(|| version.to_string())
        })
        .unwrap_or_else(|| panic!("CHANGELOG.md has no released version section"))
}

fn collect_markdown(directory: &Path, output: &mut Vec<PathBuf>) {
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
            collect_markdown(&path, output);
        } else if path.extension().is_some_and(|extension| extension == "md") {
            output.push(path);
        }
    }
}

fn markdown_link_targets(line: &str) -> Vec<&str> {
    line.match_indices("](")
        .filter_map(|(index, _)| {
            let rest = &line[index + 2..];
            let end = rest.find(')')?;
            rest[..end].split_whitespace().next()
        })
        .collect()
}

fn has_scheme(target: &str) -> bool {
    let Some((scheme, _)) = target.split_once(':') else {
        return false;
    };
    !scheme.is_empty()
        && scheme
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "+-.".contains(character))
}

#[test]
fn cargo_version_matches_changelog() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let version = package_version(&read(&root.join("Cargo.toml")));
    let changelog = changelog_version(&read(&root.join("CHANGELOG.md")));
    assert_eq!(
        version, changelog,
        "Cargo.toml version {version} != newest CHANGELOG.md version {changelog}"
    );
}

#[test]
fn relative_markdown_links_resolve() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for name in [
        "README.md",
        "README.en.md",
        "README.ja.md",
        "README.ko.md",
        "README.es.md",
        "CHANGELOG.md",
        "CONTRIBUTING.md",
        "AGENTS.md",
        ".github/PULL_REQUEST_TEMPLATE.md",
    ] {
        files.push(root.join(name));
    }
    collect_markdown(&root.join("docs"), &mut files);
    collect_markdown(&root.join(".agents/skills"), &mut files);

    for file in files {
        let text = read(&file);
        let mut in_fence = false;
        for (index, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("```") {
                in_fence = !in_fence;
                continue;
            }
            if in_fence {
                continue;
            }
            for target in markdown_link_targets(line) {
                if target.starts_with('#')
                    || target.starts_with('/')
                    || target.starts_with("//")
                    || has_scheme(target)
                {
                    continue;
                }
                let path = target
                    .split(['#', '?'])
                    .next()
                    .unwrap_or("")
                    .replace("%20", " ");
                if path.is_empty() {
                    continue;
                }
                let resolved = file.parent().unwrap_or(root).join(path);
                assert!(
                    resolved.exists(),
                    "{}:{} broken Markdown link: {target}",
                    file.display(),
                    index + 1
                );
            }
        }
    }
}

#[test]
fn release_notes_keep_bilingual_shape() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let version = package_version(&read(&root.join("Cargo.toml")));
    let notes = root.join(format!("docs/release-notes/v{version}.md"));
    if !notes.exists() {
        return;
    }
    let text = read(&notes);
    for marker in [
        "[中文](#cn)",
        "[English](#en)",
        "<h2 id=\"cn\">",
        "<h2 id=\"en\">",
    ] {
        assert!(
            text.contains(marker),
            "{} is missing {marker}",
            notes.display()
        );
    }
}

#[test]
fn project_skills_have_discoverable_frontmatter() {
    let skills = Path::new(env!("CARGO_MANIFEST_DIR")).join(".agents/skills");
    if !skills.is_dir() {
        return;
    }
    let mut checked = 0;
    for entry in
        fs::read_dir(&skills).unwrap_or_else(|error| panic!("read {}: {error}", skills.display()))
    {
        let entry = entry.expect("read skill entry");
        if !entry.path().is_dir() {
            continue;
        }
        let file = entry.path().join("SKILL.md");
        assert!(file.exists(), "{} has no SKILL.md", entry.path().display());
        let text = read(&file);
        let mut lines = text.lines();
        assert_eq!(
            lines.next(),
            Some("---"),
            "{} must start with frontmatter",
            file.display()
        );
        let frontmatter = lines
            .take_while(|line| line.trim() != "---")
            .collect::<Vec<_>>()
            .join("\n");
        let expected_name = format!("name: {}", entry.file_name().to_string_lossy());
        assert!(
            frontmatter.lines().any(|line| line.trim() == expected_name),
            "{} frontmatter name must match its directory ({expected_name})",
            file.display()
        );
        assert!(
            frontmatter.contains("description:"),
            "{} has no frontmatter description",
            file.display()
        );
        checked += 1;
    }
    assert!(
        checked > 0 || !skills.is_dir(),
        "expected project skills, found {checked}"
    );
}
