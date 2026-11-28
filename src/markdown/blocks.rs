//! Flattened block-level Markdown AST optimized for virtualized GPUI rendering
//! and bidirectional Source <-> Preview scroll synchronization.

use std::ops::Range;
use std::path::PathBuf;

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

/// Inline styled text run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strikethrough: bool,
    pub code: bool,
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
    CodeBlock {
        lang: Option<String>,
        code: String,
        source_lines: Range<usize>,
    },
    BlockQuote {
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
        resolved_path: Option<PathBuf>,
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
            | MdBlock::CodeBlock { source_lines, .. }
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
    pub block_idx: usize,
    pub source_line: usize,
}

/// Parsed Markdown document ready for virtualized block rendering.
#[derive(Debug, Clone, Default)]
pub struct MarkdownDoc {
    pub blocks: Vec<MdBlock>,
    pub toc: Vec<TocItem>,
}
