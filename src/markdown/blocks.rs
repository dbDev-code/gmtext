//! Flattened block-level Markdown AST optimized for virtualized GPUI rendering
//! and bidirectional Source <-> Preview scroll synchronization.

use std::ops::Range;

use crate::markdown::paths::ResolvedImage;

/// Files above 10 MB default to high-speed Source mode with an opt-in Preview banner.
pub const HUGE_MD_PREVIEW_THRESHOLD: u64 = 10 * 1024 * 1024;

/// Markdown view presentation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MarkdownViewMode {
    #[default]
    Source,
    Preview,
    Split,
}

/// GFM table column alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TableAlign {
    #[default]
    None,
    Left,
    Center,
    Right,
}

/// GFM alert / callout kind (`> [!NOTE]`, `> [!TIP]`, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

/// Inline styled text run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strikethrough: bool,
    pub code: bool,
    pub math: bool,
    pub link_url: Option<String>,
}

/// Item inside an ordered, unordered, or GFM task list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdListItem {
    /// `Some(true)` / `Some(false)` for task items, `None` for normal bullets/numbers.
    pub checked: Option<bool>,
    pub spans: Vec<MdSpan>,
    pub children: Vec<MdBlock>,
}

/// Top-level or nested Markdown block element with source line range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdBlock {
    Heading {
        level: u8,
        toc_index: usize,
        spans: Vec<MdSpan>,
        plain_text: String,
        source_lines: Range<usize>,
    },
    Paragraph {
        spans: Vec<MdSpan>,
        source_lines: Range<usize>,
    },
    /// Leading YAML frontmatter, shown as properties (or raw YAML when nested).
    Frontmatter {
        entries: Vec<(String, String)>,
        raw: String,
        source_lines: Range<usize>,
    },
    CodeBlock {
        lang: Option<String>,
        code: String,
        source_lines: Range<usize>,
    },
    MathBlock {
        tex: String,
        source_lines: Range<usize>,
    },
    BlockQuote {
        alert: Option<AlertKind>,
        blocks: Vec<MdBlock>,
        source_lines: Range<usize>,
    },
    List {
        ordered_start: Option<u64>,
        items: Vec<MdListItem>,
        source_lines: Range<usize>,
    },
    Table {
        alignments: Vec<TableAlign>,
        headers: Vec<Vec<MdSpan>>,
        rows: Vec<Vec<Vec<MdSpan>>>,
        source_lines: Range<usize>,
    },
    Image {
        alt: String,
        url: String,
        source: ResolvedImage,
        source_lines: Range<usize>,
    },
    ThematicBreak {
        source_lines: Range<usize>,
    },
}

impl MdBlock {
    /// Returns the 0-based `[start, end)` source line range associated with this block.
    pub fn source_lines(&self) -> Range<usize> {
        match self {
            MdBlock::Heading { source_lines, .. }
            | MdBlock::Paragraph { source_lines, .. }
            | MdBlock::Frontmatter { source_lines, .. }
            | MdBlock::CodeBlock { source_lines, .. }
            | MdBlock::MathBlock { source_lines, .. }
            | MdBlock::BlockQuote { source_lines, .. }
            | MdBlock::List { source_lines, .. }
            | MdBlock::Table { source_lines, .. }
            | MdBlock::Image { source_lines, .. }
            | MdBlock::ThematicBreak { source_lines } => source_lines.clone(),
        }
    }
}

/// Outline heading item for the TOC sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocItem {
    pub level: u8,
    pub title: String,
    /// Heading id (`{#custom}`) or the GitHub-style slug of `title`.
    pub anchor: String,
    pub block_idx: usize,
    pub source_line: usize,
}

/// Parsed Markdown document ready for virtualized block rendering.
#[derive(Debug, Clone, Default)]
pub struct MarkdownDoc {
    pub blocks: Vec<MdBlock>,
    pub toc: Vec<TocItem>,
}

impl MarkdownDoc {
    /// Plain text of the preview, capped at `max_bytes` on a char boundary.
    ///
    /// Returns `(text, was_capped)`.
    pub fn plain_text(&self, max_bytes: usize) -> (String, bool) {
        let mut out = String::new();
        let mut capped = false;
        for block in &self.blocks {
            if !append_block_text(&mut out, block, max_bytes) {
                capped = true;
                break;
            }
            if !push_capped(&mut out, "\n", max_bytes) {
                capped = true;
                break;
            }
        }
        (out, capped)
    }
}

fn append_block_text(out: &mut String, block: &MdBlock, max_bytes: usize) -> bool {
    match block {
        MdBlock::Heading { spans, .. } | MdBlock::Paragraph { spans, .. } => {
            append_spans(out, spans, max_bytes)
        }
        MdBlock::CodeBlock { code, .. } => push_capped(out, code, max_bytes),
        MdBlock::Frontmatter { entries, raw, .. } => {
            if entries.is_empty() {
                push_capped(out, raw, max_bytes)
            } else {
                entries.iter().all(|(key, value)| {
                    push_capped(out, key, max_bytes)
                        && push_capped(out, ": ", max_bytes)
                        && push_capped(out, value, max_bytes)
                        && push_capped(out, "\n", max_bytes)
                })
            }
        }
        MdBlock::MathBlock { tex, .. } => push_capped(out, tex, max_bytes),
        MdBlock::BlockQuote { blocks, .. } => {
            for child in blocks {
                if !append_block_text(out, child, max_bytes) || !push_capped(out, "\n", max_bytes) {
                    return false;
                }
            }
            true
        }
        MdBlock::List { items, .. } => {
            for item in items {
                if !append_spans(out, &item.spans, max_bytes) || !push_capped(out, "\n", max_bytes)
                {
                    return false;
                }
                for child in &item.children {
                    if !append_block_text(out, child, max_bytes) {
                        return false;
                    }
                }
            }
            true
        }
        MdBlock::Table { headers, rows, .. } => {
            if !append_cells(out, headers, max_bytes) {
                return false;
            }
            for row in rows {
                if !append_cells(out, row, max_bytes) {
                    return false;
                }
            }
            true
        }
        MdBlock::Image { alt, url, .. } => {
            let label = if alt.is_empty() {
                url.as_str()
            } else {
                alt.as_str()
            };
            push_capped(out, label, max_bytes)
        }
        MdBlock::ThematicBreak { .. } => true,
    }
}

fn append_cells(out: &mut String, cells: &[Vec<MdSpan>], max_bytes: usize) -> bool {
    for cell in cells {
        if !append_spans(out, cell, max_bytes) || !push_capped(out, "\t", max_bytes) {
            return false;
        }
    }
    push_capped(out, "\n", max_bytes)
}

fn append_spans(out: &mut String, spans: &[MdSpan], max_bytes: usize) -> bool {
    for span in spans {
        if !push_capped(out, &span.text, max_bytes) {
            return false;
        }
    }
    true
}

/// Appends `text` while `out` stays within `max_bytes`. Returns false once the cap is hit.
fn push_capped(out: &mut String, text: &str, max_bytes: usize) -> bool {
    if out.len() >= max_bytes {
        return false;
    }
    let room = max_bytes - out.len();
    if text.len() <= room {
        out.push_str(text);
        return true;
    }
    let mut end = room;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    out.push_str(&text[..end]);
    false
}
