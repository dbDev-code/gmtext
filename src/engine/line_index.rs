//! Sparse line offset index for multi-GB text files.
//!
//! Stores one `u64` byte offset every [`CHECKPOINT_STRIDE`] (64) lines, keeping memory
//! under ~12.5 MB for a 100-million-line file while providing sub-microsecond random line access.

use std::ops::Range;

use crate::engine::encoding::{TextEncoding, decode_line, floor_utf8_boundary};

/// Number of lines between consecutive byte-offset checkpoints.
pub const CHECKPOINT_STRIDE: usize = 64;

/// Maximum UTF-8 bytes kept on one virtual line.
///
/// A physical line longer than this is split on a UTF-8 character boundary into
/// additional virtual lines. Every byte of the original line stays readable;
/// the split does not drop or rewrite content.
pub const MAX_DISPLAY_LINE_BYTES: usize = 16 * 1024;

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
    /// Virtual line breaks recorded in this chunk (real newlines and long-line splits).
    pub new_newlines: usize,
    pub ended_with_newline: bool,
    /// Byte offset where the still-open virtual segment starts after this chunk.
    pub segment_start: u64,
    /// Absolute virtual line indexes that continue the previous physical line.
    pub new_continuations: Vec<usize>,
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
    /// Total virtual line breaks seen so far (real newlines and long-line segment cuts).
    newline_count: usize,
    /// Byte offset where the current unfinished virtual segment begins.
    segment_start: u64,
    /// Virtual line indexes (sorted) that continue the previous physical line.
    ///
    /// Empty when every virtual line is its own physical line. A continuation
    /// does not correspond to a newline in the file.
    continuations: Vec<usize>,
}

/// A boundary between two virtual lines.
#[derive(Debug, Clone, Copy)]
enum Boundary {
    /// Real newline. `content_end` excludes the newline bytes and a preceding CR.
    Newline {
        content_end: usize,
        next_start: usize,
    },
    /// Split inside a physical line. The next virtual line starts at `at` and no byte is skipped.
    Segment { at: usize },
}

impl Boundary {
    fn next_start(self) -> usize {
        match self {
            Boundary::Newline { next_start, .. } | Boundary::Segment { at: next_start } => {
                next_start
            }
        }
    }
}

struct RegionScan {
    end_byte: u64,
    new_checkpoints: Vec<u64>,
    new_breaks: usize,
    ended_with_newline: bool,
    segment_start: u64,
    new_continuations: Vec<usize>,
}

struct BreakAcc {
    break_count: usize,
    ended_with_newline: bool,
    checkpoints: Vec<u64>,
    continuations: Vec<usize>,
    file_len: u64,
    base_breaks: usize,
}

impl BreakAcc {
    fn newline(&mut self, next_start: u64) {
        self.break_count += 1;
        self.ended_with_newline = next_start >= self.file_len;
        self.maybe_checkpoint(next_start);
    }

    fn segment(&mut self, at: u64) {
        self.break_count += 1;
        self.ended_with_newline = false;
        self.continuations.push(self.break_count);
        self.maybe_checkpoint(at);
    }

    fn maybe_checkpoint(&mut self, next_start: u64) {
        if self.break_count.is_multiple_of(CHECKPOINT_STRIDE) && next_start < self.file_len {
            self.checkpoints.push(next_start);
        }
    }

    fn into_region(self, end_byte: u64, segment_start: u64) -> RegionScan {
        RegionScan {
            end_byte,
            new_checkpoints: self.checkpoints,
            new_breaks: self.break_count - self.base_breaks,
            ended_with_newline: self.ended_with_newline,
            segment_start,
            new_continuations: self.continuations,
        }
    }
}

fn scan_region(
    data: &[u8],
    start: usize,
    target: usize,
    segment_start: usize,
    base_breaks: usize,
    encoding: TextEncoding,
    bom_len: usize,
) -> RegionScan {
    let target = target.min(data.len());
    let mut acc = BreakAcc {
        break_count: base_breaks,
        ended_with_newline: false,
        checkpoints: Vec::new(),
        continuations: Vec::new(),
        file_len: data.len() as u64,
        base_breaks,
    };
    if start >= target {
        return acc.into_region(target as u64, segment_start as u64);
    }

    if encoding.is_utf16() {
        let mut aligned = start;
        let rel = aligned.saturating_sub(bom_len);
        if !rel.is_multiple_of(2) && aligned > bom_len {
            aligned -= 1;
        }
        let end_aligned = bom_len + ((target.saturating_sub(bom_len)) / 2) * 2;
        if end_aligned <= aligned {
            return acc.into_region(start as u64, segment_start as u64);
        }
        let mut seg = segment_start.min(aligned);
        let mut guard = 0usize;
        while seg < end_aligned && guard <= data.len() {
            guard += 1;
            match next_boundary(data, seg, encoding, end_aligned) {
                Some(Boundary::Newline { next_start, .. }) => {
                    if next_start <= seg {
                        break;
                    }
                    acc.newline(next_start as u64);
                    seg = next_start;
                }
                Some(Boundary::Segment { at }) => {
                    if at <= seg {
                        break;
                    }
                    acc.segment(at as u64);
                    seg = at;
                }
                None => break,
            }
        }
        return acc.into_region(end_aligned as u64, seg as u64);
    }

    let mut seg = segment_start;
    let mut cursor = start;
    while cursor < target {
        if let Some(rel) = memchr::memchr(b'\n', &data[cursor..target]) {
            let nl = cursor + rel;
            while let Some(split) = segment_split_at_or_before(data, seg, nl, encoding) {
                acc.segment(split as u64);
                seg = split;
            }
            let next = nl + 1;
            acc.newline(next as u64);
            seg = next;
            cursor = next;
        } else {
            while let Some(split) = segment_split_at_or_before(data, seg, target, encoding) {
                acc.segment(split as u64);
                seg = split;
            }
            cursor = target;
        }
    }
    acc.into_region(target as u64, seg as u64)
}

/// Next virtual-line boundary at `seg`, looking no farther than `horizon`.
fn next_boundary(
    data: &[u8],
    seg: usize,
    encoding: TextEncoding,
    horizon: usize,
) -> Option<Boundary> {
    if seg >= data.len() || seg >= horizon {
        return None;
    }
    let horizon = horizon.min(data.len());
    if encoding.is_utf16() {
        return next_boundary_utf16(data, seg, horizon, encoding == TextEncoding::Utf16Le);
    }

    let display_cap = seg.saturating_add(MAX_DISPLAY_LINE_BYTES);
    let search_end = display_cap.min(horizon);
    if let Some(rel) = memchr::memchr(b'\n', &data[seg..search_end]) {
        return Some(newline_boundary(data, seg, seg + rel));
    }
    if display_cap < data.len()
        && display_cap <= horizon
        && data.get(display_cap) == Some(&b'\n')
        && is_utf8_boundary(data, display_cap)
    {
        return Some(newline_boundary(data, seg, display_cap));
    }
    segment_split_at_or_before(data, seg, horizon, encoding).map(|at| Boundary::Segment { at })
}

fn newline_boundary(data: &[u8], seg: usize, nl: usize) -> Boundary {
    let content_end = if nl > seg && data[nl - 1] == b'\r' {
        nl - 1
    } else {
        nl
    };
    Boundary::Newline {
        content_end,
        next_start: nl + 1,
    }
}

fn is_utf8_boundary(data: &[u8], idx: usize) -> bool {
    idx >= data.len() || floor_utf8_boundary(data, idx) == idx
}

/// Split point of an overlong virtual segment, if that point is `<= limit` and before EOF.
fn segment_split_at_or_before(
    data: &[u8],
    seg: usize,
    limit: usize,
    encoding: TextEncoding,
) -> Option<usize> {
    if seg >= limit || seg >= data.len() || encoding.is_utf16() {
        return None;
    }
    if encoding.is_utf8_compatible() {
        return utf8_segment_split_at_or_before(data, seg, limit);
    }
    legacy_segment_split_at_or_before(data, seg, limit, encoding)
}

pub(crate) fn utf8_segment_split_at_or_before(
    data: &[u8],
    seg: usize,
    limit: usize,
) -> Option<usize> {
    let cap = seg.saturating_add(MAX_DISPLAY_LINE_BYTES);
    if cap > data.len() {
        return None;
    }
    let split = utf8_split_at(data, seg, cap);
    if split <= seg || split >= data.len() || split > limit {
        return None;
    }
    if data.get(split) == Some(&b'\n') {
        return None;
    }
    Some(split)
}

fn utf8_split_at(data: &[u8], seg: usize, cap: usize) -> usize {
    let mut split = cap.min(data.len());
    if split < data.len() {
        let min = split.saturating_sub(3).max(seg.saturating_add(1));
        while split > min && (data[split] & 0b1100_0000) == 0b1000_0000 {
            split -= 1;
        }
    }
    if split <= seg {
        (seg + 1).min(data.len())
    } else {
        split
    }
}

fn legacy_segment_split_at_or_before(
    data: &[u8],
    seg: usize,
    limit: usize,
    encoding: TextEncoding,
) -> Option<usize> {
    let horizon = limit.min(data.len());
    if horizon <= seg {
        return None;
    }
    let available = horizon - seg;
    // Single-byte legacy encodings expand at most 3× when decoded to UTF-8.
    if available <= MAX_DISPLAY_LINE_BYTES / 3 {
        return None;
    }
    let window = available.min(MAX_DISPLAY_LINE_BYTES.saturating_mul(3));
    let bytes = &data[seg..seg + window];
    let decoded_window = decode_line(bytes, encoding);
    if decoded_window.len() <= MAX_DISPLAY_LINE_BYTES && window == available {
        return None;
    }
    let mut lo = 1usize;
    let mut hi = window;
    let mut best = 1usize;
    while lo <= hi {
        let mid = (lo + hi) / 2;
        if decode_line(&bytes[..mid], encoding).len() <= MAX_DISPLAY_LINE_BYTES {
            best = mid;
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    let split = seg + best;
    if split <= seg || split > horizon || split >= data.len() {
        None
    } else {
        Some(split)
    }
}

fn next_boundary_utf16(data: &[u8], seg: usize, horizon: usize, le: bool) -> Option<Boundary> {
    if seg >= horizon || seg + 1 >= data.len() {
        return None;
    }
    let limit = horizon.min(data.len());
    let mut pos = seg;
    let mut decoded = 0usize;
    while pos + 1 < limit {
        let unit = read_u16(data, pos, le);
        if unit == 0x000A {
            let content_end = if pos >= seg + 2 && read_u16(data, pos - 2, le) == 0x000D {
                pos - 2
            } else {
                pos
            };
            return Some(Boundary::Newline {
                content_end,
                next_start: pos + 2,
            });
        }
        let Some((advance, utf8_len)) = peek_utf16_char(data, pos, le, limit) else {
            break;
        };
        if decoded > 0 && decoded + utf8_len > MAX_DISPLAY_LINE_BYTES {
            return Some(Boundary::Segment { at: pos });
        }
        decoded += utf8_len;
        pos += advance;
    }
    None
}

fn read_u16(data: &[u8], pos: usize, le: bool) -> u16 {
    let raw = [data[pos], data[pos + 1]];
    if le {
        u16::from_le_bytes(raw)
    } else {
        u16::from_be_bytes(raw)
    }
}

/// `(raw_advance, utf8_len)` for the code point starting at `pos`, or `None` if it
/// does not fit before `limit`.
fn peek_utf16_char(data: &[u8], pos: usize, le: bool, limit: usize) -> Option<(usize, usize)> {
    if pos + 2 > limit || pos + 1 >= data.len() {
        return None;
    }
    let unit = read_u16(data, pos, le);
    if (0xD800..=0xDBFF).contains(&unit) {
        if pos + 4 > limit || pos + 3 >= data.len() {
            return None;
        }
        let low = read_u16(data, pos + 2, le);
        if (0xDC00..=0xDFFF).contains(&low) {
            return Some((4, 4));
        }
        return Some((2, 3));
    }
    if (0xDC00..=0xDFFF).contains(&unit) {
        return Some((2, 3));
    }
    let utf8_len = match unit {
        0x0000..=0x007F => 1,
        0x0080..=0x07FF => 2,
        _ => 3,
    };
    Some((2, utf8_len))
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
            segment_start: start.min(file_size),
            continuations: Vec::new(),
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
    ) -> Option<(usize, usize, usize, usize, TextEncoding, u64)> {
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
            self.segment_start,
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
        segment_start: u64,
    ) -> ChunkScanResult {
        let region = scan_region(
            data,
            start_byte,
            target_byte,
            segment_start as usize,
            base_newline_count,
            encoding,
            bom_len,
        );
        ChunkScanResult {
            expected_start_byte: start_byte as u64,
            end_byte: region.end_byte,
            encoding,
            new_checkpoints: region.new_checkpoints,
            new_newlines: region.new_breaks,
            ended_with_newline: region.ended_with_newline,
            segment_start: region.segment_start,
            new_continuations: region.new_continuations,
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
        self.merge_progress(
            data,
            RegionScan {
                end_byte: chunk.end_byte,
                new_checkpoints: chunk.new_checkpoints,
                new_breaks: chunk.new_newlines,
                ended_with_newline: chunk.ended_with_newline,
                segment_start: chunk.segment_start,
                new_continuations: chunk.new_continuations,
            },
        );
        true
    }

    /// Advances the index up to `target_byte` (clamped to `data.len()`).
    pub fn advance_to(&mut self, data: &[u8], target_byte: usize) {
        if self.is_complete {
            return;
        }
        let target = target_byte.min(data.len());
        let start = self.indexed_bytes as usize;
        if start >= target {
            if target >= data.len() {
                self.finalize(data);
            }
            return;
        }
        let region = scan_region(
            data,
            start,
            target,
            self.segment_start as usize,
            self.newline_count,
            self.encoding,
            self.bom_len,
        );
        if region.end_byte as usize <= start {
            if target >= data.len() {
                self.finalize(data);
            }
            return;
        }
        self.merge_progress(data, region);
    }

    fn merge_progress(&mut self, data: &[u8], region: RegionScan) {
        if region.new_breaks > 0 {
            self.ended_with_newline = region.ended_with_newline;
        }
        self.newline_count += region.new_breaks;
        self.checkpoints.extend(region.new_checkpoints);
        self.continuations.extend(region.new_continuations);
        self.segment_start = region.segment_start;
        self.indexed_bytes = region.end_byte.max(self.indexed_bytes);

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
            + self.continuations.capacity() * std::mem::size_of::<usize>()
    }

    /// Physical newline index for a virtual line. Equal to `virtual_line` when
    /// the file has no overlong line.
    pub fn physical_line(&self, virtual_line: usize) -> usize {
        if self.continuations.is_empty() {
            return virtual_line;
        }
        let extras = self.continuations.partition_point(|&c| c <= virtual_line);
        virtual_line.saturating_sub(extras)
    }

    /// First virtual line that belongs to the 0-based physical line `physical`.
    pub fn first_virtual_line(&self, physical: usize) -> usize {
        let last = self.total_lines.saturating_sub(1);
        if self.continuations.is_empty() {
            return physical.min(last);
        }
        let mut lo = 0usize;
        let mut hi = last;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.physical_line(mid) < physical {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    /// `true` when virtual line `line_idx + 1` continues the same physical line.
    pub fn continues_to_next(&self, line_idx: usize) -> bool {
        self.continuations.binary_search(&(line_idx + 1)).is_ok()
    }

    /// Returns the number of checkpoints currently stored.
    #[inline]
    pub fn checkpoint_count(&self) -> usize {
        self.checkpoints.len()
    }

    /// Returns the exact `[start, end)` byte range (excluding a trailing newline)
    /// for 0-based virtual `line_idx` within `data`.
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
        for _ in 0..rem {
            let boundary = next_boundary(data, line_start, self.encoding, data.len())?;
            let next = boundary.next_start();
            if next <= line_start {
                return None;
            }
            line_start = next;
        }
        let end = match next_boundary(data, line_start, self.encoding, data.len()) {
            Some(Boundary::Newline { content_end, .. }) => content_end,
            Some(Boundary::Segment { at }) => at,
            None => strip_trailing_break(data, line_start, self.encoding),
        };
        Some(line_start..end)
    }

    /// Maps an arbitrary byte offset in `data` to its 0-based virtual line index.
    pub fn byte_offset_to_line(&self, data: &[u8], byte_offset: usize) -> usize {
        let clamped = byte_offset.min(data.len());
        if clamped <= self.bom_len || self.checkpoints.is_empty() {
            return 0;
        }
        let target = clamped as u64;
        let cp_idx = match self.checkpoints.binary_search(&target) {
            Ok(exact) => exact,
            Err(insert_pos) => insert_pos.saturating_sub(1),
        };
        let mut seg = self.checkpoints[cp_idx] as usize;
        let mut line = cp_idx * CHECKPOINT_STRIDE;
        if clamped <= seg {
            return line.min(self.total_lines.saturating_sub(1));
        }
        let mut guard = 0usize;
        while seg < clamped && guard <= CHECKPOINT_STRIDE {
            guard += 1;
            match next_boundary(data, seg, self.encoding, data.len()) {
                Some(boundary) if boundary.next_start() <= clamped => {
                    let next = boundary.next_start();
                    if next <= seg {
                        break;
                    }
                    line += 1;
                    seg = next;
                }
                _ => break,
            }
        }
        line.min(self.total_lines.saturating_sub(1))
    }
}

fn strip_trailing_break(data: &[u8], seg: usize, encoding: TextEncoding) -> usize {
    if encoding.is_utf16() {
        let le = encoding == TextEncoding::Utf16Le;
        if data.len() >= seg + 2 {
            let pos = data.len() - (data.len() - seg) % 2;
            if pos >= seg + 2 && read_u16(data, pos - 2, le) == 0x000D {
                return pos - 2;
            }
        }
        return data.len();
    }
    if data.len() > seg && data[data.len() - 1] == b'\r' {
        data.len() - 1
    } else {
        data.len()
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

    #[test]
    fn long_line_segments_match_across_chunk_sizes_and_round_trip() {
        let mut buf = String::from("short\n");
        let long = "中".repeat(20_000);
        buf.push_str(&long);
        buf.push('\n');
        buf.push_str("after\n");
        let bytes = buf.as_bytes();

        let full = SparseLineIndex::build_full(bytes, TextEncoding::Utf8);
        let mut inc = SparseLineIndex::new(bytes.len() as u64, 0, TextEncoding::Utf8);
        let mut pos = 0usize;
        while pos < bytes.len() {
            pos = (pos + 4093).min(bytes.len());
            inc.advance_to(bytes, pos);
        }
        assert!(inc.is_complete());
        assert_eq!(inc.total_lines(), full.total_lines());
        assert!(full.total_lines() > 3);

        let mut joined = Vec::new();
        let mut saw_continuation = false;
        for line in 0..full.total_lines() {
            let full_range = full.line_byte_range(bytes, line).unwrap();
            let inc_range = inc.line_byte_range(bytes, line).unwrap();
            assert_eq!(full_range, inc_range);
            assert!(full_range.len() <= MAX_DISPLAY_LINE_BYTES);
            let text = std::str::from_utf8(&bytes[full_range.clone()]).unwrap();
            assert!(text.is_char_boundary(text.len()));
            if full.physical_line(line) == 1 {
                joined.extend_from_slice(&bytes[full_range.clone()]);
            }
            if full.continues_to_next(line) {
                saw_continuation = true;
            }
            assert_eq!(full.byte_offset_to_line(bytes, full_range.start), line);
        }
        assert!(saw_continuation);
        assert_eq!(joined, long.as_bytes());
        assert_eq!(full.physical_line(0), 0);
        assert_eq!(
            std::str::from_utf8(&bytes[full.line_byte_range(bytes, 0).unwrap()]).unwrap(),
            "short"
        );
        let last = full.total_lines() - 1;
        assert_eq!(
            std::str::from_utf8(&bytes[full.line_byte_range(bytes, last).unwrap()]).unwrap(),
            "after"
        );
        assert_eq!(full.physical_line(last), 2);
    }
}
