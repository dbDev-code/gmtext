//! Markdown GFM parsing, TOC extraction, and Source/Preview synchronization.

pub mod blocks;
pub mod math;
pub mod mermaid;
pub mod parser;
pub mod paths;
pub mod preview;
pub mod remote_image;
pub mod sync;

pub use blocks::{
    AlertKind, HUGE_MD_PREVIEW_THRESHOLD, MarkdownDoc, MarkdownViewMode, MdBlock, MdListItem,
    MdSpan, TableAlign, TocItem,
};
pub use math::{MathNode, MathStyle, format_inline_math, parse_math};
pub use mermaid::{
    EdgeStyle, FlowDirection, FlowEdgeLayout, FlowNodeLayout, FlowchartLayout, MermaidDiagram,
    NodeShape, SequenceItemLayout, SequenceLayout, SequenceParticipantLayout, SubgraphLayout,
    parse_mermaid,
};
pub use parser::{normalize_heading_slug, parse_markdown};
pub use paths::{
    ImageBytesError, LinkTarget, ResolvedImage, StandaloneImageStatus,
    cache_image_dimensions_from_disk, cached_image_dimensions, classify_link,
    inspect_standalone_image, is_standalone_image_path, is_svg_path, resolve_markdown_image,
    validate_image_bytes,
};
pub use preview::{
    ImageDisplay, ImageNotice, collect_remote_image_urls, find_anchor_block, plan_image,
};
pub use remote_image::{
    RemoteImageState, begin_remote_image_fetch, enqueue_remote_image_fetch,
    fetch_remote_image_blocking, lookup_remote_image, lookup_remote_image_in_memory,
    resolve_or_fetch_remote_image_blocking,
};
pub use sync::{ScrollSyncGuard, SyncOrigin, block_to_source_line, source_line_to_block};
