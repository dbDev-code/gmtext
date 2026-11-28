//! Markdown GFM parsing, TOC extraction, and Source/Preview synchronization.

pub mod blocks;
pub mod parser;
pub mod sync;

pub use blocks::{
    HUGE_MD_PREVIEW_THRESHOLD, MarkdownDoc, MarkdownViewMode, MdBlock, MdListItem, MdSpan,
    TableAlign, TocItem,
};
pub use parser::{normalize_heading_slug, parse_markdown, resolve_local_file_link};
pub use sync::{ScrollSyncGuard, SyncOrigin, block_to_source_line, source_line_to_block};
