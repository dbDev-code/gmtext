//! Hot-exit session persistence: tab manifests, draft bodies, and disk
//! conflict detection.
//!
//! Everything here is UI-independent. The shell decides when to flush, and the
//! store only performs atomic file operations. Drafts never overwrite the
//! original document.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::config::DefaultMdMode;
use crate::engine::buffer::{
    LineEnding, atomic_write_file, content_fingerprint, content_fingerprint_reader, normalize_to_lf,
};
use crate::engine::encoding::TextEncoding;

pub const SESSION_SCHEMA_VERSION: u32 = 1;

/// Upper bound for one draft body. Larger buffers still save to disk directly.
pub const MAX_DRAFT_BYTES: usize = 64 * 1024 * 1024;

static TAB_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// Generates a process-unique tab id that is safe to use as a draft filename.
pub fn new_tab_id() -> String {
    let sequence = TAB_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    format!("tab-{nanos:x}-{sequence:x}")
}

/// Snapshot of the on-disk file taken when a tab last loaded or saved.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiskBaseline {
    pub mtime_secs: Option<u64>,
    pub mtime_nanos: Option<u32>,
    pub file_size: u64,
    pub content_hash: u64,
}

impl DiskBaseline {
    /// Streams `path` through a fixed buffer and records metadata plus a content fingerprint.
    pub fn capture(path: &Path) -> anyhow::Result<Self> {
        let mut file = fs::File::open(path)
            .with_context(|| format!("Failed to open baseline file {:?}", path))?;
        let meta = file
            .metadata()
            .with_context(|| format!("Failed to stat baseline file {:?}", path))?;
        let content_hash = content_fingerprint_reader(&mut file)
            .with_context(|| format!("Failed to read baseline file {:?}", path))?;
        let (mtime_secs, mtime_nanos) = split_system_time(meta.modified().ok());
        Ok(Self {
            mtime_secs,
            mtime_nanos,
            file_size: meta.len(),
            content_hash,
        })
    }

    /// Builds a baseline from bytes already in memory.
    pub fn from_bytes(bytes: &[u8], mtime: Option<SystemTime>) -> Self {
        let (mtime_secs, mtime_nanos) = split_system_time(mtime);
        Self {
            mtime_secs,
            mtime_nanos,
            file_size: bytes.len() as u64,
            content_hash: content_fingerprint(bytes),
        }
    }
}

fn split_system_time(time: Option<SystemTime>) -> (Option<u64>, Option<u32>) {
    match time.and_then(|time| time.duration_since(UNIX_EPOCH).ok()) {
        Some(duration) => (Some(duration.as_secs()), Some(duration.subsec_nanos())),
        None => (None, None),
    }
}

/// What kind of tab the manifest entry restores.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PersistedTabKind {
    File {
        path: PathBuf,
        baseline: Option<DiskBaseline>,
    },
    Untitled {
        title: String,
    },
    Diff {
        title: String,
        left_label: String,
        right_label: String,
        left_path: Option<PathBuf>,
        right_path: Option<PathBuf>,
        left_draft_id: Option<String>,
        right_draft_id: Option<String>,
        #[serde(default)]
        is_scratch: bool,
    },
}

/// One tab in `session.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersistedTab {
    pub id: String,
    pub kind: PersistedTabKind,
    pub dirty: bool,
    pub encoding: TextEncoding,
    pub line_ending: LineEnding,
    pub active_line: usize,
    pub active_col: usize,
    pub view_mode: Option<DefaultMdMode>,
}

/// Restored tab list and counters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionManifest {
    pub version: u32,
    pub active_tab: Option<usize>,
    pub next_untitled_seq: usize,
    pub tabs: Vec<PersistedTab>,
}

impl Default for SessionManifest {
    fn default() -> Self {
        Self {
            version: SESSION_SCHEMA_VERSION,
            active_tab: None,
            next_untitled_seq: 1,
            tabs: Vec::new(),
        }
    }
}

/// Result of comparing the last-known disk baseline with the file on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskConflictStatus {
    Unchanged,
    ModifiedOnDisk,
    DeletedOnDisk,
}

/// Owns `session.json` and the `drafts/` directory under app data.
#[derive(Debug, Clone)]
pub struct SessionStore {
    dir: PathBuf,
}

impl SessionStore {
    /// Uses the OS-standard application data directory.
    pub fn new_default() -> Self {
        let dir = ProjectDirs::from("com", "gmtext", "Gmtext")
            .map(|dirs| dirs.data_local_dir().join("session"))
            .unwrap_or_else(|| PathBuf::from(".gmtext-session"));
        Self { dir }
    }

    /// Uses an explicit directory (tests, alternate profiles).
    pub fn with_dir(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn manifest_path(&self) -> PathBuf {
        self.dir.join("session.json")
    }

    pub fn drafts_dir(&self) -> PathBuf {
        self.dir.join("drafts")
    }

    /// Loads the manifest, falling back to an empty one on missing or corrupt
    /// JSON so a bad file never blocks startup.
    pub fn load_manifest(&self) -> SessionManifest {
        let path = self.manifest_path();
        match fs::read_to_string(&path) {
            Ok(raw) => match serde_json::from_str::<SessionManifest>(&raw) {
                Ok(mut manifest) if manifest.version <= SESSION_SCHEMA_VERSION => {
                    manifest.version = SESSION_SCHEMA_VERSION;
                    manifest
                }
                Ok(manifest) => {
                    tracing::warn!(
                        "Ignoring session manifest version {} at {:?}",
                        manifest.version,
                        path
                    );
                    SessionManifest::default()
                }
                Err(err) => {
                    tracing::warn!("Invalid session manifest at {:?}: {}", path, err);
                    SessionManifest::default()
                }
            },
            Err(err) if err.kind() == ErrorKind::NotFound => SessionManifest::default(),
            Err(err) => {
                tracing::warn!("Failed to read session manifest at {:?}: {}", path, err);
                SessionManifest::default()
            }
        }
    }

    /// Atomically writes the manifest with the current schema version.
    pub fn save_manifest(&self, manifest: &SessionManifest) -> anyhow::Result<()> {
        fs::create_dir_all(&self.dir)
            .with_context(|| format!("Failed to create session dir {:?}", self.dir))?;
        let mut saved = manifest.clone();
        saved.version = SESSION_SCHEMA_VERSION;
        let json = serde_json::to_vec_pretty(&saved).context("Failed to serialize session")?;
        atomic_write_file(&self.manifest_path(), &json)
    }

    /// Atomically writes one UTF-8/LF draft body.
    pub fn write_draft(&self, draft_id: &str, content: &str) -> anyhow::Result<()> {
        if draft_id.is_empty()
            || !draft_id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
        {
            bail!("Invalid draft id {draft_id:?}");
        }
        let normalized = normalize_to_lf(content);
        if normalized.len() > MAX_DRAFT_BYTES {
            bail!(
                "Draft {draft_id:?} is {} bytes, above the {MAX_DRAFT_BYTES} byte limit",
                normalized.len()
            );
        }
        fs::create_dir_all(self.drafts_dir())
            .with_context(|| format!("Failed to create drafts dir {:?}", self.drafts_dir()))?;
        atomic_write_file(&self.draft_path(draft_id), normalized.as_bytes())
    }

    /// Reads one draft, or `None` when it does not exist.
    pub fn read_draft(&self, draft_id: &str) -> anyhow::Result<Option<String>> {
        let path = self.draft_path(draft_id);
        match fs::metadata(&path) {
            Ok(meta) if meta.len() > MAX_DRAFT_BYTES as u64 => {
                bail!("Draft {draft_id:?} exceeds the {MAX_DRAFT_BYTES} byte limit")
            }
            Ok(_) => {
                let content = fs::read_to_string(&path)
                    .with_context(|| format!("Failed to read draft {:?}", path))?;
                Ok(Some(content))
            }
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err).with_context(|| format!("Failed to stat draft {:?}", path)),
        }
    }

    /// Removes a draft; a missing draft is not an error.
    pub fn remove_draft(&self, draft_id: &str) {
        let _ = fs::remove_file(self.draft_path(draft_id));
    }

    /// Deletes `.draft` files whose ids are not in `active_ids`.
    ///
    /// Returns how many orphan files were removed. I/O errors are ignored
    /// because pruning is best-effort cleanup after a successful restore.
    pub fn prune_orphan_drafts(&self, active_ids: &HashSet<String>) -> usize {
        let dir = self.drafts_dir();
        let Ok(entries) = fs::read_dir(&dir) else {
            return 0;
        };
        let mut removed = 0usize;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("draft") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if !active_ids.contains(stem) && fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        removed
    }

    /// Compares the saved baseline with the file currently on disk.
    ///
    /// A changed mtime alone is not enough: editors and backup tools often
    /// `touch` files without changing content, so that path re-hashes.
    pub fn check_disk_conflict(path: &Path, baseline: &DiskBaseline) -> DiskConflictStatus {
        let meta = match fs::metadata(path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == ErrorKind::NotFound => {
                return DiskConflictStatus::DeletedOnDisk;
            }
            Err(_) => return DiskConflictStatus::ModifiedOnDisk,
        };

        if meta.len() != baseline.file_size {
            return DiskConflictStatus::ModifiedOnDisk;
        }

        let (mtime_secs, mtime_nanos) = split_system_time(meta.modified().ok());
        if mtime_secs == baseline.mtime_secs && mtime_nanos == baseline.mtime_nanos {
            return DiskConflictStatus::Unchanged;
        }

        match fs::File::open(path).and_then(|mut file| content_fingerprint_reader(&mut file)) {
            Ok(hash) if hash == baseline.content_hash => DiskConflictStatus::Unchanged,
            Ok(_) => DiskConflictStatus::ModifiedOnDisk,
            Err(err) if err.kind() == ErrorKind::NotFound => DiskConflictStatus::DeletedOnDisk,
            Err(_) => DiskConflictStatus::ModifiedOnDisk,
        }
    }

    fn draft_path(&self, draft_id: &str) -> PathBuf {
        self.drafts_dir().join(format!("{draft_id}.draft"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn file_tab(id: &str, path: &str, dirty: bool) -> PersistedTab {
        PersistedTab {
            id: id.to_owned(),
            kind: PersistedTabKind::File {
                path: PathBuf::from(path),
                baseline: None,
            },
            dirty,
            encoding: TextEncoding::Utf8,
            line_ending: LineEnding::CrLf,
            active_line: 12,
            active_col: 3,
            view_mode: Some(DefaultMdMode::Split),
        }
    }

    #[test]
    fn manifest_and_drafts_roundtrip_through_restart() {
        let dir = tempdir().unwrap();
        let store = SessionStore::with_dir(dir.path());

        let manifest = SessionManifest {
            active_tab: Some(1),
            next_untitled_seq: 3,
            tabs: vec![
                file_tab("tab-a", "d:/notes/a.md", true),
                PersistedTab {
                    id: "tab-b".to_owned(),
                    kind: PersistedTabKind::Untitled {
                        title: "Untitled 2".to_owned(),
                    },
                    dirty: true,
                    encoding: TextEncoding::Utf8,
                    line_ending: LineEnding::Lf,
                    active_line: 0,
                    active_col: 5,
                    view_mode: None,
                },
                PersistedTab {
                    id: "tab-c".to_owned(),
                    kind: PersistedTabKind::Diff {
                        title: "Diff".to_owned(),
                        left_label: "a".to_owned(),
                        right_label: "b".to_owned(),
                        left_path: None,
                        right_path: None,
                        left_draft_id: Some("left".to_owned()),
                        right_draft_id: Some("right".to_owned()),
                        is_scratch: true,
                    },
                    dirty: false,
                    encoding: TextEncoding::Utf8,
                    line_ending: LineEnding::Lf,
                    active_line: 0,
                    active_col: 0,
                    view_mode: None,
                },
            ],
            ..SessionManifest::default()
        };
        store.save_manifest(&manifest).unwrap();
        store.write_draft("tab-a", "hello\r\nworld").unwrap();
        store.write_draft("tab-b", "草稿").unwrap();

        let loaded = SessionStore::with_dir(dir.path()).load_manifest();
        assert_eq!(loaded.tabs, manifest.tabs);
        assert_eq!(loaded.active_tab, Some(1));
        assert_eq!(loaded.next_untitled_seq, 3);
        assert_eq!(
            store.read_draft("tab-a").unwrap().as_deref(),
            Some("hello\nworld")
        );
        assert_eq!(store.read_draft("tab-b").unwrap().as_deref(), Some("草稿"));
        assert_eq!(store.read_draft("missing").unwrap(), None);

        store.remove_draft("tab-b");
        assert_eq!(store.read_draft("tab-b").unwrap(), None);
    }

    #[test]
    fn corrupt_manifest_falls_back_to_empty() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path()).unwrap();
        fs::write(dir.path().join("session.json"), "{ not json").unwrap();
        let loaded = SessionStore::with_dir(dir.path()).load_manifest();
        assert!(loaded.tabs.is_empty());
        assert_eq!(loaded.version, SESSION_SCHEMA_VERSION);
    }

    #[test]
    fn future_manifest_version_is_ignored() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path()).unwrap();
        fs::write(
            dir.path().join("session.json"),
            r#"{"version":99,"active_tab":null,"next_untitled_seq":1,"tabs":[]}"#,
        )
        .unwrap();
        assert!(
            SessionStore::with_dir(dir.path())
                .load_manifest()
                .tabs
                .is_empty()
        );
    }

    #[test]
    fn prune_removes_only_orphan_drafts() {
        let dir = tempdir().unwrap();
        let store = SessionStore::with_dir(dir.path());
        store.write_draft("keep", "a").unwrap();
        store.write_draft("drop", "b").unwrap();
        fs::write(store.drafts_dir().join("notes.txt"), "not a draft").unwrap();

        let active: HashSet<String> = ["keep".to_owned()].into_iter().collect();
        assert_eq!(store.prune_orphan_drafts(&active), 1);
        assert!(store.read_draft("keep").unwrap().is_some());
        assert!(store.read_draft("drop").unwrap().is_none());
        assert!(store.drafts_dir().join("notes.txt").is_file());
    }

    #[test]
    fn draft_ids_reject_path_traversal() {
        let dir = tempdir().unwrap();
        let store = SessionStore::with_dir(dir.path());
        assert!(store.write_draft("../escape", "x").is_err());
        assert!(store.write_draft("a/b", "x").is_err());
    }

    #[test]
    fn disk_conflict_distinguishes_modified_and_deleted() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("note.txt");
        fs::write(&path, "first").unwrap();
        let baseline = DiskBaseline::capture(&path).unwrap();

        assert_eq!(
            SessionStore::check_disk_conflict(&path, &baseline),
            DiskConflictStatus::Unchanged
        );

        fs::write(&path, "second version").unwrap();
        assert_eq!(
            SessionStore::check_disk_conflict(&path, &baseline),
            DiskConflictStatus::ModifiedOnDisk
        );

        fs::remove_file(&path).unwrap();
        assert_eq!(
            SessionStore::check_disk_conflict(&path, &baseline),
            DiskConflictStatus::DeletedOnDisk
        );
    }

    #[test]
    fn touched_file_with_identical_content_is_not_a_conflict() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("note.txt");
        fs::write(&path, "same bytes").unwrap();
        let baseline = DiskBaseline {
            mtime_secs: Some(0),
            mtime_nanos: Some(0),
            file_size: 10,
            content_hash: content_fingerprint(b"same bytes"),
        };
        assert_eq!(
            SessionStore::check_disk_conflict(&path, &baseline),
            DiskConflictStatus::Unchanged
        );
    }

    #[test]
    fn baseline_from_memory_matches_captured_file() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("note.txt");
        fs::write(&path, "payload").unwrap();
        let captured = DiskBaseline::capture(&path).unwrap();
        let from_memory = DiskBaseline::from_bytes(b"payload", None);
        assert_eq!(captured.file_size, from_memory.file_size);
        assert_eq!(captured.content_hash, from_memory.content_hash);
    }

    #[test]
    fn diff_manifest_defaults_is_scratch_when_missing_in_legacy_json() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path()).unwrap();
        fs::write(
            dir.path().join("session.json"),
            r#"{
                "version": 1,
                "active_tab": 0,
                "next_untitled_seq": 2,
                "tabs": [{
                    "id": "tab-legacy",
                    "kind": {
                        "kind": "diff",
                        "title": "Legacy Diff",
                        "left_label": "L",
                        "right_label": "R",
                        "left_path": null,
                        "right_path": null,
                        "left_draft_id": null,
                        "right_draft_id": null
                    },
                    "dirty": false,
                    "encoding": "Utf8",
                    "line_ending": "lf",
                    "active_line": 0,
                    "active_col": 0,
                    "view_mode": null
                }]
            }"#,
        )
        .unwrap();
        let loaded = SessionStore::with_dir(dir.path()).load_manifest();
        assert_eq!(loaded.tabs.len(), 1);
        match &loaded.tabs[0].kind {
            PersistedTabKind::Diff { is_scratch, .. } => assert!(!is_scratch),
            other => panic!("unexpected tab kind: {other:?}"),
        }
    }
}
