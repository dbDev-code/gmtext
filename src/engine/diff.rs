//! Pure-Rust line diff engine for "compare with saved" and standalone diff tabs.
//!
//! Normalizes line endings, computes a Myer's line diff through [`similar`],
//! pairs replaced lines for side-by-side rendering, and adds word/character
//! inline emphasis for CJK and Latin text.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use similar::{DiffOp, TextDiff};

use crate::engine::buffer::{is_cjk, normalize_to_lf};

/// Maximum size of either side of a diff.
pub const MAX_DIFF_BYTES: usize = 10 * 1024 * 1024;
/// Skip expensive token-level inline diffs for single lines above this byte length.
pub const MAX_INLINE_DIFF_BYTES: usize = 2048;

/// One line in one side of the rendered diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Equal,
    Delete,
    Insert,
    /// Empty alignment slot in side-by-side mode.
    EmptyPadding,
}

/// An inline changed range inside a line, in display-line byte offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffHighlight {
    pub byte_range: Range<usize>,
    /// `true` for word/character-level emphasis; reserved for future levels.
    pub emphasized: bool,
}

/// One displayed line of one side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    /// 1-based line number; `None` for [`DiffLineKind::EmptyPadding`].
    pub line_no: Option<usize>,
    pub kind: DiffLineKind,
    pub text: Arc<str>,
    pub highlights: Vec<DiffHighlight>,
}

impl DiffLine {
    fn padding() -> Self {
        Self {
            line_no: None,
            kind: DiffLineKind::EmptyPadding,
            text: Arc::from(""),
            highlights: Vec::new(),
        }
    }
}

/// One aligned row shown by the side-by-side view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideBySideRow {
    pub left: DiffLine,
    pub right: DiffLine,
    pub hunk_index: Option<usize>,
}

/// One row shown by the unified view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnifiedRow {
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub kind: DiffLineKind,
    pub text: Arc<str>,
    pub highlights: Vec<DiffHighlight>,
    pub hunk_index: Option<usize>,
}

/// Metadata for one contiguous changed block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffHunk {
    pub index: usize,
    /// 0-based line range in the old text.
    pub old_range: Range<usize>,
    /// 0-based line range in the new text.
    pub new_range: Range<usize>,
    pub first_side_row: usize,
    pub first_unified_row: usize,
    pub added: usize,
    pub deleted: usize,
}

/// Rendered diff plus hunk metadata.
#[derive(Debug, Clone, Default)]
pub struct DiffResult {
    pub side_by_side: Vec<SideBySideRow>,
    pub unified: Vec<UnifiedRow>,
    pub hunks: Vec<DiffHunk>,
    pub total_added: usize,
    pub total_deleted: usize,
    pub identical: bool,
    pub max_side_line_chars: usize,
    pub max_unified_line_chars: usize,
}

type InlineHighlights = (Option<Vec<DiffHighlight>>, Option<Vec<DiffHighlight>>);

/// Errors returned before allocation-heavy work starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffError {
    TooLarge { old_bytes: usize, new_bytes: usize },
}

impl fmt::Display for DiffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DiffError::TooLarge {
                old_bytes,
                new_bytes,
            } => write!(
                f,
                "diff input is too large ({old_bytes} + {new_bytes} bytes, limit {MAX_DIFF_BYTES})"
            ),
        }
    }
}

impl std::error::Error for DiffError {}

/// Computes aligned side-by-side, unified, and hunk data for two texts.
pub fn compute_diff(old_text: &str, new_text: &str) -> Result<DiffResult, DiffError> {
    if old_text.len() > MAX_DIFF_BYTES || new_text.len() > MAX_DIFF_BYTES {
        return Err(DiffError::TooLarge {
            old_bytes: old_text.len(),
            new_bytes: new_text.len(),
        });
    }

    let old = normalize_to_lf(old_text);
    let new = normalize_to_lf(new_text);
    let diff = TextDiff::from_lines(old.as_str(), new.as_str());
    let old_slices = diff.old_slices();
    let new_slices = diff.new_slices();

    let mut result = DiffResult {
        identical: old == new,
        ..DiffResult::default()
    };

    for op in diff.ops() {
        match *op {
            DiffOp::Equal {
                old_index,
                new_index,
                len,
            } => {
                for offset in 0..len {
                    let old_idx = old_index + offset;
                    let new_idx = new_index + offset;
                    let display = line_display_text(old_slices[old_idx]);
                    let width = display_columns(display);
                    result.max_side_line_chars = result.max_side_line_chars.max(width);
                    result.max_unified_line_chars = result.max_unified_line_chars.max(width);
                    let text: Arc<str> = Arc::from(display);
                    result.side_by_side.push(SideBySideRow {
                        left: DiffLine {
                            line_no: Some(old_idx + 1),
                            kind: DiffLineKind::Equal,
                            text: Arc::clone(&text),
                            highlights: Vec::new(),
                        },
                        right: DiffLine {
                            line_no: Some(new_idx + 1),
                            kind: DiffLineKind::Equal,
                            text: Arc::clone(&text),
                            highlights: Vec::new(),
                        },
                        hunk_index: None,
                    });
                    result.unified.push(UnifiedRow {
                        old_line: Some(old_idx + 1),
                        new_line: Some(new_idx + 1),
                        kind: DiffLineKind::Equal,
                        text,
                        highlights: Vec::new(),
                        hunk_index: None,
                    });
                }
            }
            DiffOp::Delete {
                old_index, old_len, ..
            } => {
                let hunk_index = result.hunks.len();
                let first_side_row = result.side_by_side.len();
                let first_unified_row = result.unified.len();
                let old_range = old_index..old_index + old_len;
                let new_range = op.new_range();

                for offset in 0..old_len {
                    let old_idx = old_index + offset;
                    let display = line_display_text(old_slices[old_idx]);
                    let width = display_columns(display);
                    result.max_side_line_chars = result.max_side_line_chars.max(width);
                    result.max_unified_line_chars = result.max_unified_line_chars.max(width);
                    let text: Arc<str> = Arc::from(display);
                    result.side_by_side.push(SideBySideRow {
                        left: DiffLine {
                            line_no: Some(old_idx + 1),
                            kind: DiffLineKind::Delete,
                            text: Arc::clone(&text),
                            highlights: Vec::new(),
                        },
                        right: DiffLine::padding(),
                        hunk_index: Some(hunk_index),
                    });
                    result.unified.push(UnifiedRow {
                        old_line: Some(old_idx + 1),
                        new_line: None,
                        kind: DiffLineKind::Delete,
                        text,
                        highlights: Vec::new(),
                        hunk_index: Some(hunk_index),
                    });
                }

                result.hunks.push(DiffHunk {
                    index: hunk_index,
                    old_range,
                    new_range,
                    first_side_row,
                    first_unified_row,
                    added: 0,
                    deleted: old_len,
                });
                result.total_deleted += old_len;
            }
            DiffOp::Insert {
                old_index,
                new_index,
                new_len,
            } => {
                let hunk_index = result.hunks.len();
                let first_side_row = result.side_by_side.len();
                let first_unified_row = result.unified.len();
                let old_range = old_index..old_index;
                let new_range = new_index..new_index + new_len;

                for offset in 0..new_len {
                    let new_idx = new_index + offset;
                    let display = line_display_text(new_slices[new_idx]);
                    let width = display_columns(display);
                    result.max_side_line_chars = result.max_side_line_chars.max(width);
                    result.max_unified_line_chars = result.max_unified_line_chars.max(width);
                    let text: Arc<str> = Arc::from(display);
                    result.side_by_side.push(SideBySideRow {
                        left: DiffLine::padding(),
                        right: DiffLine {
                            line_no: Some(new_idx + 1),
                            kind: DiffLineKind::Insert,
                            text: Arc::clone(&text),
                            highlights: Vec::new(),
                        },
                        hunk_index: Some(hunk_index),
                    });
                    result.unified.push(UnifiedRow {
                        old_line: None,
                        new_line: Some(new_idx + 1),
                        kind: DiffLineKind::Insert,
                        text,
                        highlights: Vec::new(),
                        hunk_index: Some(hunk_index),
                    });
                }

                result.hunks.push(DiffHunk {
                    index: hunk_index,
                    old_range,
                    new_range,
                    first_side_row,
                    first_unified_row,
                    added: new_len,
                    deleted: 0,
                });
                result.total_added += new_len;
            }
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                let hunk_index = result.hunks.len();
                let first_side_row = result.side_by_side.len();
                let first_unified_row = result.unified.len();
                let old_range = old_index..old_index + old_len;
                let new_range = new_index..new_index + new_len;
                let paired = old_len.min(new_len);

                let old_shared: Vec<Arc<str>> = (0..old_len)
                    .map(|offset| {
                        let display = line_display_text(old_slices[old_index + offset]);
                        let width = display_columns(display);
                        result.max_side_line_chars = result.max_side_line_chars.max(width);
                        result.max_unified_line_chars = result.max_unified_line_chars.max(width);
                        Arc::from(display)
                    })
                    .collect();
                let new_shared: Vec<Arc<str>> = (0..new_len)
                    .map(|offset| {
                        let display = line_display_text(new_slices[new_index + offset]);
                        let width = display_columns(display);
                        result.max_side_line_chars = result.max_side_line_chars.max(width);
                        result.max_unified_line_chars = result.max_unified_line_chars.max(width);
                        Arc::from(display)
                    })
                    .collect();

                let mut inline: Vec<InlineHighlights> = Vec::with_capacity(paired);
                for offset in 0..paired {
                    inline.push(inline_highlights(&old_shared[offset], &new_shared[offset]));
                }

                for (offset, (old_highlights, new_highlights)) in inline.iter().enumerate() {
                    let old_idx = old_index + offset;
                    let new_idx = new_index + offset;
                    result.side_by_side.push(SideBySideRow {
                        left: DiffLine {
                            line_no: Some(old_idx + 1),
                            kind: DiffLineKind::Delete,
                            text: Arc::clone(&old_shared[offset]),
                            highlights: old_highlights.clone().unwrap_or_default(),
                        },
                        right: DiffLine {
                            line_no: Some(new_idx + 1),
                            kind: DiffLineKind::Insert,
                            text: Arc::clone(&new_shared[offset]),
                            highlights: new_highlights.clone().unwrap_or_default(),
                        },
                        hunk_index: Some(hunk_index),
                    });
                }

                for (offset, text) in old_shared.iter().enumerate().skip(paired) {
                    let old_idx = old_index + offset;
                    result.side_by_side.push(SideBySideRow {
                        left: DiffLine {
                            line_no: Some(old_idx + 1),
                            kind: DiffLineKind::Delete,
                            text: Arc::clone(text),
                            highlights: Vec::new(),
                        },
                        right: DiffLine::padding(),
                        hunk_index: Some(hunk_index),
                    });
                }
                for (offset, text) in new_shared.iter().enumerate().skip(paired) {
                    let new_idx = new_index + offset;
                    result.side_by_side.push(SideBySideRow {
                        left: DiffLine::padding(),
                        right: DiffLine {
                            line_no: Some(new_idx + 1),
                            kind: DiffLineKind::Insert,
                            text: Arc::clone(text),
                            highlights: Vec::new(),
                        },
                        hunk_index: Some(hunk_index),
                    });
                }

                // Unified shows the whole old block, then the whole new block.
                for (offset, text) in old_shared.into_iter().enumerate() {
                    let old_idx = old_index + offset;
                    let highlights = inline
                        .get(offset)
                        .and_then(|(old, _)| old.clone())
                        .unwrap_or_default();
                    result.unified.push(UnifiedRow {
                        old_line: Some(old_idx + 1),
                        new_line: None,
                        kind: DiffLineKind::Delete,
                        text,
                        highlights,
                        hunk_index: Some(hunk_index),
                    });
                }
                for (offset, text) in new_shared.into_iter().enumerate() {
                    let new_idx = new_index + offset;
                    let highlights = inline
                        .get(offset)
                        .and_then(|(_, new)| new.clone())
                        .unwrap_or_default();
                    result.unified.push(UnifiedRow {
                        old_line: None,
                        new_line: Some(new_idx + 1),
                        kind: DiffLineKind::Insert,
                        text,
                        highlights,
                        hunk_index: Some(hunk_index),
                    });
                }

                result.hunks.push(DiffHunk {
                    index: hunk_index,
                    old_range,
                    new_range,
                    first_side_row,
                    first_unified_row,
                    added: new_len,
                    deleted: old_len,
                });
                result.total_added += new_len;
                result.total_deleted += old_len;
            }
        }
    }

    Ok(result)
}

/// Restores one hunk from `old_text` into `new_text`.
///
/// The returned text uses LF line endings, matching the editor buffer. The
/// caller writes it through an undo-preserving editor path.
pub fn revert_hunk(old_text: &str, new_text: &str, hunk: &DiffHunk) -> String {
    let old = normalize_to_lf(old_text);
    let new = normalize_to_lf(new_text);
    let old_lines: Vec<&str> = split_line_slices(&old);
    let new_lines: Vec<&str> = split_line_slices(&new);

    let old_start = hunk.old_range.start.min(old_lines.len());
    let old_end = hunk.old_range.end.min(old_lines.len());
    let new_start = hunk.new_range.start.min(new_lines.len());
    let new_end = hunk.new_range.end.min(new_lines.len());

    let mut out = String::with_capacity(new.len() + (old_end - old_start) * 8);
    for line in &new_lines[..new_start] {
        out.push_str(line);
    }
    for line in &old_lines[old_start..old_end] {
        out.push_str(line);
    }
    for line in &new_lines[new_end..] {
        out.push_str(line);
    }
    out
}

fn split_line_slices(text: &str) -> Vec<&str> {
    if text.is_empty() {
        Vec::new()
    } else {
        text.split_inclusive('\n').collect()
    }
}

fn line_display_text(line: &str) -> &str {
    line.strip_suffix('\n').unwrap_or(line)
}

fn display_columns(line: &str) -> usize {
    line.chars().map(|ch| if is_cjk(ch) { 2 } else { 1 }).sum()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TokenClass {
    Word,
    Whitespace,
    Cjk,
    Punctuation,
}

fn classify(ch: char) -> TokenClass {
    if is_cjk(ch) {
        TokenClass::Cjk
    } else if ch.is_whitespace() {
        TokenClass::Whitespace
    } else if ch.is_alphanumeric() || ch == '_' {
        TokenClass::Word
    } else {
        TokenClass::Punctuation
    }
}

/// Splits a line into diff tokens. CJK characters are single tokens; Latin
/// words and whitespace runs stay grouped.
fn tokenize_line(text: &str) -> (Vec<&str>, Vec<Range<usize>>) {
    let mut tokens = Vec::new();
    let mut ranges = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut start = 0usize;
    let mut class: Option<TokenClass> = None;

    for (idx, ch) in chars {
        let current = classify(ch);
        match class {
            None => {
                start = idx;
                class = Some(current);
            }
            Some(prev)
                if prev == current
                    && matches!(current, TokenClass::Word | TokenClass::Whitespace) => {}
            Some(_) => {
                tokens.push(&text[start..idx]);
                ranges.push(start..idx);
                start = idx;
                class = Some(current);
            }
        }
    }
    if start < text.len() {
        tokens.push(&text[start..]);
        ranges.push(start..text.len());
    }
    (tokens, ranges)
}

/// Computes word/character emphasis for a paired delete/insert line.
fn inline_highlights(
    old_line: &str,
    new_line: &str,
) -> (Option<Vec<DiffHighlight>>, Option<Vec<DiffHighlight>>) {
    if old_line == new_line
        || old_line.len() > MAX_INLINE_DIFF_BYTES
        || new_line.len() > MAX_INLINE_DIFF_BYTES
    {
        return (None, None);
    }
    let (old_tokens, old_ranges) = tokenize_line(old_line);
    let (new_tokens, new_ranges) = tokenize_line(new_line);
    if old_tokens.is_empty() && new_tokens.is_empty() {
        return (None, None);
    }

    let diff = TextDiff::from_slices(&old_tokens, &new_tokens);
    let mut old_highlights = Vec::new();
    let mut new_highlights = Vec::new();

    for op in diff.ops() {
        match *op {
            DiffOp::Equal { .. } => {}
            DiffOp::Delete {
                old_index, old_len, ..
            }
            | DiffOp::Replace {
                old_index, old_len, ..
            } => {
                add_token_range(
                    &mut old_highlights,
                    &old_tokens,
                    &old_ranges,
                    old_index,
                    old_len,
                );
            }
            DiffOp::Insert { .. } => {}
        }
        match *op {
            DiffOp::Equal { .. } => {}
            DiffOp::Insert {
                new_index, new_len, ..
            }
            | DiffOp::Replace {
                new_index, new_len, ..
            } => {
                add_token_range(
                    &mut new_highlights,
                    &new_tokens,
                    &new_ranges,
                    new_index,
                    new_len,
                );
            }
            DiffOp::Delete { .. } => {}
        }
    }

    (
        (!old_highlights.is_empty()).then_some(old_highlights),
        (!new_highlights.is_empty()).then_some(new_highlights),
    )
}

fn add_token_range(
    highlights: &mut Vec<DiffHighlight>,
    tokens: &[&str],
    ranges: &[Range<usize>],
    index: usize,
    len: usize,
) {
    if len == 0 || index >= tokens.len() || index >= ranges.len() {
        return;
    }
    let end = (index + len).min(tokens.len()).min(ranges.len());
    if end <= index {
        return;
    }
    if tokens[index..end]
        .iter()
        .all(|token| token.trim().is_empty())
    {
        return;
    }
    let start_byte = ranges[index].start;
    let end_byte = ranges[end - 1].end;
    push_highlight(highlights, start_byte..end_byte);
}

fn push_highlight(highlights: &mut Vec<DiffHighlight>, range: Range<usize>) {
    if range.start >= range.end {
        return;
    }
    if let Some(last) = highlights.last_mut()
        && last.byte_range.end == range.start
    {
        last.byte_range.end = range.end;
        return;
    }
    highlights.push(DiffHighlight {
        byte_range: range,
        emphasized: true,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_text_has_context_rows_and_no_hunks() {
        let diff = compute_diff("a\nb\n", "a\nb\n").unwrap();
        assert!(diff.identical);
        assert!(diff.hunks.is_empty());
        assert_eq!(diff.side_by_side.len(), 2);
        assert_eq!(diff.unified.len(), 2);
        assert!(diff.side_by_side.iter().all(|row| row.hunk_index.is_none()));
        assert_eq!(diff.total_added, 0);
        assert_eq!(diff.total_deleted, 0);
    }

    #[test]
    fn replaced_line_is_paired_and_inline_highlighted() {
        let diff = compute_diff("alpha\nbeta 42\ngamma\n", "alpha\nbeta 43\ngamma\n").unwrap();
        assert!(!diff.identical);
        assert_eq!(diff.hunks.len(), 1);
        assert_eq!(diff.total_added, 1);
        assert_eq!(diff.total_deleted, 1);

        let row = &diff.side_by_side[1];
        assert_eq!(row.left.kind, DiffLineKind::Delete);
        assert_eq!(row.right.kind, DiffLineKind::Insert);
        assert_eq!(row.left.text.as_ref(), "beta 42");
        assert_eq!(row.right.text.as_ref(), "beta 43");
        assert_eq!(row.hunk_index, Some(0));
        assert!(!row.left.highlights.is_empty());
        assert!(!row.right.highlights.is_empty());
        assert!(row.left.highlights.iter().all(|h| h.emphasized));

        // Unified emits the delete block, then the insert block.
        assert_eq!(diff.unified[1].kind, DiffLineKind::Delete);
        assert_eq!(diff.unified[2].kind, DiffLineKind::Insert);
    }

    #[test]
    fn cjk_replacement_highlights_changed_characters() {
        let diff = compute_diff("你好世界", "你好朋友").unwrap();
        let row = &diff.side_by_side[0];
        let old_text = &row.left.text;
        let new_text = &row.right.text;
        for highlight in &row.left.highlights {
            assert!(!old_text[highlight.byte_range.clone()].is_empty());
        }
        for highlight in &row.right.highlights {
            assert!(!new_text[highlight.byte_range.clone()].is_empty());
        }
    }

    #[test]
    fn insertion_and_deletion_get_alignment_padding() {
        let inserted = compute_diff("a\nb\n", "a\nx\nb\n").unwrap();
        assert_eq!(inserted.hunks.len(), 1);
        let padded = inserted
            .side_by_side
            .iter()
            .find(|row| row.left.kind == DiffLineKind::EmptyPadding)
            .expect("insertion should pad the left side");
        assert_eq!(padded.right.kind, DiffLineKind::Insert);
        assert_eq!(padded.right.text.as_ref(), "x");

        let deleted = compute_diff("a\nx\nb\n", "a\nb\n").unwrap();
        assert_eq!(deleted.hunks.len(), 1);
        let padded = deleted
            .side_by_side
            .iter()
            .find(|row| row.right.kind == DiffLineKind::EmptyPadding)
            .expect("deletion should pad the right side");
        assert_eq!(padded.left.kind, DiffLineKind::Delete);
        assert_eq!(padded.left.text.as_ref(), "x");
    }

    #[test]
    fn revert_hunk_restores_only_the_selected_block() {
        let old = "a\nb\nc\nd\ne\n";
        let new = "a\nB\nc\nD\ne\n";
        let diff = compute_diff(old, new).unwrap();
        assert_eq!(diff.hunks.len(), 2);

        let restored_first = revert_hunk(old, new, &diff.hunks[0]);
        assert_eq!(restored_first, "a\nb\nc\nD\ne\n");

        let restored_second = revert_hunk(old, new, &diff.hunks[1]);
        assert_eq!(restored_second, "a\nB\nc\nd\ne\n");
    }

    #[test]
    fn revert_hunk_handles_pure_insertion_and_deletion() {
        let old = "a\nc\n";
        let new = "a\nb\nc\n";
        let diff = compute_diff(old, new).unwrap();
        assert_eq!(revert_hunk(old, new, &diff.hunks[0]), old);

        let diff = compute_diff(new, old).unwrap();
        assert_eq!(revert_hunk(new, old, &diff.hunks[0]), new);
    }

    #[test]
    fn revert_preserves_missing_trailing_newline() {
        let old = "a\nb";
        let new = "a\nc";
        let diff = compute_diff(old, new).unwrap();
        assert_eq!(revert_hunk(old, new, &diff.hunks[0]), old);
    }

    #[test]
    fn crlf_input_is_compared_by_line_content() {
        let diff = compute_diff("a\r\nb\r\n", "a\nb\n").unwrap();
        assert!(diff.identical);
    }

    #[test]
    fn oversized_input_is_rejected_without_allocating_the_diff() {
        let huge = "x".repeat(MAX_DIFF_BYTES + 1);
        let err = compute_diff(&huge, "").unwrap_err();
        assert_eq!(
            err,
            DiffError::TooLarge {
                old_bytes: MAX_DIFF_BYTES + 1,
                new_bytes: 0
            }
        );
    }

    #[test]
    fn oversized_single_line_skips_inline_token_diff() {
        let old = format!("{}alpha", "x".repeat(50_000));
        let new = format!("{}omega", "x".repeat(50_000));
        let diff = compute_diff(&old, &new).unwrap();
        assert_eq!(diff.side_by_side.len(), 1);
        assert!(diff.side_by_side[0].left.highlights.is_empty());
        assert!(diff.side_by_side[0].right.highlights.is_empty());
        assert!(Arc::ptr_eq(
            &diff.side_by_side[0].left.text,
            &diff.unified[0].text
        ));
    }
}
