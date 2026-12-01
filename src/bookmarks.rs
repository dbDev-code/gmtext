//! Per-file line bookmarks, independent of GPUI and of the main config.
//!
//! Persisted as a small JSON sidecar (`bookmarks.json`) next to `config.json`, so a
//! bookmarks bug can never corrupt user preferences.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde::{Deserialize, Serialize};

/// Line numbers are 0-based, like `TextPosition`. Anything past this is treated as junk.
const MAX_BOOKMARK_LINE: usize = 10_000_000;
const MAX_NOTE_CHARS: usize = 200;

/// Shared by every tab and viewport in the process.
pub type SharedBookmarks = Rc<RefCell<BookmarkStore>>;

/// One bookmarked line plus an optional short note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookmarkEntry {
    pub line: usize,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum StoredBookmark {
    Line(usize),
    Entry(BookmarkEntry),
}

impl From<StoredBookmark> for BookmarkEntry {
    fn from(value: StoredBookmark) -> Self {
        match value {
            StoredBookmark::Line(line) => BookmarkEntry {
                line,
                note: String::new(),
            },
            StoredBookmark::Entry(entry) => entry,
        }
    }
}

/// Bookmarked lines per file, each list sorted by line and deduplicated.
#[derive(Debug)]
pub struct BookmarkStore {
    path: PathBuf,
    files: BTreeMap<String, Vec<BookmarkEntry>>,
}

impl BookmarkStore {
    /// Loads the sidecar at `path`; missing or corrupt files start empty.
    pub fn load(path: PathBuf) -> Self {
        let raw_files = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| {
                serde_json::from_str::<BTreeMap<String, Vec<StoredBookmark>>>(&raw).ok()
            })
            .unwrap_or_default();
        let files = raw_files
            .into_iter()
            .map(|(k, v)| (k, v.into_iter().map(BookmarkEntry::from).collect()))
            .collect();
        let mut store = Self { path, files };
        store.normalize();
        store
    }

    /// The store used by the app: `bookmarks.json` beside `config.json`.
    pub fn for_config_dir() -> Self {
        Self::load(crate::config::default_config_path().with_file_name("bookmarks.json"))
    }

    pub fn share(self) -> SharedBookmarks {
        Rc::new(RefCell::new(self))
    }

    pub fn contains(&self, path: &Path, line: usize) -> bool {
        self.contains_key(&path_key(path), line)
    }

    pub fn contains_key(&self, key: &str, line: usize) -> bool {
        self.files
            .get(key)
            .is_some_and(|entries| entries.binary_search_by_key(&line, |e| e.line).is_ok())
    }

    pub fn entries(&self, path: &Path) -> Vec<BookmarkEntry> {
        self.files.get(&path_key(path)).cloned().unwrap_or_default()
    }

    pub fn count(&self, path: &Path) -> usize {
        self.files.get(&path_key(path)).map_or(0, Vec::len)
    }

    pub fn note_for_key(&self, key: &str, line: usize) -> Option<&str> {
        let entries = self.files.get(key)?;
        let ix = entries.binary_search_by_key(&line, |e| e.line).ok()?;
        let note = entries[ix].note.as_str();
        (!note.is_empty()).then_some(note)
    }

    /// Adds or removes `line` and saves the sidecar. Returns whether it is now bookmarked.
    pub fn toggle(&mut self, path: &Path, line: usize) -> bool {
        if line >= MAX_BOOKMARK_LINE {
            return false;
        }
        let key = path_key(path);
        let marked = {
            let entries = self.files.entry(key.clone()).or_default();
            match entries.binary_search_by_key(&line, |e| e.line) {
                Ok(index) => {
                    entries.remove(index);
                    false
                }
                Err(index) => {
                    entries.insert(
                        index,
                        BookmarkEntry {
                            line,
                            note: String::new(),
                        },
                    );
                    true
                }
            }
        };
        if self.files.get(&key).is_some_and(Vec::is_empty) {
            self.files.remove(&key);
        }
        self.save_logged();
        marked
    }

    /// Inserts or updates the note on a bookmarked line.
    pub fn set_note(&mut self, path: &Path, line: usize, note: String) {
        if line >= MAX_BOOKMARK_LINE {
            return;
        }
        let note = sanitize_note(&note);
        let key = path_key(path);
        let entries = self.files.entry(key).or_default();
        match entries.binary_search_by_key(&line, |e| e.line) {
            Ok(index) => {
                entries[index].note = note;
            }
            Err(index) => {
                entries.insert(index, BookmarkEntry { line, note });
            }
        }
        self.save_logged();
    }

    /// Removes a specific bookmarked line; returns `true` if it existed.
    pub fn remove(&mut self, path: &Path, line: usize) -> bool {
        let key = path_key(path);
        let Some(entries) = self.files.get_mut(&key) else {
            return false;
        };
        let Ok(index) = entries.binary_search_by_key(&line, |e| e.line) else {
            return false;
        };
        entries.remove(index);
        if entries.is_empty() {
            self.files.remove(&key);
        }
        self.save_logged();
        true
    }

    /// Removes all bookmarks for `path`; returns `true` if any existed.
    pub fn clear_file(&mut self, path: &Path) -> bool {
        let key = path_key(path);
        if self.files.remove(&key).is_some() {
            self.save_logged();
            true
        } else {
            false
        }
    }

    /// The first bookmark after `after`, wrapping to the first one.
    pub fn next(&self, path: &Path, after: usize) -> Option<usize> {
        let entries = self.files.get(&path_key(path))?;
        entries
            .iter()
            .map(|e| e.line)
            .find(|line| *line > after)
            .or_else(|| entries.first().map(|e| e.line))
    }

    /// The last bookmark before `before`, wrapping to the last one.
    pub fn prev(&self, path: &Path, before: usize) -> Option<usize> {
        let entries = self.files.get(&path_key(path))?;
        entries
            .iter()
            .rev()
            .map(|e| e.line)
            .find(|line| *line < before)
            .or_else(|| entries.last().map(|e| e.line))
    }

    fn normalize(&mut self) {
        let mut normalized: BTreeMap<String, Vec<BookmarkEntry>> = BTreeMap::new();
        for (raw_key, entries) in std::mem::take(&mut self.files) {
            let key = normalize_raw_key(&raw_key);
            normalized.entry(key).or_default().extend(entries);
        }
        normalized.retain(|_, entries| {
            entries.retain(|e| e.line < MAX_BOOKMARK_LINE);
            for entry in entries.iter_mut() {
                entry.note = sanitize_note(&entry.note);
            }
            entries.sort_by_key(|e| e.line);
            let mut deduped: Vec<BookmarkEntry> = Vec::with_capacity(entries.len());
            for entry in entries.drain(..) {
                if let Some(last) = deduped.last_mut()
                    && last.line == entry.line
                {
                    if last.note.is_empty() && !entry.note.is_empty() {
                        last.note = entry.note;
                    }
                } else {
                    deduped.push(entry);
                }
            }
            *entries = deduped;
            !entries.is_empty()
        });
        self.files = normalized;
    }

    fn save_logged(&self) {
        if let Err(err) = self.save() {
            tracing::warn!("Failed to save bookmarks: {}", err);
        }
    }

    fn save(&self) -> anyhow::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(&self.files)?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        if fs::rename(&tmp, &self.path).is_err() {
            let _ = fs::remove_file(&self.path);
            fs::rename(&tmp, &self.path)?;
        }
        Ok(())
    }
}

fn sanitize_note(raw: &str) -> String {
    raw.trim()
        .replace(['\r', '\n'], " ")
        .chars()
        .take(MAX_NOTE_CHARS)
        .collect()
}

/// Absolute paths are the key; Windows path separators are normalized to `/`.
pub fn path_key(path: &Path) -> String {
    normalize_raw_key(&path.to_string_lossy())
}

fn normalize_raw_key(raw: &str) -> String {
    let slashes = raw.replace('\\', "/");
    #[cfg(target_os = "windows")]
    {
        slashes.to_ascii_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        slashes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn toggle_next_and_prev_wrap() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("notes.md");
        let mut store = BookmarkStore::load(dir.path().join("bookmarks.json"));

        assert!(!store.contains(&file, 3));
        assert!(store.toggle(&file, 3));
        assert!(store.toggle(&file, 9));
        assert!(store.contains(&file, 3));
        assert_eq!(store.next(&file, 0), Some(3));
        assert_eq!(store.next(&file, 3), Some(9));
        assert_eq!(store.next(&file, 9), Some(3));
        assert_eq!(store.prev(&file, 9), Some(3));
        assert_eq!(store.prev(&file, 3), Some(9));
        assert_eq!(store.prev(&file, 0), Some(9));

        assert!(!store.toggle(&file, 3));
        assert!(!store.contains(&file, 3));
    }

    #[test]
    fn saved_bookmarks_reload_and_corrupt_files_start_empty() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("bookmarks.json");
        let file = dir.path().join("a.txt");

        let mut store = BookmarkStore::load(path.clone());
        store.toggle(&file, 1);
        store.toggle(&file, 2);

        let reloaded = BookmarkStore::load(path.clone());
        assert!(reloaded.contains(&file, 1));
        assert!(reloaded.contains(&file, 2));

        fs::write(&path, "{not json").unwrap();
        let broken = BookmarkStore::load(path);
        assert!(!broken.contains(&file, 1));
    }

    #[test]
    fn contains_key_matches_path_key_and_windows_case() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("Notes.MD");
        let mut store = BookmarkStore::load(dir.path().join("bookmarks.json"));
        store.toggle(&file, 7);
        let key = path_key(&file);
        assert!(store.contains_key(&key, 7));
        assert!(!store.contains_key(&key, 8));

        #[cfg(target_os = "windows")]
        {
            let upper = PathBuf::from(file.to_string_lossy().to_uppercase());
            assert!(store.contains(&upper, 7));
        }
    }

    #[test]
    fn loads_legacy_line_array_and_persists_notes_remove_and_clear() {
        let dir = tempdir().unwrap();
        let json_path = dir.path().join("bookmarks.json");
        let file = dir.path().join("legacy.log");
        let key = path_key(&file);
        fs::write(&json_path, format!("{{\"{key}\": [5, 1, 5]}}")).unwrap();

        let mut store = BookmarkStore::load(json_path.clone());
        assert_eq!(store.count(&file), 2);
        assert_eq!(
            store.entries(&file),
            vec![
                BookmarkEntry {
                    line: 1,
                    note: String::new(),
                },
                BookmarkEntry {
                    line: 5,
                    note: String::new(),
                }
            ]
        );
        assert_eq!(store.note_for_key(&key, 1), None);

        store.set_note(&file, 1, "  check timeout \n here  ".to_string());
        assert_eq!(store.note_for_key(&key, 1), Some("check timeout   here"));

        let reloaded = BookmarkStore::load(json_path);
        assert_eq!(reloaded.note_for_key(&key, 1), Some("check timeout   here"));
        assert_eq!(reloaded.count(&file), 2);

        assert!(store.remove(&file, 1));
        assert!(!store.remove(&file, 1));
        assert_eq!(store.count(&file), 1);

        assert!(store.clear_file(&file));
        assert_eq!(store.count(&file), 0);
        assert!(!store.clear_file(&file));
    }
}
