//! Huge-file document model with hybrid storage, background indexing,
//! long-line segmentation, and safe range extraction.

use std::fs::{self, File};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use anyhow::Context;
use memmap2::Mmap;
use parking_lot::RwLock;

use crate::engine::buffer::{LineEnding, detect_line_ending, normalize_to_lf};
use crate::engine::encoding::{
    TextEncoding, decode_line, detect_encoding, floor_char_boundary, is_likely_binary,
};
use crate::engine::line_index::{BG_CHUNK_BYTES, INITIAL_SYNC_BYTES, SparseLineIndex};

/// Files up to 4 MB are loaded into `Arc<[u8]>` so external truncation cannot cause SIGBUS.
pub const IN_MEMORY_THRESHOLD: u64 = 4 * 1024 * 1024;

pub use crate::engine::line_index::MAX_DISPLAY_LINE_BYTES;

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

/// Decoded virtual line ready for viewport layout and rendering.
#[derive(Debug, Clone)]
pub struct DecodedLine {
    pub text: String,
    pub byte_range: Range<usize>,
    /// The next virtual line continues this same physical line (no newline between them).
    pub continues_to_next: bool,
}

/// Read-only document backing both small files and multi-GB memory-mapped files.
pub struct Document {
    path: PathBuf,
    file_name: String,
    file_size: u64,
    is_markdown: bool,
    is_binary: bool,
    is_untitled: bool,
    store: BackingStore,
    encoding: RwLock<TextEncoding>,
    line_ending: RwLock<LineEnding>,
    index: Arc<RwLock<SparseLineIndex>>,
    cancel_flag: RwLock<Arc<AtomicBool>>,
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Document")
            .field("path", &self.path)
            .field("file_size", &self.file_size)
            .field("encoding", &self.encoding())
            .field("line_ending", &self.line_ending())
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

    /// Creates an in-memory, path-less document for a new untitled tab.
    pub fn new_untitled(title: impl Into<String>, initial_text: &str) -> Arc<Self> {
        let text = normalize_to_lf(initial_text);
        let bytes: Arc<[u8]> = Arc::from(text.into_bytes());
        let file_size = bytes.len() as u64;
        let mut index = SparseLineIndex::new(file_size, 0, TextEncoding::Utf8);
        index.advance_to(&bytes, INITIAL_SYNC_BYTES.min(bytes.len()));

        let doc = Arc::new(Self {
            path: PathBuf::new(),
            file_name: title.into(),
            file_size,
            is_markdown: false,
            is_binary: false,
            is_untitled: true,
            store: BackingStore::InMemory(bytes),
            encoding: RwLock::new(TextEncoding::Utf8),
            line_ending: RwLock::new(LineEnding::Lf),
            index: Arc::new(RwLock::new(index)),
            cancel_flag: RwLock::new(Arc::new(AtomicBool::new(false))),
        });
        doc.start_background_indexing();
        doc
    }

    fn build_with_store(path: PathBuf, store: BackingStore, encoding: TextEncoding) -> Arc<Self> {
        let bytes = store.as_bytes();
        let file_size = bytes.len() as u64;
        let bom_len = encoding.bom_len(bytes);
        let mut index = SparseLineIndex::new(file_size, bom_len, encoding);
        index.advance_to(bytes, INITIAL_SYNC_BYTES.min(bytes.len()));
        let line_ending = detect_line_ending(&bytes[..bytes.len().min(64 * 1024)], encoding);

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
            is_untitled: false,
            store,
            encoding: RwLock::new(encoding),
            line_ending: RwLock::new(line_ending),
            index: Arc::new(RwLock::new(index)),
            cancel_flag: RwLock::new(Arc::new(AtomicBool::new(false))),
        })
    }

    pub fn cancel_indexing(&self) {
        self.cancel_flag.read().store(true, Ordering::Relaxed);
    }

    fn start_background_indexing(self: &Arc<Self>) {
        if self.index.read().is_complete() {
            return;
        }
        let weak = Arc::downgrade(self);
        let cancel = Arc::clone(&self.cancel_flag.read());
        thread::Builder::new()
            .name("gmtext-indexer".into())
            .spawn(move || {
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let Some(doc) = weak.upgrade() else {
                        return;
                    };
                    let bytes = doc.store.as_bytes();
                    let params = {
                        let guard = doc.index.read();
                        guard.next_chunk_params(bytes.len(), BG_CHUNK_BYTES)
                    };
                    let Some((start, target, base_nl, bom_len, enc, segment_start)) = params else {
                        return;
                    };
                    let chunk = SparseLineIndex::scan_chunk(
                        bytes,
                        start,
                        target,
                        base_nl,
                        bom_len,
                        enc,
                        segment_start,
                    );
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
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

    pub fn is_untitled(&self) -> bool {
        self.is_untitled
    }

    pub fn line_ending(&self) -> LineEnding {
        *self.line_ending.read()
    }

    pub fn set_line_ending(&self, line_ending: LineEnding) {
        *self.line_ending.write() = line_ending;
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

    /// Physical newline index for a virtual line.
    ///
    /// Overlong physical lines occupy several virtual lines. Files with no line
    /// over [`MAX_DISPLAY_LINE_BYTES`] return `virtual_line` unchanged.
    pub fn physical_line(&self, virtual_line: usize) -> usize {
        self.index.read().physical_line(virtual_line)
    }

    /// First virtual line of the 0-based physical line `physical`.
    pub fn first_virtual_line(&self, physical: usize) -> usize {
        self.index.read().first_virtual_line(physical)
    }

    /// Reads and decodes virtual line `line_idx`.
    ///
    /// Each returned line is one segment of at most [`MAX_DISPLAY_LINE_BYTES`]
    /// UTF-8 bytes. Segments of one physical line are adjacent virtual lines;
    /// concatenating them restores the physical line with nothing omitted.
    pub fn read_line(&self, line_idx: usize) -> Option<DecodedLine> {
        let range = self.line_byte_range(line_idx)?;
        let raw = self.bytes_in(range.clone())?;
        let enc = self.encoding();
        let text = decode_line(raw, enc).into_owned();
        let continues_to_next = self.index.read().continues_to_next(line_idx);
        Some(DecodedLine {
            text,
            byte_range: range,
            continues_to_next,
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
                let continues = self.index.read().continues_to_next(line_idx);
                if !continues {
                    if out.len() + 1 > MAX_COPY_BYTES {
                        capped = true;
                        break;
                    }
                    out.push('\n');
                }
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
    fn huge_single_line_is_segmented_on_utf8_boundaries_without_dropping_bytes() {
        // 15_000 × 3-byte '中' = 45_000 bytes, well over the 16 KB segment size.
        let line = "中".repeat(15_000);
        let doc = Document::from_bytes("huge_single.json", line.clone().into_bytes());
        doc.wait_for_indexing();

        assert!(doc.total_lines() > 1);
        let mut joined = String::new();
        for idx in 0..doc.total_lines() {
            let decoded = doc.read_line(idx).unwrap();
            assert!(
                decoded.text.len() <= MAX_DISPLAY_LINE_BYTES,
                "segment {idx} is {} bytes",
                decoded.text.len()
            );
            assert!(
                decoded.text.chars().all(|c| c == '中'),
                "segment {idx} split a multibyte character"
            );
            let continues = idx + 1 < doc.total_lines();
            assert_eq!(decoded.continues_to_next, continues);
            joined.push_str(&decoded.text);
        }
        assert_eq!(joined, line);
        assert_eq!(doc.physical_line(0), 0);
        assert_eq!(doc.physical_line(doc.total_lines() - 1), 0);
        assert_eq!(doc.first_virtual_line(0), 0);
    }

    #[test]
    fn segment_boundaries_keep_lines_just_under_at_and_over_the_cap_intact() {
        let under = "a".repeat(MAX_DISPLAY_LINE_BYTES - 1);
        let exact = "b".repeat(MAX_DISPLAY_LINE_BYTES);
        let over = "c".repeat(MAX_DISPLAY_LINE_BYTES + 1);
        // 5461 × '中' = 16_383 bytes (one under the cap). 5462 × '中' = 16_386 bytes,
        // so the cap lands inside a 3-byte character.
        let under_chars = "中".repeat((MAX_DISPLAY_LINE_BYTES - 1) / 3);
        let over_chars = "中".repeat((MAX_DISPLAY_LINE_BYTES / 3) + 1);
        let source = format!("{under}\n{exact}\n{over}\n{under_chars}\n{over_chars}");

        let doc = Document::from_bytes("bounds.txt", source.into_bytes());
        doc.wait_for_indexing();

        assert_eq!(doc.read_line(0).unwrap().text, under);
        assert!(!doc.read_line(0).unwrap().continues_to_next);
        assert_eq!(doc.read_line(1).unwrap().text, exact);
        assert!(!doc.read_line(1).unwrap().continues_to_next);

        let mut over_joined = String::new();
        let mut idx = 2usize;
        loop {
            let decoded = doc.read_line(idx).unwrap();
            assert!(decoded.text.len() <= MAX_DISPLAY_LINE_BYTES);
            over_joined.push_str(&decoded.text);
            if !decoded.continues_to_next {
                break;
            }
            idx += 1;
        }
        assert_eq!(over_joined, over);
        assert!(idx > 2);

        idx += 1;
        assert_eq!(doc.read_line(idx).unwrap().text, under_chars);
        assert!(!doc.read_line(idx).unwrap().continues_to_next);

        idx += 1;
        let mut chars_joined = String::new();
        let split_at = idx;
        loop {
            let decoded = doc.read_line(idx).unwrap();
            assert!(decoded.text.is_char_boundary(decoded.text.len()));
            assert!(decoded.text.chars().all(|c| c == '中'));
            assert!(decoded.text.len() <= MAX_DISPLAY_LINE_BYTES);
            chars_joined.push_str(&decoded.text);
            if !decoded.continues_to_next {
                break;
            }
            idx += 1;
        }
        assert_eq!(chars_joined, over_chars);
        assert!(idx > split_at);
        let (copied, capped) = doc.extract_range(split_at, 0, idx, usize::MAX).unwrap();
        assert!(!capped);
        assert_eq!(copied, over_chars);
    }

    #[test]
    fn utf16_long_line_is_segmented_on_decoded_boundaries() {
        let text = "a".repeat(MAX_DISPLAY_LINE_BYTES + 3) + "文";
        let mut bytes = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let doc = Document::from_bytes("wide-utf16.txt", bytes);
        doc.wait_for_indexing();
        assert_eq!(doc.encoding(), TextEncoding::Utf16Le);
        assert!(doc.total_lines() > 1);
        let mut joined = String::new();
        for idx in 0..doc.total_lines() {
            let line = doc.read_line(idx).unwrap();
            assert!(line.text.len() <= MAX_DISPLAY_LINE_BYTES);
            joined.push_str(&line.text);
        }
        assert_eq!(joined, text);
        assert!(joined.ends_with('文'));
    }

    #[test]
    fn extract_range_does_not_insert_newlines_between_segments() {
        let over = "d".repeat(MAX_DISPLAY_LINE_BYTES + 4);
        let source = format!("head\n{over}\ntail");
        let doc = Document::from_bytes("segments.txt", source.into_bytes());
        doc.wait_for_indexing();
        let last = doc.total_lines() - 1;
        let (text, capped) = doc.extract_range(0, 0, last, usize::MAX).unwrap();
        assert!(!capped);
        assert_eq!(text, format!("head\n{over}\ntail"));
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
    fn untitled_documents_are_in_memory_and_normalize_line_endings() {
        let doc = Document::new_untitled("Untitled 1", "first\r\nsecond\r\n");
        doc.wait_for_indexing();
        assert!(doc.is_untitled());
        assert_eq!(doc.file_name(), "Untitled 1");
        assert_eq!(doc.file_size(), 13);
        assert_eq!(doc.total_lines(), 2);
        assert_eq!(doc.encoding(), TextEncoding::Utf8);
        assert_eq!(doc.line_ending(), LineEnding::Lf);
        assert_eq!(
            doc.full_text_if_within(64).as_deref(),
            Some("first\nsecond\n")
        );
        assert!(doc.path().as_os_str().is_empty());
    }

    #[test]
    fn markdown_extension_detection() {
        assert!(is_markdown_path(Path::new("README.MD")));
        assert!(is_markdown_path(Path::new("notes.markdown")));
        assert!(!is_markdown_path(Path::new("main.rs")));
    }

    #[test]
    fn background_indexer_cancels_and_drops_when_owner_drops() {
        let payload = vec![b'a'; 16 * 1024 * 1024];
        let doc = Document::from_bytes("huge_cancel.txt", payload);
        let weak = Arc::downgrade(&doc);
        doc.cancel_indexing();
        drop(doc);

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while weak.strong_count() > 0 && std::time::Instant::now() < deadline {
            thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(weak.strong_count(), 0);
    }
}
