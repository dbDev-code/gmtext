//! Bidirectional Source <-> Preview scroll synchronization helpers.

use std::time::{Duration, Instant};

use crate::markdown::blocks::MdBlock;

/// Maps a 0-based source line number to the closest Markdown block index via binary search.
pub fn source_line_to_block(blocks: &[MdBlock], line: usize) -> usize {
    if blocks.is_empty() {
        return 0;
    }
    let idx = blocks.partition_point(|b| b.source_lines().start <= line);
    idx.saturating_sub(1).min(blocks.len() - 1)
}

/// Maps a Markdown block index back to its starting 0-based source line number.
pub fn block_to_source_line(blocks: &[MdBlock], block_idx: usize) -> usize {
    blocks
        .get(block_idx)
        .map(|b| b.source_lines().start)
        .unwrap_or(0)
}

/// Source of the most recent programmatic scroll sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncOrigin {
    Source,
    Preview,
}

/// Anti-oscillation debounce guard preventing Source <-> Preview ping-pong loops.
#[derive(Debug)]
pub struct ScrollSyncGuard {
    last_origin: Option<SyncOrigin>,
    last_time: Option<Instant>,
    cooldown: Duration,
}

impl Default for ScrollSyncGuard {
    fn default() -> Self {
        Self::new(Duration::from_millis(80))
    }
}

impl ScrollSyncGuard {
    pub fn new(cooldown: Duration) -> Self {
        Self {
            last_origin: None,
            last_time: None,
            cooldown,
        }
    }

    /// Returns `true` if `origin` is allowed to drive the opposite pane right now,
    /// recording the sync timestamp if allowed.
    pub fn try_begin(&mut self, origin: SyncOrigin) -> bool {
        let now = Instant::now();
        if let (Some(prev), Some(ts)) = (self.last_origin, self.last_time)
            && prev != origin
            && now.duration_since(ts) < self.cooldown
        {
            return false;
        }
        self.last_origin = Some(origin);
        self.last_time = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::parser::parse_markdown;

    #[test]
    fn maps_source_lines_and_blocks_bidirectionally() {
        let md = "# H1\n\nPara 1\nPara 1 cont\n\n## H2\n\n```rs\nlet x = 1;\n```\n";
        let doc = parse_markdown(md, None);
        assert_eq!(source_line_to_block(&doc.blocks, 0), 0);
        assert_eq!(source_line_to_block(&doc.blocks, 3), 1);
        assert_eq!(source_line_to_block(&doc.blocks, 5), 2);
        assert_eq!(source_line_to_block(&doc.blocks, 8), 3);
        assert_eq!(block_to_source_line(&doc.blocks, 2), 5);
        assert_eq!(source_line_to_block(&[], 10), 0);
    }

    #[test]
    fn debounce_guard_blocks_immediate_opposite_echo() {
        let mut guard = ScrollSyncGuard::new(Duration::from_millis(200));
        assert!(guard.try_begin(SyncOrigin::Source));
        assert!(!guard.try_begin(SyncOrigin::Preview));
        assert!(guard.try_begin(SyncOrigin::Source));
    }
}
