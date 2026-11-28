//! Sparse line offset index for multi-GB text files.
//!
//! Stores one `u64` byte offset every [`CHECKPOINT_STRIDE`] (64) lines, keeping memory
//! under ~12.5 MB for a 100-million-line file while providing sub-microsecond random line access.

use std::ops::Range;

use memchr::memchr_iter;

use crate::engine::encoding::TextEncoding;

/// Number of lines between consecutive byte-offset checkpoints.
pub const CHECKPOINT_STRIDE: usize = 64;

/// Prefix size indexed synchronously on file open for instantaneous first-screen rendering.
pub const INITIAL_SYNC_BYTES: usize = 4 * 1024 * 1024;

/// Background indexing chunk size.
pub const BG_CHUNK_BYTES: usize = 8 * 1024 * 1024;

/// Lock-free scan result produced for a contiguous byte range before merging into [`SparseLineIndex`].
#[derive(Debug, Clone)]
pub struct ChunkScanResult {
    pub expected_start_byte: u64,
    pub end_byte: u64,
    pub encoding: TextEncoding,
    pub new_checkpoints: Vec<u64>,
    pub new_newlines: usize,
    pub ended_with_newline: bool,
}

/// Incremental sparse line index over a byte slice.
#[derive(Debug, Clone)]
pub struct SparseLineIndex {
    /// `checkpoints[k]` is the byte offset where line `k * CHECKPOINT_STRIDE` begins.
    checkpoints: Vec<u64>,
    /// Total number of logical lines discovered in `0..indexed_bytes`.
    total_lines: usize,
    /// Number of bytes scanned so far (starting from 0, including BOM).
    indexed_bytes: u64,
    /// Total file size in bytes.
    file_size: u64,
    /// Leading BOM length skipped by line 0.
    bom_len: usize,
    /// Active encoding (determines 1-byte `\n` vs 2-byte aligned UTF-16 `\n` scanning).
    encoding: TextEncoding,
    /// Whether the entire file has been scanned.
    is_complete: bool,
    /// Tracks whether the previous scanned chunk ended with a newline.
    ended_with_newline: bool,
    /// Total newline count seen so far (used to maintain checkpoints across chunks).
    newline_count: usize,
}

impl SparseLineIndex {
    /// Creates an empty index ready to scan `data`.
    pub fn new(file_size: u64, bom_len: usize, encoding: TextEncoding) -> Self {
        let start = bom_len as u64;
        let has_content = file_size > start;
        Self {
            checkpoints: if has_content || file_size == 0 {
                vec![start.min(file_size)]
            } else {
                vec![file_size]
            },
            total_lines: 1,
            indexed_bytes: start.min(file_size),
            file_size,
            bom_len,
            encoding,
            is_complete: file_size <= start,
            ended_with_newline: false,
            newline_count: 0,
        }
    }

    /// Synchronously indexes the whole byte slice (used for tests or re-indexing).
    pub fn build_full(data: &[u8], encoding: TextEncoding) -> Self {
        let bom_len = encoding.bom_len(data);
        let mut idx = Self::new(data.len() as u64, bom_len, encoding);
        idx.advance_to(data, data.len());
        idx
    }

    /// Parameters needed to scan the next chunk lock-free on a background thread.
    pub fn next_chunk_params(
        &self,
        data_len: usize,
        chunk_bytes: usize,
    ) -> Option<(usize, usize, usize, usize, TextEncoding)> {
        if self.is_complete {
            return None;
        }
        let start = self.indexed_bytes as usize;
        let target = start.saturating_add(chunk_bytes).min(data_len);
        Some((
            start,
            target,
            self.newline_count,
            self.bom_len,
            self.encoding,
        ))
    }

    /// Scans `[start_byte..target_byte]` without holding any lock so UI reads stay unblocked.
    pub fn scan_chunk(
        data: &[u8],
        start_byte: usize,
        target_byte: usize,
        base_newline_count: usize,
        bom_len: usize,
        encoding: TextEncoding,
    ) -> ChunkScanResult {
        let target = target_byte.min(data.len());
        let file_len = data.len() as u64;
        let mut start = start_byte;
        let mut newline_count = base_newline_count;
        let mut ended_with_newline = false;
        let mut new_checkpoints = Vec::new();

        let end_byte = if start >= target {
            target
        } else if encoding.is_utf16() {
            let rel = start.saturating_sub(bom_len);
            if !rel.is_multiple_of(2) && start > bom_len {
                start -= 1;
            }
            let end_aligned = bom_len + ((target.saturating_sub(bom_len)) / 2) * 2;
            if end_aligned > start {
                let slice = &data[start..end_aligned];
                let le = encoding == TextEncoding::Utf16Le;
                let (pairs, _) = slice.as_chunks::<2>();
                for (i, pair) in pairs.iter().enumerate() {
                    let is_lf = if le {
                        pair[0] == 0x0A && pair[1] == 0x00
                    } else {
                        pair[0] == 0x00 && pair[1] == 0x0A
                    };
                    if is_lf {
                        let abs_after_nl = (start + i * 2 + 2) as u64;
                        newline_count += 1;
                        ended_with_newline = abs_after_nl >= file_len;
                        if newline_count.is_multiple_of(CHECKPOINT_STRIDE)
                            && abs_after_nl < file_len
                        {
                            new_checkpoints.push(abs_after_nl);
                        }
                    }
                }
                end_aligned
            } else {
                target
            }
        } else {
            let slice = &data[start..target];
            for rel_pos in memchr_iter(b'\n', slice) {
                let abs_after_nl = (start + rel_pos + 1) as u64;
                newline_count += 1;
                ended_with_newline = abs_after_nl >= file_len;
                if newline_count.is_multiple_of(CHECKPOINT_STRIDE) && abs_after_nl < file_len {
                    new_checkpoints.push(abs_after_nl);
                }
            }
            target
        };

        ChunkScanResult {
            expected_start_byte: start_byte as u64,
            end_byte: end_byte as u64,
            encoding,
            new_checkpoints,
            new_newlines: newline_count - base_newline_count,
            ended_with_newline,
        }
    }

    /// Merges a pre-scanned chunk into `self` under a microsecond-scale write lock.
    pub fn apply_scanned_chunk(&mut self, data: &[u8], chunk: ChunkScanResult) -> bool {
        if self.is_complete
            || self.indexed_bytes != chunk.expected_start_byte
            || self.encoding != chunk.encoding
        {
            return false;
        }
        if chunk.new_newlines > 0 {
            self.ended_with_newline = chunk.ended_with_newline;
        }
        self.newline_count += chunk.new_newlines;
        for cp in chunk.new_checkpoints {
            self.checkpoints.push(cp);
        }
        self.indexed_bytes = chunk.end_byte.max(self.indexed_bytes);

        if self.indexed_bytes >= data.len() as u64 {
            self.finalize(data);
        } else {
            self.total_lines = if self.ended_with_newline {
                self.newline_count
            } else {
                self.newline_count + 1
            }
            .max(1);
        }
        true
    }

    /// Advances the index up to `target_byte` (clamped to `data.len()`).
    pub fn advance_to(&mut self, data: &[u8], target_byte: usize) {
        if self.is_complete {
            return;
        }
        let target = target_byte.min(data.len());
        let mut start = self.indexed_bytes as usize;
        if start >= target {
            if target >= data.len() {
                self.finalize(data);
            }
            return;
        }

        if self.encoding.is_utf16() {
            // Ensure 2-byte code-unit alignment relative to `bom_len`.
            let rel = start.saturating_sub(self.bom_len);
            if !rel.is_multiple_of(2) && start > self.bom_len {
                start -= 1;
            }
            let end_aligned = self.bom_len + ((target.saturating_sub(self.bom_len)) / 2) * 2;
            if end_aligned <= start {
                if target >= data.len() {
                    self.finalize(data);
                }
                return;
            }
            let slice = &data[start..end_aligned];
            let le = self.encoding == TextEncoding::Utf16Le;
            let (pairs, _) = slice.as_chunks::<2>();
            for (i, pair) in pairs.iter().enumerate() {
                let is_lf = if le {
                    pair[0] == 0x0A && pair[1] == 0x00
                } else {
                    pair[0] == 0x00 && pair[1] == 0x0A
                };
                if is_lf {
                    let abs_after_nl = start + i * 2 + 2;
                    self.record_newline(abs_after_nl as u64, data.len() as u64);
                }
            }
            self.indexed_bytes = end_aligned as u64;
        } else {
            let slice = &data[start..target];
            for rel_pos in memchr_iter(b'\n', slice) {
                let abs_after_nl = start + rel_pos + 1;
                self.record_newline(abs_after_nl as u64, data.len() as u64);
            }
            self.indexed_bytes = target as u64;
        }

        if self.indexed_bytes >= data.len() as u64 {
            self.finalize(data);
        } else {
            // While scanning, total_lines reflects lines discovered so far.
            self.total_lines = if self.ended_with_newline {
                self.newline_count
            } else {
                self.newline_count + 1
            }
            .max(1);
        }
    }

    #[inline]
    fn record_newline(&mut self, offset_after_nl: u64, file_len: u64) {
        self.newline_count += 1;
        self.ended_with_newline = offset_after_nl >= file_len;
        if self.newline_count.is_multiple_of(CHECKPOINT_STRIDE) && offset_after_nl < file_len {
            let expected_idx = self.newline_count / CHECKPOINT_STRIDE;
            if expected_idx == self.checkpoints.len() {
                self.checkpoints.push(offset_after_nl);
            }
        }
    }

    fn finalize(&mut self, data: &[u8]) {
        self.indexed_bytes = data.len() as u64;
        self.is_complete = true;
        if data.len() <= self.bom_len {
            self.total_lines = 1;
            return;
        }
        // If file ends with a trailing newline, keep total_lines == newline_count
        // (matching standard editors/wc, unless file is empty -> 1 empty line).
        // Wait: if user scrolls to bottom of `a\nb\n`, showing 2 lines (`a`, `b`) matches standard viewers.
        let last_is_nl = if self.encoding.is_utf16() {
            let content_len = data.len().saturating_sub(self.bom_len);
            if content_len >= 2 {
                let tail = &data[self.bom_len + content_len - 2..self.bom_len + content_len];
                if self.encoding == TextEncoding::Utf16Le {
                    tail == [0x0A, 0x00]
                } else {
                    tail == [0x00, 0x0A]
                }
            } else {
                false
            }
        } else {
            data.last().copied() == Some(b'\n')
        };

        self.total_lines = if last_is_nl {
            self.newline_count.max(1)
        } else {
            self.newline_count + 1
        };
    }

    /// Returns total lines indexed so far.
    #[inline]
    pub fn total_lines(&self) -> usize {
        self.total_lines
    }

    /// Returns whether background indexing has finished.
    #[inline]
    pub fn is_complete(&self) -> bool {
        self.is_complete
    }

    /// Returns indexing progress in `[0.0, 1.0]`.
    #[inline]
    pub fn progress(&self) -> f32 {
        if self.is_complete || self.file_size == 0 {
            1.0
        } else {
            (self.indexed_bytes as f64 / self.file_size as f64).clamp(0.0, 1.0) as f32
        }
    }

    /// Returns bytes scanned so far.
    #[inline]
    pub fn indexed_bytes(&self) -> u64 {
        self.indexed_bytes
    }

    /// Returns approximate heap memory used by checkpoint storage in bytes.
    #[inline]
    pub fn memory_bytes(&self) -> usize {
        self.checkpoints.capacity() * std::mem::size_of::<u64>()
    }

    /// Returns the number of checkpoints currently stored.
    #[inline]
    pub fn checkpoint_count(&self) -> usize {
        self.checkpoints.len()
    }

    /// Returns the exact `[start, end)` byte range (excluding trailing `\r\n` or `\n`)
    /// for 0-based `line_idx` within `data`.
    pub fn line_byte_range(&self, data: &[u8], line_idx: usize) -> Option<Range<usize>> {
        if line_idx >= self.total_lines {
            return None;
        }
        if data.len() <= self.bom_len {
            return Some(self.bom_len.min(data.len())..self.bom_len.min(data.len()));
        }

        let cp_idx = line_idx / CHECKPOINT_STRIDE;
        let cp_offset = *self.checkpoints.get(cp_idx)? as usize;
        let mut line_start = cp_offset.min(data.len());
        let rem = line_idx % CHECKPOINT_STRIDE;

        if self.encoding.is_utf16() {
            let le = self.encoding == TextEncoding::Utf16Le;
            let mut skipped = 0usize;
            if rem > 0 {
                let mut pos = line_start;
                while pos + 1 < data.len() {
                    let is_lf = if le {
                        data[pos] == 0x0A && data[pos + 1] == 0x00
                    } else {
                        data[pos] == 0x00 && data[pos + 1] == 0x0A
                    };
                    pos += 2;
                    if is_lf {
                        skipped += 1;
                        if skipped == rem {
                            line_start = pos;
                            break;
                        }
                    }
                }
                if skipped < rem {
                    return None;
                }
            }

            let mut line_end = line_start;
            while line_end + 1 < data.len() {
                let is_lf = if le {
                    data[line_end] == 0x0A && data[line_end + 1] == 0x00
                } else {
                    data[line_end] == 0x00 && data[line_end + 1] == 0x0A
                };
                if is_lf {
                    break;
                }
                line_end += 2;
            }
            // Strip trailing UTF-16 '\r'
            if line_end >= line_start + 2 {
                let is_cr = if le {
                    data[line_end - 2] == 0x0D && data[line_end - 1] == 0x00
                } else {
                    data[line_end - 2] == 0x00 && data[line_end - 1] == 0x0D
                };
                if is_cr {
                    line_end -= 2;
                }
            }
            Some(line_start..line_end)
        } else {
            if rem > 0 {
                let mut skipped = 0usize;
                for nl_rel in memchr_iter(b'\n', &data[line_start..]) {
                    skipped += 1;
                    if skipped == rem {
                        line_start += nl_rel + 1;
                        break;
                    }
                }
                if skipped < rem {
                    return None;
                }
            }

            let line_end_with_cr = match memchr::memchr(b'\n', &data[line_start..]) {
                Some(rel) => line_start + rel,
                None => data.len(),
            };
            let line_end = if line_end_with_cr > line_start && data[line_end_with_cr - 1] == b'\r' {
                line_end_with_cr - 1
            } else {
                line_end_with_cr
            };
            Some(line_start..line_end)
        }
    }

    /// Maps an arbitrary byte offset in `data` to its 0-based line index.
    pub fn byte_offset_to_line(&self, data: &[u8], byte_offset: usize) -> usize {
        let clamped = byte_offset.min(data.len());
        if clamped <= self.bom_len || self.checkpoints.is_empty() {
            return 0;
        }
        let target = clamped as u64;
        // Binary search last checkpoint <= target.
        let cp_idx = match self.checkpoints.binary_search(&target) {
            Ok(exact) => exact,
            Err(insert_pos) => insert_pos.saturating_sub(1),
        };
        let cp_start = self.checkpoints[cp_idx] as usize;
        let base_line = cp_idx * CHECKPOINT_STRIDE;
        if clamped <= cp_start {
            return base_line;
        }

        let extra = if self.encoding.is_utf16() {
            let le = self.encoding == TextEncoding::Utf16Le;
            let (pairs, _) = data[cp_start..clamped].as_chunks::<2>();
            pairs
                .iter()
                .filter(|pair| {
                    if le {
                        pair[0] == 0x0A && pair[1] == 0x00
                    } else {
                        pair[0] == 0x00 && pair[1] == 0x0A
                    }
                })
                .count()
        } else {
            memchr_iter(b'\n', &data[cp_start..clamped]).count()
        };

        (base_line + extra).min(self.total_lines.saturating_sub(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::encoding::decode_line;

    #[test]
    fn empty_and_single_line_files() {
        let empty = SparseLineIndex::build_full(b"", TextEncoding::Utf8);
        assert_eq!(empty.total_lines(), 1);
        assert_eq!(empty.line_byte_range(b"", 0), Some(0..0));
        assert_eq!(empty.line_byte_range(b"", 1), None);

        let one = b"hello world";
        let idx = SparseLineIndex::build_full(one, TextEncoding::Utf8);
        assert_eq!(idx.total_lines(), 1);
        assert_eq!(idx.line_byte_range(one, 0), Some(0..11));
    }

    #[test]
    fn crlf_and_trailing_newline_handling() {
        let data = b"line1\r\nline2\nline3\r\n";
        let idx = SparseLineIndex::build_full(data, TextEncoding::Utf8);
        assert_eq!(idx.total_lines(), 3);
        assert_eq!(&data[idx.line_byte_range(data, 0).unwrap()], b"line1");
        assert_eq!(&data[idx.line_byte_range(data, 1).unwrap()], b"line2");
        assert_eq!(&data[idx.line_byte_range(data, 2).unwrap()], b"line3");
        assert_eq!(idx.line_byte_range(data, 3), None);
    }

    #[test]
    fn fifty_thousand_lines_across_checkpoints_and_incremental_chunks() {
        let mut buf = String::new();
        let count = 50_000usize;
        for i in 0..count {
            buf.push_str(&format!("row-{i:06}-payload\n"));
        }
        let bytes = buf.as_bytes();

        let full = SparseLineIndex::build_full(bytes, TextEncoding::Utf8);
        assert_eq!(full.total_lines(), count);
        assert!(full.is_complete());

        // Incremental indexing in odd chunk sizes must match full indexing identically.
        let mut inc = SparseLineIndex::new(bytes.len() as u64, 0, TextEncoding::Utf8);
        let mut pos = 0;
        while pos < bytes.len() {
            pos = (pos + 4093).min(bytes.len());
            inc.advance_to(bytes, pos);
        }
        assert!(inc.is_complete());
        assert_eq!(inc.total_lines(), full.total_lines());
        assert_eq!(inc.checkpoint_count(), full.checkpoint_count());

        // Verify boundary lines around stride=64 and arbitrary spots.
        for line in [0, 1, 63, 64, 65, 127, 128, 129, 10_000, 25_600, 49_999] {
            let range = inc.line_byte_range(bytes, line).unwrap();
            assert_eq!(
                std::str::from_utf8(&bytes[range.clone()]).unwrap(),
                format!("row-{line:06}-payload")
            );
            assert_eq!(inc.byte_offset_to_line(bytes, range.start), line);
            assert_eq!(inc.byte_offset_to_line(bytes, range.start + 5), line);
        }
    }

    #[test]
    fn utf16_le_and_be_line_index_and_decode() {
        let mut le_bytes = vec![0xFF, 0xFE];
        let text = "first line\r\nsecond 中文\nthird 日本語";
        for u in text.encode_utf16() {
            le_bytes.extend_from_slice(&u.to_le_bytes());
        }
        let idx = SparseLineIndex::build_full(&le_bytes, TextEncoding::Utf16Le);
        assert_eq!(idx.total_lines(), 3);
        assert_eq!(
            decode_line(
                &le_bytes[idx.line_byte_range(&le_bytes, 0).unwrap()],
                TextEncoding::Utf16Le
            ),
            "first line"
        );
        assert_eq!(
            decode_line(
                &le_bytes[idx.line_byte_range(&le_bytes, 1).unwrap()],
                TextEncoding::Utf16Le
            ),
            "second 中文"
        );
        assert_eq!(
            decode_line(
                &le_bytes[idx.line_byte_range(&le_bytes, 2).unwrap()],
                TextEncoding::Utf16Le
            ),
            "third 日本語"
        );

        let mut be_bytes = vec![0xFE, 0xFF];
        for u in text.encode_utf16() {
            be_bytes.extend_from_slice(&u.to_be_bytes());
        }
        let idx_be = SparseLineIndex::build_full(&be_bytes, TextEncoding::Utf16Be);
        assert_eq!(idx_be.total_lines(), 3);
        assert_eq!(
            decode_line(
                &be_bytes[idx_be.line_byte_range(&be_bytes, 2).unwrap()],
                TextEncoding::Utf16Be
            ),
            "third 日本語"
        );
    }
}
