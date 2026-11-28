//! Huge-file document model with hybrid storage, background indexing,
//! long-line segmentation protection, and safe range extraction.

use std::fs::{self, File};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use anyhow::Context;
use memmap2::Mmap;
use parking_lot::RwLock;

use crate::engine::encoding::{
    TextEncoding, decode_line, detect_encoding, floor_char_boundary, is_likely_binary,
};
use crate::engine::line_index::{BG_CHUNK_BYTES, INITIAL_SYNC_BYTES, SparseLineIndex};

/// Files up to 4 MB are loaded into `Arc<[u8]>` so external truncation cannot cause SIGBUS.
pub const IN_MEMORY_THRESHOLD: u64 = 4 * 1024 * 1024;

/// Maximum UTF-8 bytes displayed on a single virtual line before safe truncation.
pub const MAX_DISPLAY_LINE_BYTES: usize = 16 * 1024;

/// Maximum bytes copied to the system clipboard in a single operation (32 MB).
pub const MAX_COPY_BYTES: usize = 32 * 1024 * 1024;

/// Backing byte storage for a read-only document.
#[derive(Debug)]
pub enum BackingStore {
    InMemory(Arc<[u8]>),
    Mapped(Arc<Mmap>),
}

impl BackingStore {
    /// Returns the raw file bytes.
    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        match self {
            BackingStore::InMemory(buf) => buf,
            BackingStore::Mapped(mmap) => mmap,
        }
    }
}

/// Decoded line ready for viewport layout and rendering.
#[derive(Debug, Clone)]
pub struct DecodedLine {
    pub text: String,
    pub byte_range: Range<usize>,
    pub truncated: bool,
    pub original_byte_len: usize,
}

/// Read-only document backing both small files and multi-GB memory-mapped files.
pub struct Document {
    path: PathBuf,
    file_name: String,
    file_size: u64,
    is_markdown: bool,
    is_binary: bool,
    store: BackingStore,
    encoding: RwLock<TextEncoding>,
    index: Arc<RwLock<SparseLineIndex>>,
    cancel_flag: RwLock<Arc<AtomicBool>>,
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Document")
            .field("path", &self.path)
            .field("file_size", &self.file_size)
            .field("encoding", &self.encoding())
            .field("total_lines", &self.total_lines())
            .finish()
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        self.cancel_flag.read().store(true, Ordering::Relaxed);
    }
}

impl Document {
    /// Opens a file on disk, detects encoding, synchronously indexes the first 4 MB,
    /// and spawns a cancellable background indexer for the remainder.
    pub fn open(path: impl AsRef<Path>) -> anyhow::Result<Arc<Self>> {
        let path = crate::pathnorm::normalize_user_path(path.as_ref());
        let meta =
            fs::metadata(&path).with_context(|| format!("Failed to stat file {:?}", path))?;
        let file_size = meta.len();

        let store = if file_size <= IN_MEMORY_THRESHOLD {
            let bytes =
                fs::read(&path).with_context(|| format!("Failed to read file {:?}", path))?;
            BackingStore::InMemory(Arc::from(bytes))
        } else {
            let file =
                File::open(&path).with_context(|| format!("Failed to open file {:?}", path))?;
            // SAFETY: Document treats the file as read-only; we keep the Mmap immutable.
            let mmap = unsafe {
                Mmap::map(&file).with_context(|| format!("Failed to mmap file {:?}", path))?
            };
            BackingStore::Mapped(Arc::new(mmap))
        };

        let bytes = store.as_bytes();
        let sample_len = bytes.len().min(64 * 1024);
        let encoding = detect_encoding(&bytes[..sample_len]);

        let doc = Self::build_with_store(path, store, encoding);
        doc.start_background_indexing();
        Ok(doc)
    }

    /// Creates an in-memory document directly from raw bytes (primarily for unit tests).
    pub fn from_bytes(path: impl Into<PathBuf>, bytes: Vec<u8>) -> Arc<Self> {
        let path = path.into();
        let sample_len = bytes.len().min(64 * 1024);
        let encoding = detect_encoding(&bytes[..sample_len]);
        let store = BackingStore::InMemory(Arc::from(bytes));
        let doc = Self::build_with_store(path, store, encoding);
        doc.start_background_indexing();
        doc
    }

    fn build_with_store(path: PathBuf, store: BackingStore, encoding: TextEncoding) -> Arc<Self> {
        let bytes = store.as_bytes();
        let file_size = bytes.len() as u64;
        let bom_len = encoding.bom_len(bytes);
        let mut index = SparseLineIndex::new(file_size, bom_len, encoding);
        index.advance_to(bytes, INITIAL_SYNC_BYTES.min(bytes.len()));

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| path.display().to_string());
        let is_binary = is_likely_binary(&bytes[..bytes.len().min(8192)]);
        let is_markdown = !is_binary && is_markdown_path(&path);

        Arc::new(Self {
            path,
            file_name,
            file_size,
            is_markdown,
            is_binary,
            store,
            encoding: RwLock::new(encoding),
            index: Arc::new(RwLock::new(index)),
            cancel_flag: RwLock::new(Arc::new(AtomicBool::new(false))),
        })
    }

    fn start_background_indexing(self: &Arc<Self>) {
        if self.index.read().is_complete() {
            return;
        }
        let doc = Arc::clone(self);
        let cancel = Arc::clone(&self.cancel_flag.read());
        thread::Builder::new()
            .name("gmtext-indexer".into())
            .spawn(move || {
                let bytes = doc.store.as_bytes();
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let params = {
                        let guard = doc.index.read();
                        guard.next_chunk_params(bytes.len(), BG_CHUNK_BYTES)
                    };
                    let Some((start, target, base_nl, bom_len, enc)) = params else {
                        return;
                    };
                    let chunk =
                        SparseLineIndex::scan_chunk(bytes, start, target, base_nl, bom_len, enc);
                    let mut guard = doc.index.write();
                    if guard.is_complete() {
                        return;
                    }
                    if !guard.apply_scanned_chunk(bytes, chunk) {
                        // Encoding changed mid-chunk; loop reads updated state cleanly.
                        continue;
                    }
                    if guard.is_complete() {
                        return;
                    }
                }
            })
            .ok();
    }

    /// Wait until background indexing finishes (for deterministic tests/benchmarks).
    pub fn wait_for_indexing(&self) {
        while !self.index.read().is_complete() {
            thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    pub fn file_size(&self) -> u64 {
        self.file_size
    }

    pub fn is_markdown(&self) -> bool {
        self.is_markdown
    }

    pub fn is_binary(&self) -> bool {
        self.is_binary
    }

    pub fn is_mapped(&self) -> bool {
        matches!(self.store, BackingStore::Mapped(_))
    }

    pub fn encoding(&self) -> TextEncoding {
        *self.encoding.read()
    }

    /// Switches decoding encoding. Re-indexes automatically when switching to/from UTF-16.
    pub fn set_encoding(self: &Arc<Self>, new_enc: TextEncoding) {
        let old_enc = {
            let mut guard = self.encoding.write();
            let old = *guard;
            if old == new_enc {
                return;
            }
            *guard = new_enc;
            old
        };

        let old_bom = old_enc.bom_len(self.store.as_bytes());
        let new_bom = new_enc.bom_len(self.store.as_bytes());
        if old_enc.is_utf16() != new_enc.is_utf16() || old_bom != new_bom {
            // Cancel any running indexer and rebuild cleanly.
            self.cancel_flag.read().store(true, Ordering::Relaxed);
            let new_cancel = Arc::new(AtomicBool::new(false));
            *self.cancel_flag.write() = new_cancel;

            let bytes = self.store.as_bytes();
            let mut fresh = SparseLineIndex::new(self.file_size, new_bom, new_enc);
            fresh.advance_to(bytes, INITIAL_SYNC_BYTES.min(bytes.len()));
            *self.index.write() = fresh;
            self.start_background_indexing();
        }
    }

    pub fn total_lines(&self) -> usize {
        self.index.read().total_lines()
    }

    pub fn is_indexing_complete(&self) -> bool {
        self.index.read().is_complete()
    }

    pub fn indexing_progress(&self) -> f32 {
        self.index.read().progress()
    }

    pub fn index_memory_bytes(&self) -> usize {
        self.index.read().memory_bytes()
    }

    pub fn raw_bytes(&self) -> &[u8] {
        self.store.as_bytes()
    }

    fn bytes_in(&self, range: Range<usize>) -> Option<&[u8]> {
        let bytes = self.store.as_bytes();
        if range.start > range.end || range.end > bytes.len() {
            None
        } else {
            Some(&bytes[range])
        }
    }

    /// Maps an arbitrary raw byte offset to its 0-based line index.
    pub fn byte_offset_to_line(&self, byte_offset: usize) -> usize {
        self.index
            .read()
            .byte_offset_to_line(self.store.as_bytes(), byte_offset)
    }

    /// Returns the raw byte range for 0-based `line_idx` (excluding trailing newline).
    pub fn line_byte_range(&self, line_idx: usize) -> Option<Range<usize>> {
        self.index
            .read()
            .line_byte_range(self.store.as_bytes(), line_idx)
    }

    /// Reads and decodes line `line_idx`, applying [`MAX_DISPLAY_LINE_BYTES`] protection.
    pub fn read_line(&self, line_idx: usize) -> Option<DecodedLine> {
        let range = self.line_byte_range(line_idx)?;
        let raw = self.bytes_in(range.clone())?;
        let enc = self.encoding();

        let original_byte_len = raw.len();
        // Pre-cap raw bytes before decoding huge lines so a 100MB single-line JSON never
        // allocates 100MB inside `decode_line`.
        let pre_cap = if enc.is_utf16() {
            (MAX_DISPLAY_LINE_BYTES * 2 + 16).min(raw.len()) & !1
        } else {
            (MAX_DISPLAY_LINE_BYTES + 16).min(raw.len())
        };

        let decoded = decode_line(&raw[..pre_cap], enc);
        let mut truncated = pre_cap < raw.len();

        let text = if decoded.len() > MAX_DISPLAY_LINE_BYTES {
            truncated = true;
            let end = floor_char_boundary(&decoded, MAX_DISPLAY_LINE_BYTES);
            decoded[..end].to_string()
        } else if truncated {
            // Trim possible trailing replacement artifact if pre_cap split a multibyte char.
            let safe_end = floor_char_boundary(&decoded, decoded.len().saturating_sub(4));
            decoded[..safe_end].to_string()
        } else {
            decoded.into_owned()
        };

        Some(DecodedLine {
            text,
            byte_range: range,
            truncated,
            original_byte_len,
        })
    }

    /// Extracts text between two displayed `(line, utf8_col)` positions with a 32 MB safety cap.
    ///
    /// Returns `(extracted_text, was_capped)`.
    pub fn extract_range(
        &self,
        start_line: usize,
        start_col: usize,
        end_line: usize,
        end_col: usize,
    ) -> anyhow::Result<(String, bool)> {
        let total = self.total_lines();
        if total == 0 {
            return Ok((String::new(), false));
        }
        let s_line = start_line.min(total - 1);
        let e_line = end_line.min(total - 1);
        if s_line > e_line {
            return Ok((String::new(), false));
        }

        let mut out = String::new();
        let mut capped = false;
        let enc = self.encoding();

        for line_idx in s_line..=e_line {
            let Some(range) = self.line_byte_range(line_idx) else {
                break;
            };
            let Some(line_raw) = self.bytes_in(range) else {
                break;
            };
            // Cap decoding per huge line to MAX_COPY_BYTES remaining budget.
            let remaining_budget = MAX_COPY_BYTES.saturating_sub(out.len());
            if remaining_budget == 0 {
                capped = true;
                break;
            }
            let slice_raw = if line_raw.len() > remaining_budget + 8 {
                capped = true;
                let cut = if enc.is_utf16() {
                    remaining_budget & !1
                } else {
                    remaining_budget
                };
                &line_raw[..cut.min(line_raw.len())]
            } else {
                line_raw
            };
            let decoded = decode_line(slice_raw, enc);
            let from = if line_idx == s_line {
                floor_char_boundary(&decoded, start_col.min(decoded.len()))
            } else {
                0
            };
            let to = if line_idx == e_line {
                floor_char_boundary(&decoded, end_col.min(decoded.len()))
            } else {
                decoded.len()
            };

            if from <= to {
                let piece = &decoded[from..to];
                if out.len() + piece.len() > MAX_COPY_BYTES {
                    let take = floor_char_boundary(piece, MAX_COPY_BYTES - out.len());
                    out.push_str(&piece[..take]);
                    capped = true;
                    break;
                }
                out.push_str(piece);
            }

            if line_idx < e_line {
                if out.len() + 1 > MAX_COPY_BYTES {
                    capped = true;
                    break;
                }
                out.push('\n');
            }
        }

        Ok((out, capped))
    }

    /// Decodes the entire document into a `String` if its raw byte size is `<= max_bytes`.
    pub fn full_text_if_within(&self, max_bytes: usize) -> Option<String> {
        let bytes = self.store.as_bytes();
        if bytes.len() > max_bytes {
            return None;
        }
        let enc = self.encoding();
        let bom = enc.bom_len(bytes);
        Some(decode_line(&bytes[bom..], enc).into_owned())
    }
}

/// A mapped file that shrank on disk must be reopened before the next read.
///
/// Touching a page past the new end of a read-only mmap raises SIGBUS on Unix
/// and an in-page error on Windows. Files at or below 4 MB are not mapped.
pub fn mapped_file_shrank(is_mapped: bool, mapped_len: u64, new_len: u64) -> bool {
    is_mapped && new_len < mapped_len
}

/// Returns `true` if `path` has a Markdown file extension.
pub fn is_markdown_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "md" | "markdown" | "mdown" | "mkd" | "mdx"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huge_single_line_is_safely_truncated_at_utf8_boundary() {
        // Construct > 40 KB single line of 3-byte Chinese characters.
        let line = "中".repeat(15_000);
        let doc = Document::from_bytes("huge_single.json", line.into_bytes());
        doc.wait_for_indexing();

        assert_eq!(doc.total_lines(), 1);
        let decoded = doc.read_line(0).unwrap();
        assert!(decoded.truncated);
        assert!(decoded.text.len() <= MAX_DISPLAY_LINE_BYTES);
        assert_eq!(decoded.original_byte_len, 45_000);
        assert!(decoded.text.chars().all(|c| c == '中'));
    }

    #[test]
    fn extract_range_works_across_lines() {
        let doc = Document::from_bytes("sample.txt", b"alpha\nbeta\ngamma".to_vec());
        doc.wait_for_indexing();
        let (text, capped) = doc.extract_range(0, 2, 2, 3).unwrap();
        assert!(!capped);
        assert_eq!(text, "pha\nbeta\ngam");
    }

    #[test]
    fn mapped_shrink_is_the_only_reload_trigger() {
        assert!(mapped_file_shrank(true, 8_000_000, 100));
        assert!(!mapped_file_shrank(true, 8_000_000, 8_000_000));
        assert!(!mapped_file_shrank(true, 8_000_000, 9_000_000));
        assert!(!mapped_file_shrank(false, 8_000_000, 100));
    }

    #[test]
    fn markdown_extension_detection() {
        assert!(is_markdown_path(Path::new("README.MD")));
        assert!(is_markdown_path(Path::new("notes.markdown")));
        assert!(!is_markdown_path(Path::new("main.rs")));
    }
}
