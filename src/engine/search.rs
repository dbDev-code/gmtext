//! Cancellable streaming search engine for huge files.
//!
//! - UTF-8 plain case-sensitive searches use `memchr::memmem::Finder` across raw bytes.
//! - Case-insensitive and regex searches use `regex::bytes::Regex` (on UTF-8) or per-line
//!   decoding (on legacy encodings like GB18030 / Shift_JIS / UTF-16).
//! - Stores up to [`MAX_CACHED_MATCHES`] match offsets for instant navigation while keeping
//!   exact `total_count` and providing on-demand line highlighting for any visible row.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use memchr::memmem::Finder;
use parking_lot::RwLock;
use regex::bytes::RegexBuilder as BytesRegexBuilder;
use regex::{Regex, RegexBuilder as StrRegexBuilder};

use crate::engine::document::Document;
use crate::engine::line_index::utf8_segment_split_at_or_before;

/// Maximum match coordinates retained in RAM for prev/next navigation.
pub const MAX_CACHED_MATCHES: usize = 200_000;

/// User search parameters.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchOptions {
    pub query: String,
    pub case_sensitive: bool,
    pub use_regex: bool,
}

impl SearchOptions {
    /// Compiles a string-level matcher for real-time visible-line highlighting.
    pub fn compile_line_regex(&self) -> Result<Option<Regex>, String> {
        if self.query.is_empty() {
            return Ok(None);
        }
        let pattern = if self.use_regex {
            self.query.clone()
        } else {
            regex::escape(&self.query)
        };
        StrRegexBuilder::new(&pattern)
            .case_insensitive(!self.case_sensitive)
            .size_limit(4 * 1024 * 1024)
            .build()
            .map(Some)
            .map_err(|e| e.to_string())
    }
}

/// Single search hit inside a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    pub byte_range: Range<usize>,
    pub line_idx: usize,
    pub col_byte_start: usize,
    pub col_byte_end: usize,
}

/// Thread-safe snapshot of search progress and matches.
#[derive(Debug, Clone, Default)]
pub struct SearchSnapshot {
    pub matches: Vec<SearchMatch>,
    pub total_count: usize,
    pub truncated: bool,
    pub is_running: bool,
    pub progress: f32,
    pub error: Option<String>,
}

/// Handle to a running or completed background search job.
#[derive(Debug, Clone)]
pub struct SearchJob {
    snapshot: Arc<RwLock<SearchSnapshot>>,
    cancel: Arc<AtomicBool>,
    line_regex: Option<Regex>,
}

impl SearchJob {
    /// Creates an empty, idle search job.
    pub fn empty() -> Self {
        Self {
            snapshot: Arc::new(RwLock::new(SearchSnapshot::default())),
            cancel: Arc::new(AtomicBool::new(false)),
            line_regex: None,
        }
    }

    /// Cancels any active background work associated with this job.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Returns a cloned snapshot of current results.
    pub fn snapshot(&self) -> SearchSnapshot {
        self.snapshot.read().clone()
    }

    /// Returns match counts and running flag cheaply without cloning all matches.
    pub fn summary(&self) -> (usize, bool, bool, Option<String>) {
        let g = self.snapshot.read();
        (g.total_count, g.truncated, g.is_running, g.error.clone())
    }

    /// Returns scan progress in `0.0..=1.0` without cloning the match list.
    pub fn progress(&self) -> f32 {
        self.snapshot.read().progress
    }

    /// Returns `match_idx`-th hit if stored.
    pub fn get_match(&self, idx: usize) -> Option<SearchMatch> {
        self.snapshot.read().matches.get(idx).cloned()
    }

    /// Returns number of stored navigable matches.
    pub fn stored_len(&self) -> usize {
        self.snapshot.read().matches.len()
    }

    /// Finds highlight byte ranges on an arbitrary visible line (even beyond `MAX_CACHED_MATCHES`).
    pub fn find_in_line(&self, line_text: &str) -> Vec<Range<usize>> {
        let Some(re) = &self.line_regex else {
            return Vec::new();
        };
        re.find_iter(line_text)
            .map(|m| m.start()..m.end())
            .filter(|r| !r.is_empty())
            .collect()
    }

    /// Starts a background search across `doc`.
    pub fn start(doc: Arc<Document>, opts: SearchOptions) -> Self {
        if opts.query.is_empty() {
            return Self::empty();
        }

        let line_regex = match opts.compile_line_regex() {
            Ok(re) => re,
            Err(err) => {
                return Self {
                    snapshot: Arc::new(RwLock::new(SearchSnapshot {
                        error: Some(err),
                        ..Default::default()
                    })),
                    cancel: Arc::new(AtomicBool::new(false)),
                    line_regex: None,
                };
            }
        };

        let snapshot = Arc::new(RwLock::new(SearchSnapshot {
            is_running: true,
            progress: 0.0,
            ..Default::default()
        }));
        let cancel = Arc::new(AtomicBool::new(false));

        let snap_bg = Arc::clone(&snapshot);
        let cancel_bg = Arc::clone(&cancel);

        thread::Builder::new()
            .name("gmtext-search".into())
            .spawn(move || {
                run_search_worker(doc, opts, snap_bg, cancel_bg);
            })
            .ok();

        Self {
            snapshot,
            cancel,
            line_regex,
        }
    }

    /// Waits for completion (intended for deterministic tests and benchmarks).
    pub fn wait(&self) {
        while self.snapshot.read().is_running {
            thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

fn run_search_worker(
    doc: Arc<Document>,
    opts: SearchOptions,
    snapshot: Arc<RwLock<SearchSnapshot>>,
    cancel: Arc<AtomicBool>,
) {
    let enc = doc.encoding();
    let data = doc.raw_bytes();

    if enc.is_utf8_compatible() {
        let bom = enc.bom_len(data);
        if !opts.use_regex && opts.case_sensitive {
            search_utf8_memmem(data, bom, opts.query.as_bytes(), &snapshot, &cancel);
        } else {
            let pattern = if opts.use_regex {
                opts.query.clone()
            } else {
                regex::escape(&opts.query)
            };
            match BytesRegexBuilder::new(&pattern)
                .case_insensitive(!opts.case_sensitive)
                .multi_line(true)
                .size_limit(4 * 1024 * 1024)
                .build()
            {
                Ok(re) => search_utf8_regex(data, bom, &re, &snapshot, &cancel),
                Err(err) => {
                    let mut g = snapshot.write();
                    g.error = Some(err.to_string());
                    g.is_running = false;
                }
            }
        }
    } else {
        search_decoded_by_line(&doc, &opts, &snapshot, &cancel);
    }

    let mut g = snapshot.write();
    g.is_running = false;
    g.progress = 1.0;
}

/// Tracks exact line index and line-start byte offset monotonically across raw UTF-8 bytes,
/// independent of whether background `SparseLineIndex` indexing has finished.
struct LineCursor {
    pos: usize,
    line_idx: usize,
    line_start: usize,
}

impl LineCursor {
    fn new(start_offset: usize) -> Self {
        Self {
            pos: start_offset,
            line_idx: 0,
            line_start: start_offset,
        }
    }

    #[inline]
    fn locate(&mut self, data: &[u8], abs_start: usize, abs_end: usize) -> (usize, usize, usize) {
        if abs_start > self.pos {
            let mut cursor = self.pos.max(self.line_start);
            while cursor < abs_start {
                if let Some(rel) = memchr::memchr(b'\n', &data[cursor..abs_start]) {
                    let nl = cursor + rel;
                    self.consume_segments_before(data, nl);
                    if self.line_start <= nl {
                        self.line_idx += 1;
                        self.line_start = nl + 1;
                    }
                    cursor = nl + 1;
                } else {
                    self.consume_segments_before(data, abs_start);
                    break;
                }
            }
            self.pos = abs_start;
        }
        (
            self.line_idx,
            abs_start.saturating_sub(self.line_start),
            abs_end.saturating_sub(self.line_start),
        )
    }

    fn consume_segments_before(&mut self, data: &[u8], limit: usize) {
        while let Some(split) = utf8_segment_split_at_or_before(data, self.line_start, limit) {
            self.line_idx += 1;
            self.line_start = split;
            if split >= limit {
                break;
            }
        }
    }
}

fn search_utf8_memmem(
    data: &[u8],
    start_offset: usize,
    needle: &[u8],
    snapshot: &Arc<RwLock<SearchSnapshot>>,
    cancel: &AtomicBool,
) {
    if needle.is_empty() || start_offset >= data.len() {
        return;
    }
    let finder = Finder::new(needle);
    let mut cursor = LineCursor::new(start_offset);
    let mut batch = Vec::with_capacity(256);
    let mut last_flush = 0usize;
    let flush_step = 4 * 1024 * 1024;
    let total_len = data.len().max(1);

    for rel in finder.find_iter(&data[start_offset..]) {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let abs_start = start_offset + rel;
        let abs_end = abs_start + needle.len();
        let (line_idx, col_byte_start, col_byte_end) = cursor.locate(data, abs_start, abs_end);

        batch.push(SearchMatch {
            byte_range: abs_start..abs_end,
            line_idx,
            col_byte_start,
            col_byte_end,
        });

        if batch.len() >= 512 || abs_start.saturating_sub(last_flush) >= flush_step {
            last_flush = abs_start;
            flush_batch(snapshot, &mut batch, abs_end as f32 / total_len as f32);
        }
    }
    flush_batch(snapshot, &mut batch, 1.0);
}

fn search_utf8_regex(
    data: &[u8],
    start_offset: usize,
    re: &regex::bytes::Regex,
    snapshot: &Arc<RwLock<SearchSnapshot>>,
    cancel: &AtomicBool,
) {
    if start_offset >= data.len() {
        return;
    }
    let mut cursor = LineCursor::new(start_offset);
    let mut batch = Vec::with_capacity(256);
    let mut last_flush = 0usize;
    let flush_step = 4 * 1024 * 1024;
    let total_len = data.len().max(1);

    // Scan in line-aligned 8 MB blocks so cross-block line regexes never split mid-line.
    let mut pos = start_offset;
    let block_size = 8 * 1024 * 1024;
    while pos < data.len() {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let mut end = (pos + block_size).min(data.len());
        if end < data.len() {
            if let Some(nl) = memchr::memchr(b'\n', &data[end..]) {
                end += nl + 1;
            } else {
                end = data.len();
            }
        }

        for m in re.find_iter(&data[pos..end]) {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            if m.is_empty() {
                continue;
            }
            let abs_start = pos + m.start();
            let abs_end = pos + m.end();
            let (line_idx, col_byte_start, col_byte_end) = cursor.locate(data, abs_start, abs_end);

            batch.push(SearchMatch {
                byte_range: abs_start..abs_end,
                line_idx,
                col_byte_start,
                col_byte_end,
            });

            if batch.len() >= 512 || abs_start.saturating_sub(last_flush) >= flush_step {
                last_flush = abs_start;
                flush_batch(snapshot, &mut batch, abs_end as f32 / total_len as f32);
            }
        }

        pos = end;
        flush_batch(snapshot, &mut batch, pos as f32 / total_len as f32);
    }
}

fn search_decoded_by_line(
    doc: &Document,
    opts: &SearchOptions,
    snapshot: &Arc<RwLock<SearchSnapshot>>,
    cancel: &AtomicBool,
) {
    let Ok(Some(re)) = opts.compile_line_regex() else {
        return;
    };
    // Ensure index is finished so we inspect all lines cleanly.
    doc.wait_for_indexing();
    let total = doc.total_lines();
    let mut batch = Vec::with_capacity(128);

    for line_idx in 0..total {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        if let Some(line) = doc.read_line(line_idx) {
            for m in re.find_iter(&line.text) {
                if m.is_empty() {
                    continue;
                }
                batch.push(SearchMatch {
                    byte_range: line.byte_range.clone(),
                    line_idx,
                    col_byte_start: m.start(),
                    col_byte_end: m.end(),
                });
            }
        }
        if batch.len() >= 256 || line_idx % 4096 == 0 {
            flush_batch(
                snapshot,
                &mut batch,
                (line_idx + 1) as f32 / total.max(1) as f32,
            );
        }
    }
    flush_batch(snapshot, &mut batch, 1.0);
}

fn flush_batch(
    snapshot: &Arc<RwLock<SearchSnapshot>>,
    batch: &mut Vec<SearchMatch>,
    progress: f32,
) {
    if batch.is_empty() {
        snapshot.write().progress = progress;
        return;
    }
    let mut g = snapshot.write();
    g.progress = progress;
    g.total_count += batch.len();
    if g.matches.len() < MAX_CACHED_MATCHES {
        let room = MAX_CACHED_MATCHES - g.matches.len();
        let take = room.min(batch.len());
        g.matches.extend(batch.drain(..take));
        if !batch.is_empty() {
            g.truncated = true;
            batch.clear();
        }
    } else {
        g.truncated = true;
        batch.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_case_insensitive_and_regex_search() {
        let content = "Alpha beta\nALPHA gamma\nvalue=12345\nvalue=99\n";
        let doc = Document::from_bytes("test.log", content.as_bytes().to_vec());
        doc.wait_for_indexing();

        // Case-sensitive plain
        let job1 = SearchJob::start(
            Arc::clone(&doc),
            SearchOptions {
                query: "Alpha".into(),
                case_sensitive: true,
                use_regex: false,
            },
        );
        job1.wait();
        let snap1 = job1.snapshot();
        assert_eq!(snap1.total_count, 1);
        assert_eq!(snap1.matches[0].line_idx, 0);
        assert_eq!(snap1.matches[0].col_byte_start, 0);

        // Case-insensitive plain
        let job2 = SearchJob::start(
            Arc::clone(&doc),
            SearchOptions {
                query: "alpha".into(),
                case_sensitive: false,
                use_regex: false,
            },
        );
        job2.wait();
        let snap2 = job2.snapshot();
        assert_eq!(snap2.total_count, 2);
        assert_eq!(snap2.matches[1].line_idx, 1);

        // Regex search
        let job3 = SearchJob::start(
            Arc::clone(&doc),
            SearchOptions {
                query: r"value=\d{3,}".into(),
                case_sensitive: true,
                use_regex: true,
            },
        );
        job3.wait();
        let snap3 = job3.snapshot();
        assert_eq!(snap3.total_count, 1);
        assert_eq!(snap3.matches[0].line_idx, 2);
        assert_eq!(
            job3.find_in_line("value=12345 value=777"),
            vec![0..11, 12..21]
        );
    }

    #[test]
    fn invalid_regex_reports_error_cleanly() {
        let doc = Document::from_bytes("a.txt", b"hello".to_vec());
        let job = SearchJob::start(
            doc,
            SearchOptions {
                query: "[unclosed".into(),
                case_sensitive: false,
                use_regex: true,
            },
        );
        let snap = job.snapshot();
        assert!(snap.error.is_some());
        assert!(!snap.is_running);
    }

    #[test]
    fn search_line_numbers_accurate_even_beyond_4mb_sync_index() {
        // Build ~5 MB text so initial sync index stops at 4 MB while target is near end.
        let mut buf = "padding-line-0123456789abcdef\n".repeat(170_000);
        buf.push_str("  NEEDLE_AT_TAIL_170000\n");
        let doc = Document::from_bytes("big.log", buf.into_bytes());
        // Search immediately without calling `wait_for_indexing()`.
        let job = SearchJob::start(
            Arc::clone(&doc),
            SearchOptions {
                query: "NEEDLE_AT_TAIL_170000".into(),
                case_sensitive: true,
                use_regex: false,
            },
        );
        job.wait();
        let snap = job.snapshot();
        assert_eq!(snap.total_count, 1);
        assert_eq!(snap.matches[0].line_idx, 170_000);
        assert_eq!(snap.matches[0].col_byte_start, 2);
    }

    #[test]
    fn search_hit_inside_a_later_segment_uses_the_virtual_line() {
        use crate::engine::MAX_DISPLAY_LINE_BYTES;

        let mut line = "a".repeat(MAX_DISPLAY_LINE_BYTES + 10);
        line.push_str("NEEDLE");
        line.push('\n');
        line.push_str("tail");
        let doc = Document::from_bytes("long.log", line.into_bytes());
        doc.wait_for_indexing();
        let job = SearchJob::start(
            Arc::clone(&doc),
            SearchOptions {
                query: "NEEDLE".into(),
                case_sensitive: true,
                use_regex: false,
            },
        );
        job.wait();
        let snap = job.snapshot();
        assert_eq!(snap.total_count, 1);
        assert_eq!(snap.matches[0].line_idx, 1);
        assert_eq!(snap.matches[0].col_byte_start, 10);
        let segment = doc.read_line(1).unwrap();
        assert!(segment.text.contains("NEEDLE"));
        assert_eq!(&segment.text[10..16], "NEEDLE");
    }
}
