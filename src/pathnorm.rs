//! Lexical path cleanup shared by file open and Markdown link resolution.
//!
//! `std::path::absolute` makes a path absolute without resolving symlinks or
//! adding the Windows `\\?\` verbatim prefix. [`normalize_lexical`] then drops
//! `.` and `..` so the same file is not opened twice under different spellings.

use std::path::{Component, Path, PathBuf};

/// Absolute, `.`/`..`-normalized form of a user-supplied path.
pub fn normalize_user_path(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    normalize_lexical(&absolute)
}

/// Remove `.` and fold `..` without touching the filesystem.
pub fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !pop_normal(&mut out) && !path.is_absolute() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

fn pop_normal(path: &mut PathBuf) -> bool {
    if matches!(path.components().next_back(), Some(Component::Normal(_))) {
        path.pop();
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_dot_segments_without_touching_disk() {
        assert_eq!(
            normalize_lexical(Path::new("a/b/../c/./d")),
            PathBuf::from("a/c/d")
        );
        assert_eq!(
            normalize_lexical(Path::new("/var/tmp/../log")),
            PathBuf::from("/var/log")
        );
        // `PathBuf::push("C:")` then `push("a.png")` is `C:a.png` on Windows
        // (drive-relative), not `C:\a.png`. Compare the drive path directly.
        assert_eq!(
            normalize_lexical(Path::new("C:/docs/../a.png")),
            PathBuf::from("C:/a.png")
        );
    }
}
