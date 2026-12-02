//! High-performance huge-file text engine.

pub mod buffer;
pub mod delimited;
pub mod diff;
pub mod document;
pub mod encoding;
pub mod highlighter;
pub mod json_format;
pub mod line_index;
pub mod search;
pub mod selection;

pub use buffer::{LineEnding, TextStats, compute_text_stats, content_fingerprint};
pub use delimited::{
    MAX_TABLE_BYTES, MAX_TABLE_COLUMNS, MAX_TABLE_ROWS, TableData, delimiter_for_path,
    parse_delimited,
};
pub use document::{
    DecodedLine, Document, IN_MEMORY_THRESHOLD, MAX_COPY_BYTES, MAX_DISPLAY_LINE_BYTES,
    is_markdown_path, mapped_file_shrank,
};
pub use encoding::{TextEncoding, floor_char_boundary, is_likely_binary};
pub use highlighter::{LineSpan, ViewportHighlighter, highlight_code_block};
pub use json_format::{MAX_JSON_PRETTY_BYTES, is_json_path, pretty_format_json};
pub use line_index::{CHECKPOINT_STRIDE, SparseLineIndex};
pub use search::{MAX_CACHED_MATCHES, SearchJob, SearchMatch, SearchOptions, SearchSnapshot};
pub use selection::{TextPosition, TextSelection, word_range_at};
