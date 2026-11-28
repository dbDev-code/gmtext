//! Text selection model across virtualized document lines.

use std::ops::Range;

/// Logical cursor/selection endpoint in displayed line coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct TextPosition {
    /// 0-based line index.
    pub line: usize,
    /// UTF-8 byte offset within the displayed line text.
    pub col: usize,
}

impl TextPosition {
    pub const fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

/// Selection range defined by an anchor (mouse down) and head (current pointer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextSelection {
    pub anchor: TextPosition,
    pub head: TextPosition,
}

impl TextSelection {
    pub const fn new(anchor: TextPosition, head: TextPosition) -> Self {
        Self { anchor, head }
    }

    pub const fn collapsed(pos: TextPosition) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// Returns `(start, end)` ordered so `start <= end`.
    pub fn ordered(&self) -> (TextPosition, TextPosition) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    /// Returns the selected UTF-8 byte range within `line_idx`, if any.
    pub fn line_selection(&self, line_idx: usize, line_byte_len: usize) -> Option<Range<usize>> {
        if self.is_empty() {
            return None;
        }
        let (start, end) = self.ordered();
        if line_idx < start.line || line_idx > end.line {
            return None;
        }
        let col_start = if line_idx == start.line {
            start.col.min(line_byte_len)
        } else {
            0
        };
        let col_end = if line_idx == end.line {
            end.col.min(line_byte_len)
        } else {
            line_byte_len
        };
        if col_start < col_end {
            Some(col_start..col_end)
        } else if line_idx < end.line && line_byte_len == 0 {
            // Empty intermediate line gets a minimal visual range marker if needed by UI.
            Some(0..0)
        } else {
            None
        }
    }
}

/// Finds the word byte range around `col` inside `line` for double-click selection.
pub fn word_range_at(line: &str, col: usize) -> Range<usize> {
    if line.is_empty() {
        return 0..0;
    }
    let clamped = snap_to_char_boundary(line, col.min(line.len()));
    let probe = if clamped == line.len() {
        prev_char_boundary(line, clamped)
    } else {
        clamped
    };
    let target_class = char_class(line[probe..].chars().next().unwrap_or(' '));

    let mut start = probe;
    while start > 0 {
        let prev = prev_char_boundary(line, start);
        let ch = line[prev..].chars().next().unwrap();
        if char_class(ch) != target_class {
            break;
        }
        start = prev;
    }

    let mut end = probe + line[probe..].chars().next().map_or(0, char::len_utf8);
    while end < line.len() {
        let ch = line[end..].chars().next().unwrap();
        if char_class(ch) != target_class {
            break;
        }
        end += ch.len_utf8();
    }

    start..end
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Whitespace,
    Word,
    Punct,
}

fn char_class(c: char) -> CharClass {
    if c.is_whitespace() {
        CharClass::Whitespace
    } else if c.is_alphanumeric() || c == '_' {
        CharClass::Word
    } else {
        CharClass::Punct
    }
}

fn snap_to_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn prev_char_boundary(s: &str, mut idx: usize) -> usize {
    if idx == 0 {
        return 0;
    }
    idx -= 1;
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_and_backward_multiline_selection() {
        let sel = TextSelection::new(TextPosition::new(5, 3), TextPosition::new(3, 2));
        let (s, e) = sel.ordered();
        assert_eq!(s, TextPosition::new(3, 2));
        assert_eq!(e, TextPosition::new(5, 3));

        assert_eq!(sel.line_selection(2, 10), None);
        assert_eq!(sel.line_selection(3, 10), Some(2..10));
        assert_eq!(sel.line_selection(4, 8), Some(0..8));
        assert_eq!(sel.line_selection(5, 10), Some(0..3));
        assert_eq!(sel.line_selection(6, 10), None);
    }

    #[test]
    fn word_range_handles_ascii_and_cjk() {
        let line = "hello_world(中文测试)";
        assert_eq!(&line[word_range_at(line, 2)], "hello_world");
        let cjk_offset = line.find("中文").unwrap();
        assert_eq!(&line[word_range_at(line, cjk_offset)], "中文测试");
    }
}
