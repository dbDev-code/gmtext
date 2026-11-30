//! Per-file line bookmarks, independent of GPUI and of the main config.
//!
//! Persisted as a small JSON sidecar (`bookmarks.json`) next to `config.json`, so a
//! bookmarks bug can never corrupt user preferences.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Line numbers are 0-based, like `TextPosition`. Anything past this is treated as junk.
const MAX_BOOKMARK_LINE: usize = 10_000_000;

/// Shared by every tab and viewport in the process.
pub type SharedBookmarks = Rc<RefCell<BookmarkStore>>;

/// Bookmarked lines per file, each list sorted and deduplicated.
#[derive(Debug)]
pub struct BookmarkStore {
    path: PathBuf,
    files: BTreeMap<String, Vec<usize>>,
}

impl BookmarkStore {
    /// Loads the sidecar at `path`; missing or corrupt files start empty.
    pub fn load(path: PathBuf) -> Self {
        let files = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<BTreeMap<String, Vec<usize>>>(&raw).ok())
            .unwrap_or_default();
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
        self.files
            .get(&path_key(path))
            .is_some_and(|lines| lines.binary_search(&line).is_ok())
    }

    /// Adds or removes `line` and saves the sidecar. Returns whether it is now bookmarked.
    pub fn toggle(&mut self, path: &Path, line: usize) -> bool {
        if line >= MAX_BOOKMARK_LINE {
            return false;
        }
        let key = path_key(path);
        let marked = {
            let lines = self.files.entry(key.clone()).or_default();
            match lines.binary_search(&line) {
                Ok(index) => {
                    lines.remove(index);
                    false
                }
                Err(index) => {
                    lines.insert(index, line);
                    true
                }
            }
        };
        if self.files.get(&key).is_some_and(Vec::is_empty) {
            self.files.remove(&key);
        }
        let _ = self.save();
        marked
    }

    /// The first bookmark after `after`, wrapping to the first one.
    pub fn next(&self, path: &Path, after: usize) -> Option<usize> {
        let lines = self.files.get(&path_key(path))?;
        lines
            .iter()
            .copied()
            .find(|line| *line > after)
            .or_else(|| lines.first().copied())
    }

    /// The last bookmark before `before`, wrapping to the last one.
    pub fn prev(&self, path: &Path, before: usize) -> Option<usize> {
        let lines = self.files.get(&path_key(path))?;
        lines
            .iter()
            .rev()
            .copied()
            .find(|line| *line < before)
            .or_else(|| lines.last().copied())
    }

    fn normalize(&mut self) {
        self.files.retain(|_, lines| {
            lines.retain(|line| *line < MAX_BOOKMARK_LINE);
            lines.sort_unstable();
            lines.dedup();
            !lines.is_empty()
        });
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

/// Absolute paths are the key; Windows path separators are normalized to `/`.
fn path_key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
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
}
