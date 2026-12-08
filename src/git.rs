//! Pure-Rust Git repository inspector, diff loader, and staging/revert helpers.
//!
//! Shells out to system `git` (`core.quotepath=false`) off the UI thread so large
//! repositories, CJK filenames, and file-system locks stay responsive without
//! linking C libraries.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use anyhow::{Context, bail};
use similar::{DiffOp, TextDiff};

use crate::engine::Document;
use crate::engine::buffer::{LineEnding, atomic_write_file, encode_for_save, normalize_to_lf};
use crate::engine::diff::MAX_DIFF_BYTES;
use crate::engine::encoding::{TextEncoding, decode_line, detect_encoding, is_likely_binary};
use crate::pathnorm::normalize_lexical;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const MAX_UNTRACKED_LINE_COUNT_BYTES: u64 = 512 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GitChangeKind {
    Deleted,
    Untracked,
    Renamed,
    Added,
    TypeChanged,
    Modified,
    Conflicted,
}

impl GitChangeKind {
    pub const fn badge_letter(self) -> &'static str {
        match self {
            GitChangeKind::Modified => "M",
            GitChangeKind::Added => "A",
            GitChangeKind::Deleted => "D",
            GitChangeKind::Renamed => "R",
            GitChangeKind::Untracked => "U",
            GitChangeKind::TypeChanged => "T",
            GitChangeKind::Conflicted => "!",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GitDiffSection {
    Staged,
    Unstaged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitFileChange {
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub orig_path: Option<String>,
    pub kind: GitChangeKind,
    pub section: GitDiffSection,
    pub added: Option<usize>,
    pub deleted: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitRepoSnapshot {
    pub repo_root: PathBuf,
    pub branch: String,
    pub staged: Vec<GitFileChange>,
    pub changes: Vec<GitFileChange>,
    pub tree_badges: HashMap<PathBuf, GitChangeKind>,
    pub total_added: usize,
    pub total_deleted: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum GitRepoStatus {
    #[default]
    NotInRepo,
    GitMissing,
    Ready(GitRepoSnapshot),
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitFileDiffPayload {
    pub left_label: String,
    pub right_label: String,
    pub left_text: String,
    pub right_text: String,
    pub is_binary: bool,
    pub too_large: bool,
    pub can_revert_hunk: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GutterDiffKind {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GutterDiffMark {
    pub start_line: usize,
    pub end_line: usize,
    pub kind: GutterDiffKind,
}

pub fn badge_path_key(path: &Path) -> PathBuf {
    let normalized = normalize_lexical(path);
    if cfg!(target_os = "windows") {
        PathBuf::from(
            normalized
                .to_string_lossy()
                .replace('/', "\\")
                .to_ascii_lowercase(),
        )
    } else {
        normalized
    }
}

fn new_git_command(repo_dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-c")
        .arg("core.quotepath=false")
        .current_dir(repo_dir);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

enum RawGitOutput {
    Ok(Vec<u8>),
    Failed { code: Option<i32>, stderr: String },
    MissingBinary,
}

fn run_git_raw(repo_dir: &Path, args: &[&str]) -> anyhow::Result<RawGitOutput> {
    let mut cmd = new_git_command(repo_dir);
    cmd.args(args);
    match cmd.output() {
        Ok(out) => {
            if out.status.success() {
                Ok(RawGitOutput::Ok(out.stdout))
            } else {
                Ok(RawGitOutput::Failed {
                    code: out.status.code(),
                    stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
                })
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(RawGitOutput::MissingBinary),
        Err(err) => Err(err.into()),
    }
}

enum DiscoverRoot {
    Found(PathBuf),
    NotInRepo,
    GitMissing,
    Error(String),
}

fn discover_repo_root(folder: &Path) -> DiscoverRoot {
    let probe_dir = if folder.is_file() {
        folder.parent().unwrap_or(folder)
    } else {
        folder
    };
    if !probe_dir.exists() {
        return DiscoverRoot::NotInRepo;
    }
    match run_git_raw(probe_dir, &["rev-parse", "--show-toplevel"]) {
        Ok(RawGitOutput::Ok(stdout)) => {
            let text = String::from_utf8_lossy(&stdout).trim().to_owned();
            if text.is_empty() {
                DiscoverRoot::NotInRepo
            } else {
                let path = if cfg!(target_os = "windows") {
                    PathBuf::from(text.replace('/', "\\"))
                } else {
                    PathBuf::from(text)
                };
                DiscoverRoot::Found(normalize_lexical(&path))
            }
        }
        Ok(RawGitOutput::MissingBinary) => DiscoverRoot::GitMissing,
        Ok(RawGitOutput::Failed { stderr, .. }) => {
            if stderr.contains("not a git repository") {
                DiscoverRoot::NotInRepo
            } else {
                DiscoverRoot::Error(stderr)
            }
        }
        Err(err) => DiscoverRoot::Error(err.to_string()),
    }
}

fn join_repo_rel(repo_root: &Path, rel_path: &str) -> PathBuf {
    let mut out = repo_root.to_path_buf();
    for part in rel_path.split(['/', '\\']) {
        if !part.is_empty() && part != "." {
            out.push(part);
        }
    }
    normalize_lexical(&out)
}

fn validate_rel_path(rel_path: &str) -> anyhow::Result<()> {
    if rel_path.is_empty() {
        bail!("empty git path");
    }
    let path = Path::new(rel_path);
    for comp in path.components() {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("unsafe relative git path: {rel_path}");
            }
        }
    }
    Ok(())
}

fn kind_from_status_char(ch: u8) -> GitChangeKind {
    match ch {
        b'A' => GitChangeKind::Added,
        b'D' => GitChangeKind::Deleted,
        b'R' | b'C' => GitChangeKind::Renamed,
        b'T' => GitChangeKind::TypeChanged,
        b'U' => GitChangeKind::Conflicted,
        b'?' => GitChangeKind::Untracked,
        _ => GitChangeKind::Modified,
    }
}

/// Parses `git status --porcelain=v2 --branch -z -uall` output safely.
pub fn parse_porcelain_v2_z(
    bytes: &[u8],
    repo_root: &Path,
) -> (String, Vec<GitFileChange>, Vec<GitFileChange>) {
    let mut branch = String::new();
    let mut oid_short = String::new();
    let mut staged = Vec::new();
    let mut changes = Vec::new();

    let mut records = bytes.split(|&b| b == 0);
    while let Some(rec) = records.next() {
        if rec.is_empty() {
            continue;
        }
        let line = String::from_utf8_lossy(rec);
        if let Some(rest) = line.strip_prefix("# branch.head ") {
            let trimmed = rest.trim();
            if trimmed != "(detached)" && !trimmed.is_empty() {
                branch = trimmed.to_owned();
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("# branch.oid ") {
            let oid = rest.trim();
            if oid != "(initial)" && oid.len() >= 7 {
                oid_short = oid[..7].to_owned();
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }

        let b = rec;
        if b.starts_with(b"? ") {
            let rel = String::from_utf8_lossy(&b[2..]).into_owned();
            changes.push(GitFileChange {
                abs_path: join_repo_rel(repo_root, &rel),
                rel_path: rel,
                orig_path: None,
                kind: GitChangeKind::Untracked,
                section: GitDiffSection::Unstaged,
                added: None,
                deleted: None,
            });
            continue;
        }

        if b.starts_with(b"1 ") && b.len() > 5 {
            let xy = &b[2..4];
            let mut fields = line.splitn(9, ' ');
            let Some(rel_raw) = fields.nth(8) else {
                continue;
            };
            let rel = rel_raw.to_owned();
            let abs = join_repo_rel(repo_root, &rel);
            if xy[0] != b'.' {
                staged.push(GitFileChange {
                    rel_path: rel.clone(),
                    abs_path: abs.clone(),
                    orig_path: None,
                    kind: kind_from_status_char(xy[0]),
                    section: GitDiffSection::Staged,
                    added: None,
                    deleted: None,
                });
            }
            if xy[1] != b'.' {
                changes.push(GitFileChange {
                    rel_path: rel,
                    abs_path: abs,
                    orig_path: None,
                    kind: kind_from_status_char(xy[1]),
                    section: GitDiffSection::Unstaged,
                    added: None,
                    deleted: None,
                });
            }
            continue;
        }

        if b.starts_with(b"2 ") && b.len() > 5 {
            let xy = &b[2..4];
            let mut fields = line.splitn(10, ' ');
            let Some(new_rel_raw) = fields.nth(9) else {
                continue;
            };
            let new_rel = new_rel_raw.to_owned();
            let orig_rel = records
                .next()
                .map(|r| String::from_utf8_lossy(r).into_owned());
            let abs = join_repo_rel(repo_root, &new_rel);
            if xy[0] != b'.' {
                staged.push(GitFileChange {
                    rel_path: new_rel.clone(),
                    abs_path: abs.clone(),
                    orig_path: orig_rel.clone(),
                    kind: kind_from_status_char(xy[0]),
                    section: GitDiffSection::Staged,
                    added: None,
                    deleted: None,
                });
            }
            if xy[1] != b'.' {
                changes.push(GitFileChange {
                    rel_path: new_rel,
                    abs_path: abs,
                    orig_path: orig_rel,
                    kind: kind_from_status_char(xy[1]),
                    section: GitDiffSection::Unstaged,
                    added: None,
                    deleted: None,
                });
            }
            continue;
        }

        if b.starts_with(b"u ") && b.len() > 5 {
            let mut fields = line.splitn(11, ' ');
            let Some(rel_raw) = fields.nth(10) else {
                continue;
            };
            let rel = rel_raw.to_owned();
            changes.push(GitFileChange {
                abs_path: join_repo_rel(repo_root, &rel),
                rel_path: rel,
                orig_path: None,
                kind: GitChangeKind::Conflicted,
                section: GitDiffSection::Unstaged,
                added: None,
                deleted: None,
            });
        }
    }

    if branch.is_empty() {
        branch = if oid_short.is_empty() {
            "HEAD".to_owned()
        } else {
            format!("@{oid_short}")
        };
    }

    (branch, staged, changes)
}

/// Parses `git diff --numstat -z` output into `(added, deleted)` per relative path.
pub fn parse_numstat_z(bytes: &[u8]) -> HashMap<String, (Option<usize>, Option<usize>)> {
    let mut map = HashMap::new();
    let mut chunks = bytes.split(|&b| b == 0);
    while let Some(chunk) = chunks.next() {
        if chunk.is_empty() {
            continue;
        }
        let line = String::from_utf8_lossy(chunk);
        let mut cols = line.splitn(3, '\t');
        let (Some(a_str), Some(d_str), Some(path_part)) = (cols.next(), cols.next(), cols.next())
        else {
            continue;
        };
        let added = a_str.trim().parse::<usize>().ok();
        let deleted = d_str.trim().parse::<usize>().ok();
        let rel = if path_part.is_empty() {
            let _orig = chunks.next();
            let Some(new_path) = chunks.next() else {
                continue;
            };
            String::from_utf8_lossy(new_path).into_owned()
        } else {
            path_part.to_owned()
        };
        map.insert(rel, (added, deleted));
    }
    map
}

fn count_small_text_file_lines(abs_path: &Path) -> Option<usize> {
    let meta = fs::metadata(abs_path).ok()?;
    if !meta.is_file() || meta.len() > MAX_UNTRACKED_LINE_COUNT_BYTES {
        return None;
    }
    if meta.len() == 0 {
        return Some(0);
    }
    let mut file = fs::File::open(abs_path).ok()?;
    let mut buf = Vec::with_capacity(meta.len() as usize);
    file.by_ref()
        .take(MAX_UNTRACKED_LINE_COUNT_BYTES + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if is_likely_binary(&buf[..buf.len().min(8192)]) {
        return None;
    }
    let lines = buf.iter().filter(|&&b| b == b'\n').count()
        + usize::from(!buf.is_empty() && !buf.ends_with(b"\n"));
    Some(lines)
}

fn merge_badge(existing: Option<GitChangeKind>, incoming: GitChangeKind) -> GitChangeKind {
    match existing {
        None => incoming,
        Some(prev) => prev.max(incoming),
    }
}

fn build_tree_badges(
    repo_root: &Path,
    staged: &[GitFileChange],
    changes: &[GitFileChange],
) -> HashMap<PathBuf, GitChangeKind> {
    let mut badges: HashMap<PathBuf, GitChangeKind> = HashMap::new();
    let root_key = badge_path_key(repo_root);

    for item in changes.iter().chain(staged.iter()) {
        let key = badge_path_key(&item.abs_path);
        badges.insert(
            key.clone(),
            merge_badge(badges.get(&key).copied(), item.kind),
        );

        let mut cur = item.abs_path.parent();
        while let Some(dir) = cur {
            let dir_key = badge_path_key(dir);
            if dir_key == root_key || dir_key.as_os_str().len() < root_key.as_os_str().len() {
                break;
            }
            badges.insert(
                dir_key.clone(),
                merge_badge(badges.get(&dir_key).copied(), item.kind),
            );
            cur = dir.parent();
        }
    }
    badges
}

/// Loads branch name, staged/unstaged changes, line stats, and tree badges for `folder`.
pub fn load_repo_snapshot(folder: &Path) -> GitRepoStatus {
    let repo_root = match discover_repo_root(folder) {
        DiscoverRoot::Found(root) => root,
        DiscoverRoot::NotInRepo => return GitRepoStatus::NotInRepo,
        DiscoverRoot::GitMissing => return GitRepoStatus::GitMissing,
        DiscoverRoot::Error(msg) => return GitRepoStatus::Error(msg),
    };

    let status_bytes = match run_git_raw(
        &repo_root,
        &["status", "--porcelain=v2", "--branch", "-z", "-uall"],
    ) {
        Ok(RawGitOutput::Ok(bytes)) => bytes,
        Ok(RawGitOutput::MissingBinary) => return GitRepoStatus::GitMissing,
        Ok(RawGitOutput::Failed { stderr, .. }) => return GitRepoStatus::Error(stderr),
        Err(err) => return GitRepoStatus::Error(err.to_string()),
    };

    let (branch, mut staged, mut changes) = parse_porcelain_v2_z(&status_bytes, &repo_root);

    let staged_stats = if staged.is_empty() {
        HashMap::new()
    } else {
        match run_git_raw(&repo_root, &["diff", "--cached", "--numstat", "-z"]) {
            Ok(RawGitOutput::Ok(bytes)) => parse_numstat_z(&bytes),
            _ => HashMap::new(),
        }
    };
    let has_tracked_unstaged = changes
        .iter()
        .any(|item| item.kind != GitChangeKind::Untracked);
    let unstaged_stats = if !has_tracked_unstaged {
        HashMap::new()
    } else {
        match run_git_raw(&repo_root, &["diff", "--numstat", "-z"]) {
            Ok(RawGitOutput::Ok(bytes)) => parse_numstat_z(&bytes),
            _ => HashMap::new(),
        }
    };

    let mut total_added = 0usize;
    let mut total_deleted = 0usize;

    for item in &mut staged {
        if let Some(&(a, d)) = staged_stats.get(&item.rel_path) {
            item.added = a;
            item.deleted = d;
            total_added = total_added.saturating_add(a.unwrap_or(0));
            total_deleted = total_deleted.saturating_add(d.unwrap_or(0));
        }
    }

    for item in &mut changes {
        if item.kind == GitChangeKind::Untracked {
            item.added = count_small_text_file_lines(&item.abs_path);
            item.deleted = Some(0);
            total_added = total_added.saturating_add(item.added.unwrap_or(0));
        } else if let Some(&(a, d)) = unstaged_stats.get(&item.rel_path) {
            item.added = a;
            item.deleted = d;
            total_added = total_added.saturating_add(a.unwrap_or(0));
            total_deleted = total_deleted.saturating_add(d.unwrap_or(0));
        }
    }

    let tree_badges = build_tree_badges(&repo_root, &staged, &changes);
    GitRepoStatus::Ready(GitRepoSnapshot {
        repo_root,
        branch,
        staged,
        changes,
        tree_badges,
        total_added,
        total_deleted,
    })
}

enum LimitedRead {
    Bytes(Vec<u8>),
    Missing,
    TooLarge,
}

fn read_git_object(repo_root: &Path, spec: &str) -> anyhow::Result<LimitedRead> {
    let mut child = new_git_command(repo_root);
    child
        .args(["cat-file", "-s", spec])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let size_out = match child.output() {
        Ok(out) => out,
        Err(err) if err.kind() == io::ErrorKind::NotFound => bail!("git binary not found"),
        Err(err) => return Err(err.into()),
    };
    if !size_out.status.success() {
        return Ok(LimitedRead::Missing);
    }
    let size = String::from_utf8_lossy(&size_out.stdout)
        .trim()
        .parse::<u64>()
        .unwrap_or(0);
    if size > MAX_DIFF_BYTES as u64 {
        return Ok(LimitedRead::TooLarge);
    }

    match run_git_raw(repo_root, &["show", spec])? {
        RawGitOutput::Ok(bytes) => {
            if bytes.len() > MAX_DIFF_BYTES {
                Ok(LimitedRead::TooLarge)
            } else {
                Ok(LimitedRead::Bytes(bytes))
            }
        }
        RawGitOutput::Failed { .. } => Ok(LimitedRead::Missing),
        RawGitOutput::MissingBinary => bail!("git binary not found"),
    }
}

fn read_index_or_head(repo_root: &Path, rel_path: &str) -> anyhow::Result<LimitedRead> {
    match read_git_object(repo_root, &format!(":{rel_path}"))? {
        LimitedRead::Missing => read_git_object(repo_root, &format!("HEAD:{rel_path}")),
        other => Ok(other),
    }
}

fn read_working_file_limited(abs_path: &Path) -> anyhow::Result<LimitedRead> {
    let meta = match fs::metadata(abs_path) {
        Ok(m) => m,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(LimitedRead::Missing),
        Err(err) => {
            return Err(err).with_context(|| format!("failed to stat {}", abs_path.display()));
        }
    };
    if meta.len() > MAX_DIFF_BYTES as u64 {
        return Ok(LimitedRead::TooLarge);
    }
    let mut file = match fs::File::open(abs_path) {
        Ok(f) => f,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(LimitedRead::Missing),
        Err(err) => {
            return Err(err).with_context(|| format!("failed to open {}", abs_path.display()));
        }
    };
    let mut buf = Vec::with_capacity(meta.len() as usize);
    file.by_ref()
        .take(MAX_DIFF_BYTES as u64 + 1)
        .read_to_end(&mut buf)?;
    if buf.len() > MAX_DIFF_BYTES {
        return Ok(LimitedRead::TooLarge);
    }
    Ok(LimitedRead::Bytes(buf))
}

fn too_large_payload(left_label: &str, right_label: &str) -> GitFileDiffPayload {
    GitFileDiffPayload {
        left_label: left_label.to_owned(),
        right_label: right_label.to_owned(),
        left_text: String::new(),
        right_text: String::new(),
        is_binary: false,
        too_large: true,
        can_revert_hunk: false,
    }
}

fn decode_diff_bytes(bytes: &[u8]) -> (String, bool) {
    if bytes.is_empty() {
        return (String::new(), false);
    }
    if bytes.len() > MAX_DIFF_BYTES {
        return (String::new(), true);
    }
    if is_likely_binary(&bytes[..bytes.len().min(8192)]) {
        return (String::new(), true);
    }
    let enc = detect_encoding(bytes);
    let mut decoded = decode_line(bytes, enc).into_owned();
    if let Some(stripped) = decoded.strip_prefix('\u{FEFF}') {
        decoded = stripped.to_owned();
    }
    (normalize_to_lf(&decoded), false)
}

/// Loads left/right text for a staged or unstaged Git file change, capping size and skipping binaries.
pub fn load_file_diff(
    repo_root: &Path,
    rel_path: &str,
    section: GitDiffSection,
    kind: GitChangeKind,
    orig_path: Option<&str>,
) -> anyhow::Result<GitFileDiffPayload> {
    validate_rel_path(rel_path)?;
    if let Some(orig) = orig_path {
        validate_rel_path(orig)?;
    }

    let abs_path = join_repo_rel(repo_root, rel_path);

    let (left_label, right_label, left_raw, right_raw, can_revert_hunk) = match section {
        GitDiffSection::Staged => {
            let head_spec = format!("HEAD:{}", orig_path.unwrap_or(rel_path));
            let index_spec = format!(":{rel_path}");
            let left = if kind == GitChangeKind::Added {
                Vec::new()
            } else {
                match read_git_object(repo_root, &head_spec)? {
                    LimitedRead::Bytes(b) => b,
                    LimitedRead::Missing => Vec::new(),
                    LimitedRead::TooLarge => return Ok(too_large_payload("HEAD", "Index")),
                }
            };
            let right = if kind == GitChangeKind::Deleted {
                Vec::new()
            } else {
                match read_git_object(repo_root, &index_spec)? {
                    LimitedRead::Bytes(b) => b,
                    LimitedRead::Missing => Vec::new(),
                    LimitedRead::TooLarge => return Ok(too_large_payload("HEAD", "Index")),
                }
            };
            ("HEAD".to_owned(), "Index".to_owned(), left, right, false)
        }
        GitDiffSection::Unstaged => match kind {
            GitChangeKind::Untracked => {
                let right = match read_working_file_limited(&abs_path)? {
                    LimitedRead::Bytes(b) => b,
                    LimitedRead::Missing => Vec::new(),
                    LimitedRead::TooLarge => {
                        return Ok(too_large_payload("Empty", "Working Tree"));
                    }
                };
                (
                    "Empty".to_owned(),
                    "Working Tree".to_owned(),
                    Vec::new(),
                    right,
                    false,
                )
            }
            GitChangeKind::Deleted => {
                let left = match read_index_or_head(repo_root, rel_path)? {
                    LimitedRead::Bytes(b) => b,
                    LimitedRead::Missing => Vec::new(),
                    LimitedRead::TooLarge => return Ok(too_large_payload("Index", "Deleted")),
                };
                (
                    "Index".to_owned(),
                    "Deleted".to_owned(),
                    left,
                    Vec::new(),
                    false,
                )
            }
            _ => {
                let left = match read_index_or_head(repo_root, rel_path)? {
                    LimitedRead::Bytes(b) => b,
                    LimitedRead::Missing => Vec::new(),
                    LimitedRead::TooLarge => {
                        return Ok(too_large_payload("Index", "Working Tree"));
                    }
                };
                let (right, can_revert) = match read_working_file_limited(&abs_path)? {
                    LimitedRead::Bytes(b) => (b, true),
                    LimitedRead::Missing => (Vec::new(), false),
                    LimitedRead::TooLarge => {
                        return Ok(too_large_payload("Index", "Working Tree"));
                    }
                };
                (
                    "Index".to_owned(),
                    "Working Tree".to_owned(),
                    left,
                    right,
                    can_revert,
                )
            }
        },
    };

    if left_raw.len() > MAX_DIFF_BYTES || right_raw.len() > MAX_DIFF_BYTES {
        return Ok(GitFileDiffPayload {
            left_label,
            right_label,
            left_text: String::new(),
            right_text: String::new(),
            is_binary: false,
            too_large: true,
            can_revert_hunk: false,
        });
    }

    let (left_text, left_bin) = decode_diff_bytes(&left_raw);
    let (right_text, right_bin) = decode_diff_bytes(&right_raw);
    if left_bin || right_bin {
        return Ok(GitFileDiffPayload {
            left_label,
            right_label,
            left_text: String::new(),
            right_text: String::new(),
            is_binary: true,
            too_large: false,
            can_revert_hunk: false,
        });
    }

    Ok(GitFileDiffPayload {
        left_label,
        right_label,
        left_text,
        right_text,
        is_binary: false,
        too_large: false,
        can_revert_hunk,
    })
}

fn relative_posix_in_repo(repo_root: &Path, abs_path: &Path) -> Option<String> {
    let norm_root = normalize_lexical(repo_root);
    let norm_file = normalize_lexical(abs_path);
    let rel = if let Ok(r) = norm_file.strip_prefix(&norm_root) {
        r.to_path_buf()
    } else if cfg!(target_os = "windows") {
        let root_s = norm_root
            .to_string_lossy()
            .replace('/', "\\")
            .to_ascii_lowercase();
        let file_orig = norm_file.to_string_lossy().replace('/', "\\");
        let file_s = file_orig.to_ascii_lowercase();
        let prefix = if root_s.ends_with('\\') {
            root_s
        } else {
            format!("{root_s}\\")
        };
        if !file_s.starts_with(&prefix) {
            return None;
        }
        let byte_off = file_orig
            .chars()
            .zip(file_s.chars())
            .take(prefix.chars().count())
            .map(|(orig_c, _)| orig_c.len_utf8())
            .sum::<usize>();
        let tail = &file_orig[byte_off..];
        PathBuf::from(tail)
    } else {
        return None;
    };

    let posix = rel.to_string_lossy().replace('\\', "/");
    (!posix.is_empty()).then_some(posix)
}

/// Loads `HEAD:<rel>` (falling back to index `:<rel>`) text for editor gutter diff bars.
pub fn load_head_text_for_gutter(
    abs_path: &Path,
    known_repo_root: Option<&Path>,
) -> Option<String> {
    let repo_root = known_repo_root
        .filter(|root| relative_posix_in_repo(root, abs_path).is_some())
        .map(Path::to_path_buf)
        .or_else(|| match discover_repo_root(abs_path) {
            DiscoverRoot::Found(root) => Some(root),
            _ => None,
        })?;
    let rel = relative_posix_in_repo(&repo_root, abs_path)?;
    validate_rel_path(&rel).ok()?;

    let raw = match read_git_object(&repo_root, &format!("HEAD:{rel}")) {
        Ok(LimitedRead::Bytes(bytes)) => bytes,
        Ok(LimitedRead::Missing) => match read_git_object(&repo_root, &format!(":{rel}")) {
            Ok(LimitedRead::Bytes(bytes)) => bytes,
            _ => return None,
        },
        _ => return None,
    };
    let (text, is_bin) = decode_diff_bytes(&raw);
    (!is_bin).then_some(text)
}

/// Computes compact line-range diff marks for editor gutter decoration bars.
pub fn compute_gutter_marks(base_text: &str, current_text: &str) -> Vec<GutterDiffMark> {
    if base_text == current_text
        || base_text.len() > MAX_DIFF_BYTES
        || current_text.len() > MAX_DIFF_BYTES
    {
        return Vec::new();
    }
    let diff = TextDiff::from_lines(base_text, current_text);
    let mut marks = Vec::new();
    for op in diff.ops() {
        match op {
            DiffOp::Equal { .. } => {}
            DiffOp::Insert {
                new_index, new_len, ..
            } if *new_len > 0 => {
                marks.push(GutterDiffMark {
                    start_line: *new_index,
                    end_line: *new_index + *new_len,
                    kind: GutterDiffKind::Added,
                });
            }
            DiffOp::Replace {
                new_index, new_len, ..
            } if *new_len > 0 => {
                marks.push(GutterDiffMark {
                    start_line: *new_index,
                    end_line: *new_index + *new_len,
                    kind: GutterDiffKind::Modified,
                });
            }
            DiffOp::Delete { new_index, .. } | DiffOp::Replace { new_index, .. } => {
                marks.push(GutterDiffMark {
                    start_line: *new_index,
                    end_line: *new_index,
                    kind: GutterDiffKind::Deleted,
                });
            }
            DiffOp::Insert { .. } => {}
        }
    }
    marks
}

fn run_git_checked(repo_root: &Path, args: &[&str]) -> anyhow::Result<()> {
    match run_git_raw(repo_root, args)? {
        RawGitOutput::Ok(_) => Ok(()),
        RawGitOutput::Failed { stderr, code } => {
            if stderr.is_empty() {
                bail!("git exited with status {code:?}");
            }
            bail!("{stderr}");
        }
        RawGitOutput::MissingBinary => bail!("git binary not found"),
    }
}

pub fn stage_file(repo_root: &Path, rel_path: &str) -> anyhow::Result<()> {
    validate_rel_path(rel_path)?;
    run_git_checked(repo_root, &["add", "--", rel_path])
}

pub fn unstage_file(repo_root: &Path, rel_path: &str) -> anyhow::Result<()> {
    validate_rel_path(rel_path)?;
    if run_git_checked(repo_root, &["reset", "-q", "HEAD", "--", rel_path]).is_ok() {
        return Ok(());
    }
    run_git_checked(repo_root, &["rm", "--cached", "--", rel_path])
}

pub fn stage_all(repo_root: &Path) -> anyhow::Result<()> {
    run_git_checked(repo_root, &["add", "-A"])
}

pub fn unstage_all(repo_root: &Path) -> anyhow::Result<()> {
    if run_git_checked(repo_root, &["reset", "-q", "HEAD"]).is_ok() {
        return Ok(());
    }
    run_git_checked(repo_root, &["rm", "--cached", "-r", "."])
}

pub fn discard_file(repo_root: &Path, rel_path: &str, kind: GitChangeKind) -> anyhow::Result<()> {
    validate_rel_path(rel_path)?;
    if kind == GitChangeKind::Untracked {
        if relative_posix_in_repo(repo_root, &join_repo_rel(repo_root, rel_path)).is_none() {
            bail!("refusing to delete path outside repo root: {rel_path}");
        }
        let target = join_repo_rel(repo_root, rel_path);
        if target.is_file() {
            fs::remove_file(&target)
                .with_context(|| format!("failed to delete untracked {}", target.display()))?;
        }
        return Ok(());
    }
    run_git_checked(repo_root, &["checkout", "--", rel_path])
}

/// Atomically writes reverted LF text while preserving existing encoding and EOL.
pub fn write_reverted_file_atomic(abs_path: &Path, new_lf_text: &str) -> anyhow::Result<()> {
    let (encoding, line_ending) = match Document::open(abs_path) {
        Ok(doc) => (doc.encoding(), doc.line_ending()),
        Err(_) => (TextEncoding::Utf8, LineEnding::Lf),
    };
    let (bytes, unmappable) = encode_for_save(new_lf_text, encoding, line_ending);
    if unmappable {
        // Fall back to UTF-8 rather than silently mangling non-representable characters.
        let (utf8_bytes, _) = encode_for_save(new_lf_text, TextEncoding::Utf8, line_ending);
        return atomic_write_file(abs_path, &utf8_bytes);
    }
    atomic_write_file(abs_path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parse_porcelain_v2_z_handles_branch_changes_renames_untracked_and_cjk() {
        let mut raw = Vec::new();
        raw.extend_from_slice(b"# branch.oid 0123456789abcdef\0");
        raw.extend_from_slice(b"# branch.head feat/ai-review\0");
        raw.extend_from_slice(b"1 MM N... 100644 100644 100644 aaaa bbbb src/main.rs\0");
        raw.extend_from_slice(
            b"2 R. N... 100644 100644 100644 cccc dddd R100 new name.txt\0old name.txt\0",
        );
        raw.extend_from_slice("? 中文 笔记.md\0".as_bytes());

        let root = Path::new("/repo");
        let (branch, staged, changes) = parse_porcelain_v2_z(&raw, root);
        assert_eq!(branch, "feat/ai-review");
        assert_eq!(staged.len(), 2);
        assert_eq!(staged[0].rel_path, "src/main.rs");
        assert_eq!(staged[0].kind, GitChangeKind::Modified);
        assert_eq!(staged[1].rel_path, "new name.txt");
        assert_eq!(staged[1].orig_path.as_deref(), Some("old name.txt"));
        assert_eq!(staged[1].kind, GitChangeKind::Renamed);

        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].rel_path, "src/main.rs");
        assert_eq!(changes[0].kind, GitChangeKind::Modified);
        assert_eq!(changes[1].rel_path, "中文 笔记.md");
        assert_eq!(changes[1].kind, GitChangeKind::Untracked);
    }

    #[test]
    fn parse_numstat_z_handles_numeric_binary_and_renames() {
        let raw = b"12\t3\tsrc/lib.rs\0-\t-\tassets/logo.png\x004\t1\t\0old.rs\0new.rs\0";
        let stats = parse_numstat_z(raw);
        assert_eq!(stats.get("src/lib.rs"), Some(&(Some(12), Some(3))));
        assert_eq!(stats.get("assets/logo.png"), Some(&(None, None)));
        assert_eq!(stats.get("new.rs"), Some(&(Some(4), Some(1))));
    }

    #[test]
    fn compute_gutter_marks_tracks_added_modified_and_deleted_lines() {
        let base = "a\nb\nc\nd\n";
        let cur = "a\nB2\nc\nx\ny\n";
        let marks = compute_gutter_marks(base, cur);
        assert_eq!(
            marks,
            vec![
                GutterDiffMark {
                    start_line: 1,
                    end_line: 2,
                    kind: GutterDiffKind::Modified,
                },
                GutterDiffMark {
                    start_line: 3,
                    end_line: 5,
                    kind: GutterDiffKind::Modified,
                },
            ]
        );

        let deleted_only = compute_gutter_marks("a\nb\nc\n", "a\nc\n");
        assert_eq!(
            deleted_only,
            vec![GutterDiffMark {
                start_line: 1,
                end_line: 1,
                kind: GutterDiffKind::Deleted,
            }]
        );
    }

    #[test]
    fn real_git_repo_roundtrip_stage_unstage_diff_and_discard() {
        let Ok(ver) = Command::new("git").arg("--version").output() else {
            return;
        };
        if !ver.status.success() {
            return;
        }

        let dir = tempdir().unwrap();
        let root = dir.path();
        run_git_checked(root, &["init"]).unwrap();
        run_git_checked(root, &["config", "user.email", "test@example.com"]).unwrap();
        run_git_checked(root, &["config", "user.name", "Test"]).unwrap();

        let file = root.join("hello.txt");
        fs::write(&file, "line1\nline2\n").unwrap();
        run_git_checked(root, &["add", "hello.txt"]).unwrap();
        run_git_checked(root, &["commit", "-m", "init"]).unwrap();

        fs::write(&file, "line1\nline2 edited\nline3\n").unwrap();
        let GitRepoStatus::Ready(snap) = load_repo_snapshot(root) else {
            panic!("expected ready repo snapshot");
        };
        assert_eq!(snap.changes.len(), 1);
        assert_eq!(snap.changes[0].rel_path, "hello.txt");
        assert_eq!(snap.changes[0].added, Some(2));
        assert_eq!(snap.changes[0].deleted, Some(1));

        let diff = load_file_diff(
            &snap.repo_root,
            "hello.txt",
            GitDiffSection::Unstaged,
            GitChangeKind::Modified,
            None,
        )
        .unwrap();
        assert!(diff.can_revert_hunk);
        assert_eq!(diff.left_text, "line1\nline2\n");
        assert_eq!(diff.right_text, "line1\nline2 edited\nline3\n");

        let head = load_head_text_for_gutter(&file, Some(&snap.repo_root)).unwrap();
        assert_eq!(head, "line1\nline2\n");

        stage_file(&snap.repo_root, "hello.txt").unwrap();
        let GitRepoStatus::Ready(snap_staged) = load_repo_snapshot(root) else {
            panic!("expected ready repo snapshot");
        };
        assert_eq!(snap_staged.staged.len(), 1);
        assert!(snap_staged.changes.is_empty());

        unstage_file(&snap.repo_root, "hello.txt").unwrap();
        discard_file(&snap.repo_root, "hello.txt", GitChangeKind::Modified).unwrap();
        let GitRepoStatus::Ready(snap_clean) = load_repo_snapshot(root) else {
            panic!("expected clean repo snapshot");
        };
        assert!(snap_clean.changes.is_empty());
        assert!(snap_clean.staged.is_empty());
    }

    #[test]
    fn badge_path_key_normalizes_separators_and_case() {
        let a = badge_path_key(Path::new("repo/src/./lib/../main.rs"));
        let b = badge_path_key(Path::new("repo/src/main.rs"));
        assert_eq!(a, b);
        #[cfg(target_os = "windows")]
        {
            assert_eq!(
                badge_path_key(Path::new("D:/Repo/src/a.rs")),
                badge_path_key(Path::new(r"d:\repo\src\a.rs"))
            );
        }
    }

    #[test]
    fn compute_gutter_marks_handles_blank_inserted_line() {
        let marks = compute_gutter_marks("a\nb\n", "a\n\nb\n");
        assert_eq!(
            marks,
            vec![GutterDiffMark {
                start_line: 1,
                end_line: 2,
                kind: GutterDiffKind::Added,
            }]
        );
    }

    #[test]
    fn load_file_diff_missing_working_file_is_not_too_large() {
        let Ok(ver) = Command::new("git").arg("--version").output() else {
            return;
        };
        if !ver.status.success() {
            return;
        }

        let dir = tempdir().unwrap();
        let root = dir.path();
        run_git_checked(root, &["init"]).unwrap();
        run_git_checked(root, &["config", "user.email", "test@example.com"]).unwrap();
        run_git_checked(root, &["config", "user.name", "Test"]).unwrap();

        let file = root.join("tracked.txt");
        fs::write(&file, "hello\n").unwrap();
        run_git_checked(root, &["add", "tracked.txt"]).unwrap();
        run_git_checked(root, &["commit", "-m", "init"]).unwrap();

        // Missing untracked file must not masquerade as too_large.
        let untracked = load_file_diff(
            root,
            "gone-untracked.txt",
            GitDiffSection::Unstaged,
            GitChangeKind::Untracked,
            None,
        )
        .unwrap();
        assert!(!untracked.too_large);
        assert!(!untracked.is_binary);
        assert!(untracked.right_text.is_empty());
        assert!(!untracked.can_revert_hunk);

        // Deleted-on-disk modified file must not masquerade as too_large or allow hunk revert.
        fs::remove_file(&file).unwrap();
        let deleted = load_file_diff(
            root,
            "tracked.txt",
            GitDiffSection::Unstaged,
            GitChangeKind::Modified,
            None,
        )
        .unwrap();
        assert!(!deleted.too_large);
        assert!(!deleted.is_binary);
        assert_eq!(deleted.left_text, "hello\n");
        assert!(deleted.right_text.is_empty());
        assert!(!deleted.can_revert_hunk);
    }
}
