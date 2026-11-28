//! Proportional virtual scrollbar handle for `gpui::ListState`.
//!
//! `gpui::ListState` only measures items that have already been laid out on screen,
//! leaving off-screen items at `0 px` height. On huge wrapped files or long Markdown
//! documents this makes the native scrollbar thumb appear artificially huge and
//! jump unpredictably while dragging.
//!
//! `ProportionalListScrollHandle` bridges `gpui_component::scroll::ScrollbarHandle`
//! with `ListState` using an estimated item height so the scrollbar thumb reflects
//! true proportional document length and dragging maps smoothly across the whole list.

use gpui::{Bounds, ListOffset, ListState, Pixels, Point, Size, px};
use gpui_component::scroll::ScrollbarHandle;

/// Upper bound on virtual content height (in logical pixels) to preserve
/// `f32` precision inside GPUI scrollbar geometry calculations.
pub const MAX_VIRTUAL_CONTENT_HEIGHT: f32 = 1_000_000.0;

/// Compute the virtual total content height for `item_count` items with an
/// estimated height of `est_item_height` pixels each, capped at
/// [`MAX_VIRTUAL_CONTENT_HEIGHT`].
pub fn virtual_content_height(item_count: usize, est_item_height: f32) -> f32 {
    if item_count == 0 {
        return 0.0;
    }
    let est_h = est_item_height.max(1.0) as f64;
    let total = (item_count as f64) * est_h;
    total.min(MAX_VIRTUAL_CONTENT_HEIGHT as f64) as f32
}

/// Clamp `scroll_y` strictly below `max_scroll` whenever the list has not yet
/// reached the real bottom item, so the scrollbar thumb never appears stuck at
/// the bottom while more lines remain below the viewport.
pub fn clamp_scroll_y_for_bottom(
    scroll_y: f32,
    max_scroll: f32,
    viewport_h: f32,
    at_true_bottom: bool,
) -> f32 {
    if max_scroll <= 0.0 {
        return 0.0;
    }
    if at_true_bottom {
        return max_scroll;
    }
    // `gpui-base` Scrollbar uses MIN_THUMB_SIZE = 48px; reserve >= 4px of visible
    // track gap at the bottom until the real last item reaches viewport bottom.
    let track_travel = (viewport_h - 48.0).max(1.0);
    let min_gap = ((4.0 / track_travel) * max_scroll).min(max_scroll * 0.05);
    scroll_y.clamp(0.0, (max_scroll - min_gap).max(0.0))
}

fn scrollable_item_span(item_count: usize, est_item_height: f32, viewport_h: f32) -> f64 {
    if item_count <= 1 {
        return 1.0;
    }
    let est_h = est_item_height.max(1.0) as f64;
    let visible_items = (viewport_h.max(0.0) as f64 / est_h).clamp(0.0, item_count as f64);
    (item_count as f64 - visible_items).max(1.0)
}

/// Map a `ListState` logical scroll position `(item_ix, offset_in_item)` to a
/// non-negative virtual vertical scroll distance in pixels (`0.0..=max_scroll`).
pub fn scroll_y_for_list_pos(
    item_ix: usize,
    offset_in_item: f32,
    item_count: usize,
    est_item_height: f32,
    viewport_h: f32,
) -> f32 {
    if item_count == 0 || viewport_h <= 0.0 {
        return 0.0;
    }
    let content_h = virtual_content_height(item_count, est_item_height);
    let max_scroll = (content_h - viewport_h).max(0.0);
    if max_scroll <= 0.0 {
        return 0.0;
    }

    let est_h = est_item_height.max(1.0) as f64;
    let span = scrollable_item_span(item_count, est_item_height, viewport_h);
    let frac_item = (item_ix.min(item_count) as f64) + (offset_in_item.max(0.0) as f64 / est_h);
    let ratio = (frac_item / span).clamp(0.0, 1.0);
    (ratio * max_scroll as f64) as f32
}

/// Map a non-negative virtual vertical scroll distance `scroll_y` back to a
/// `ListState` position `(item_ix, offset_in_item)`.
pub fn list_pos_for_scroll_y(
    scroll_y: f32,
    item_count: usize,
    est_item_height: f32,
    viewport_h: f32,
) -> (usize, f32) {
    if item_count == 0 {
        return (0, 0.0);
    }
    let content_h = virtual_content_height(item_count, est_item_height);
    let max_scroll = (content_h - viewport_h.max(0.0)).max(0.0);
    if max_scroll <= 0.0 || scroll_y <= 0.0 {
        return (0, 0.0);
    }

    let ratio = ((scroll_y / max_scroll) as f64).clamp(0.0, 1.0);
    let span = scrollable_item_span(item_count, est_item_height, viewport_h);
    let target = (ratio * span).clamp(0.0, (item_count - 1) as f64 + 0.999);
    let mut item_ix = target.floor() as usize;
    if item_ix >= item_count {
        item_ix = item_count - 1;
        return (item_ix, 0.0);
    }
    let frac = (target - item_ix as f64).max(0.0);
    let offset_in_item = (frac * est_item_height.max(1.0) as f64) as f32;
    (item_ix, offset_in_item)
}

/// Wrapper around `gpui::ListState` that provides proportional virtual
/// scrollbar sizing and smooth dragging across partially unmeasured lists.
#[derive(Clone)]
pub struct ProportionalListScrollHandle {
    list_state: ListState,
    item_count: usize,
    est_item_height: f32,
}

impl ProportionalListScrollHandle {
    /// Create a proportional scrollbar handle for `list_state`.
    pub fn new(list_state: ListState, item_count: usize, est_item_height: f32) -> Self {
        Self {
            list_state,
            item_count,
            est_item_height: est_item_height.max(1.0),
        }
    }

    fn effective_content_height(&self) -> f32 {
        let est_h = virtual_content_height(self.item_count, self.est_item_height);
        let viewport_h = f32::from(self.list_state.viewport_bounds().size.height).max(0.0);
        let measured_max = f32::from(self.list_state.max_offset_for_scrollbar().y).max(0.0);
        let measured_total = viewport_h + measured_max;
        est_h.max(measured_total).min(MAX_VIRTUAL_CONTENT_HEIGHT)
    }
}

impl ScrollbarHandle for ProportionalListScrollHandle {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.list_state.viewport_bounds()
    }

    fn offset(&self) -> Point<Pixels> {
        let top = self.list_state.logical_scroll_top();
        let viewport_bounds = self.list_state.viewport_bounds();
        let viewport_h = f32::from(viewport_bounds.size.height);
        if self.item_count == 0 || viewport_h <= 0.0 {
            return Point::default();
        }
        let est_h = virtual_content_height(self.item_count, self.est_item_height);
        let content_h = self.effective_content_height();
        let max_scroll = (content_h - viewport_h).max(0.0);
        if max_scroll <= 0.0 {
            return Point::default();
        }

        // When measured content exceeds the virtual estimate (for example, a small
        // file with heavy wrapping), fall back to ListState's own pixel math so
        // the thumb tracks exact measured overflow.
        let raw_scroll_y = if content_h > est_h + 1.0 {
            let measured_max = f32::from(self.list_state.max_offset_for_scrollbar().y).max(1.0);
            let frac_item = (top.item_ix.min(self.item_count) as f64)
                + (f32::from(top.offset_in_item).max(0.0) as f64 / self.est_item_height as f64);
            let span = scrollable_item_span(self.item_count, self.est_item_height, viewport_h);
            let ratio = (frac_item / span).clamp(0.0, 1.0);
            ((ratio * measured_max as f64) as f32).min(max_scroll)
        } else {
            scroll_y_for_list_pos(
                top.item_ix,
                f32::from(top.offset_in_item),
                self.item_count,
                self.est_item_height,
                viewport_h,
            )
        };

        let at_true_bottom = self
            .list_state
            .bounds_for_item(self.item_count - 1)
            .is_some_and(|b| b.bottom() <= viewport_bounds.bottom() + px(1.5));
        let scroll_y =
            clamp_scroll_y_for_bottom(raw_scroll_y, max_scroll, viewport_h, at_true_bottom);

        Point::new(px(0.0), px(-scroll_y))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        if self.item_count == 0 {
            return;
        }
        let viewport_h = f32::from(self.list_state.viewport_bounds().size.height).max(0.0);
        let content_h = self.effective_content_height();
        let max_scroll = (content_h - viewport_h).max(0.0);
        let scroll_y = (-f32::from(offset.y)).clamp(0.0, max_scroll);

        // Snap cleanly to the very bottom item when dragged to the end of the track.
        // Scrolling to `item_count` triggers gpui::ListState's backward layout from
        // the last item so the final line aligns flush with the bottom of the viewport.
        let snap_eps = (max_scroll * 0.0005).max(1.0);
        if max_scroll > 0.0 && scroll_y >= max_scroll - snap_eps {
            self.list_state.scroll_to(ListOffset {
                item_ix: self.item_count,
                offset_in_item: px(0.0),
            });
            return;
        }

        let ratio = if max_scroll > 0.0 {
            (scroll_y / max_scroll) as f64
        } else {
            0.0
        };
        let virtual_scroll_y = (ratio
            * (virtual_content_height(self.item_count, self.est_item_height) - viewport_h).max(0.0)
                as f64) as f32;
        let (item_ix, offset_in_item) = list_pos_for_scroll_y(
            virtual_scroll_y,
            self.item_count,
            self.est_item_height,
            viewport_h,
        );
        self.list_state.scroll_to(ListOffset {
            item_ix,
            offset_in_item: px(offset_in_item),
        });
    }

    fn content_size(&self) -> Size<Pixels> {
        let viewport_w = self.list_state.viewport_bounds().size.width;
        Size::new(viewport_w, px(self.effective_content_height()))
    }

    fn start_drag(&self) {
        self.list_state.scrollbar_drag_started();
    }

    fn end_drag(&self) {
        self.list_state.scrollbar_drag_ended();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huge_file_virtual_height_is_clamped_and_proportional() {
        // 1,465,358 lines grouped into 64-line chunks = 22,897 chunks
        let chunk_count = 1_465_358usize.div_ceil(64);
        let est_chunk_h = 64.0 * 24.0; // ~1536 px per chunk
        let content_h = virtual_content_height(chunk_count, est_chunk_h);
        assert_eq!(content_h, MAX_VIRTUAL_CONTENT_HEIGHT);

        let viewport_h = 800.0;
        let thumb_ratio = viewport_h / content_h;
        assert!(
            thumb_ratio < 0.01,
            "thumb should be tiny on huge file, got {thumb_ratio}"
        );

        // Midpoint round-trip
        let max_scroll = content_h - viewport_h;
        let mid_y = max_scroll * 0.5;
        let (mid_item, mid_off) =
            list_pos_for_scroll_y(mid_y, chunk_count, est_chunk_h, viewport_h);
        assert!(
            mid_item > chunk_count / 3 && mid_item < (chunk_count * 2) / 3,
            "midpoint item_ix {mid_item} should be near half of {chunk_count}"
        );
        let round_trip_y =
            scroll_y_for_list_pos(mid_item, mid_off, chunk_count, est_chunk_h, viewport_h);
        assert!(
            (round_trip_y - mid_y).abs() < 60.0,
            "round trip {round_trip_y} vs {mid_y}"
        );
    }

    #[test]
    fn small_file_uses_actual_estimated_height() {
        let content_h = virtual_content_height(10, 22.0);
        assert!((content_h - 220.0).abs() < 0.01);
        assert_eq!(scroll_y_for_list_pos(0, 0.0, 10, 22.0, 800.0), 0.0);
        assert_eq!(list_pos_for_scroll_y(0.0, 10, 22.0, 800.0), (0, 0.0));
    }

    #[test]
    fn bottom_snap_reaches_scrollable_end() {
        let item_count = 500;
        let est_h = 40.0;
        let viewport_h = 800.0;
        let content_h = virtual_content_height(item_count, est_h);
        let max_scroll = content_h - viewport_h;

        let (item_ix, offset_in_item) =
            list_pos_for_scroll_y(max_scroll, item_count, est_h, viewport_h);
        let expected_top = item_count - (viewport_h / est_h) as usize;
        assert!(
            item_ix >= expected_top - 1 && item_ix < item_count,
            "item_ix {item_ix} expected near {expected_top}"
        );
        let scroll_back =
            scroll_y_for_list_pos(item_ix, offset_in_item, item_count, est_h, viewport_h);
        assert!(
            (scroll_back - max_scroll).abs() < est_h + 1.0,
            "bottom round-trip {scroll_back} vs {max_scroll}"
        );
    }

    #[test]
    fn unreached_bottom_keeps_visible_gap_until_true_bottom() {
        let max_scroll = 999_200.0;
        let viewport_h = 800.0;

        let clamped_mid = clamp_scroll_y_for_bottom(max_scroll, max_scroll, viewport_h, false);
        assert!(
            clamped_mid < max_scroll - 1000.0,
            "expected visible gap when bottom item is not yet aligned, got {clamped_mid}"
        );

        let snapped = clamp_scroll_y_for_bottom(clamped_mid, max_scroll, viewport_h, true);
        assert_eq!(snapped, max_scroll);
    }
}
