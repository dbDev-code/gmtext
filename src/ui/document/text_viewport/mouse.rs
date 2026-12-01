//! Pointer handling, selection dragging and drag auto-scroll.

use super::*;

impl TextViewport {
    /// Whether `x` (window coordinates) falls in the line-number gutter column.
    pub(super) fn is_over_gutter(&self, x: Pixels) -> bool {
        let bounds = self.last_viewport_bounds.get();
        bounds.size.width > px(0.0) && x - bounds.origin.x < self.gutter_width()
    }

    /// Moves the drag head, extending whole lines when the drag began on the gutter.
    /// Returns whether the selection changed.
    pub(super) fn extend_selection_to(&mut self, pos: TextPosition) -> bool {
        if let Some(anchor) = self.line_drag_anchor {
            let next = whole_line_selection(anchor, pos.line, |line| self.line_byte_len(line));
            if next == self.selection {
                return false;
            }
            self.selection = next;
        } else {
            if pos == self.selection.head {
                return false;
            }
            self.selection.head = pos;
        }
        self.active_line = pos.line;
        true
    }

    /// Resolves pixel coordinates to exact `(line, utf8_byte_col)` using prepainted GPUI `TextLayout`s,
    /// falling back to row estimation only if the coordinate lies outside painted rows.
    pub(super) fn position_from_mouse(&self, pos: Point<Pixels>) -> TextPosition {
        let rows = self.rendered_rows.borrow();
        let mut best_above: Option<(&RenderedLineLayout, Bounds<Pixels>)> = None;
        let mut best_below: Option<(&RenderedLineLayout, Bounds<Pixels>)> = None;

        for row in rows.iter() {
            let Some(bounds) = row.prepainted_bounds.get() else {
                continue;
            };
            if pos.y >= bounds.top() && pos.y <= bounds.bottom() {
                return self.col_in_rendered_row(row, pos);
            }
            if pos.y < bounds.top() {
                if best_below
                    .as_ref()
                    .is_none_or(|(_, b)| bounds.top() < b.top())
                {
                    best_below = Some((row, bounds));
                }
            } else if best_above
                .as_ref()
                .is_none_or(|(_, b)| bounds.bottom() > b.bottom())
            {
                best_above = Some((row, bounds));
            }
        }

        if let Some((row, _)) = best_above {
            return self.col_in_rendered_row(row, pos);
        }
        if let Some((row, _)) = best_below {
            return self.col_in_rendered_row(row, pos);
        }
        drop(rows);

        // Ultimate fallback before first frame prepaints.
        let bounds = self.last_viewport_bounds.get();
        let row_h = f32::from(self.row_height()).max(1.0);
        let (scroll_x, scroll_y) = {
            let offset = self.scroll_handle.0.borrow().base_handle.offset();
            (
                f32::from((-offset.x).max(px(0.))),
                f32::from((-offset.y).max(px(0.))),
            )
        };
        let local_y = (f32::from(pos.y - bounds.origin.y) + scroll_y).max(0.0);
        let max_line = self.doc.total_lines().saturating_sub(1);
        let line_idx = ((local_y / row_h).floor() as usize).min(max_line);
        let gutter_w = f32::from(self.gutter_width());
        let local_x = (f32::from(pos.x - bounds.origin.x) + scroll_x - gutter_w - 12.0).max(0.0);
        let text = self
            .get_cached_line(line_idx)
            .map(|l| l.text.clone())
            .unwrap_or_default();
        let col_idx = byte_col_at_x(&text, local_x, self.approx_char_width());
        TextPosition::new(line_idx, col_idx)
    }

    pub(super) fn col_in_rendered_row(
        &self,
        row: &RenderedLineLayout,
        pos: Point<Pixels>,
    ) -> TextPosition {
        if row.text_len == 0 {
            return TextPosition::new(row.line_idx, 0);
        }
        let Some(layout) = &row.text_layout else {
            return TextPosition::new(row.line_idx, 0);
        };
        let idx = match layout.index_for_position(pos) {
            Ok(i) | Err(i) => i,
        };
        let abs = row.byte_offset.saturating_add(idx.min(row.text_len));
        let clamped = if let Some(line) = self.get_cached_line(row.line_idx) {
            floor_char_boundary(&line.text, abs.min(line.text.len()))
        } else {
            abs
        };
        TextPosition::new(row.line_idx, clamped)
    }

    pub(super) fn handle_mouse_down(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        let pos = self.position_from_mouse(ev.position);
        self.set_active_line(pos.line, window, cx);

        if self.show_line_numbers && self.is_over_gutter(ev.position.x) {
            self.line_drag_anchor = Some(pos.line);
            self.selection =
                whole_line_selection(pos.line, pos.line, |line| self.line_byte_len(line));
            self.dragging = true;
            self.drag_pointer_pos = Some(ev.position);
            self.start_drag_scroll_task(cx);
            cx.notify();
            return;
        }

        if ev.click_count >= 3 {
            let line_len = self
                .get_cached_line(pos.line)
                .map(|l| l.text.len())
                .unwrap_or(0);
            self.selection = TextSelection::new(
                TextPosition::new(pos.line, 0),
                TextPosition::new(pos.line, line_len),
            );
            self.stop_dragging();
        } else if ev.click_count == 2 {
            let text = self
                .get_cached_line(pos.line)
                .map(|l| l.text.clone())
                .unwrap_or_default();
            let range = word_range_at(&text, pos.col);
            self.selection = TextSelection::new(
                TextPosition::new(pos.line, range.start),
                TextPosition::new(pos.line, range.end),
            );
            self.stop_dragging();
        } else if ev.modifiers.shift {
            self.selection.head = pos;
            self.dragging = true;
            self.drag_pointer_pos = Some(ev.position);
            self.start_drag_scroll_task(cx);
        } else {
            self.selection = TextSelection::collapsed(pos);
            self.dragging = true;
            self.drag_pointer_pos = Some(ev.position);
            self.start_drag_scroll_task(cx);
        }
        cx.notify();
    }

    pub(super) fn stop_dragging(&mut self) {
        self.dragging = false;
        self.line_drag_anchor = None;
        self.drag_pointer_pos = None;
        self.drag_scroll_task = None;
    }

    pub(super) fn drag_scroll_delta_px(pos_y: f32, bounds_top: f32, bounds_bottom: f32) -> f32 {
        const EDGE_ZONE: f32 = 28.0;
        if bounds_bottom <= bounds_top {
            return 0.0;
        }
        if pos_y < bounds_top + EDGE_ZONE {
            let overshoot = (bounds_top + EDGE_ZONE - pos_y).max(0.0);
            -((overshoot * 0.45).clamp(4.0, 96.0))
        } else if pos_y > bounds_bottom - EDGE_ZONE {
            let overshoot = (pos_y - (bounds_bottom - EDGE_ZONE)).max(0.0);
            (overshoot * 0.45).clamp(4.0, 96.0)
        } else {
            0.0
        }
    }

    pub(super) fn start_drag_scroll_task(&mut self, cx: &mut Context<Self>) {
        if self.drag_scroll_task.is_some() {
            return;
        }
        self.drag_scroll_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(24))
                    .await;
                let keep_going = this
                    .update(cx, |tv, cx| tv.tick_drag_autoscroll(cx))
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }

    pub(super) fn scroll_pixels(&self, delta_px: f32) {
        if let Some(state) = &self.wrap_list_state {
            let before = state.logical_scroll_top();
            state.scroll_by(px(delta_px));
            if delta_px < 0.0 && state.logical_scroll_top() == before && before.item_ix > 0 {
                state.scroll_to(ListOffset {
                    item_ix: before.item_ix - 1,
                    offset_in_item: px(0.),
                });
            }
        } else {
            let base = &self.scroll_handle.0.borrow().base_handle;
            let current = base.offset();
            let max_y = f32::from(base.max_offset().y).max(0.0);
            let new_y = (f32::from(current.y) - delta_px).clamp(-max_y, 0.0);
            base.set_offset(Point::new(current.x, px(new_y)));
        }
    }

    pub(super) fn update_drag_selection_at(
        &mut self,
        pointer: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.drag_pointer_pos = Some(pointer);
        let bounds = self.last_viewport_bounds.get();
        let probe_y = if bounds.size.height > px(4.0) {
            pointer
                .y
                .clamp(bounds.top() + px(2.0), bounds.bottom() - px(2.0))
        } else {
            pointer.y
        };
        let pos = self.position_from_mouse(Point::new(pointer.x, probe_y));
        if self.extend_selection_to(pos) {
            cx.notify();
        }
    }

    pub(super) fn tick_drag_autoscroll(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.dragging {
            self.drag_scroll_task = None;
            return false;
        }
        let bounds = self.last_viewport_bounds.get();
        let Some(pointer) = self.drag_pointer_pos else {
            return true;
        };
        let delta_px = Self::drag_scroll_delta_px(
            f32::from(pointer.y),
            f32::from(bounds.top()),
            f32::from(bounds.bottom()),
        );
        if delta_px != 0.0 {
            self.scroll_pixels(delta_px);
            let probe_y = pointer
                .y
                .clamp(bounds.top() + px(2.0), bounds.bottom() - px(2.0));
            let pos = self.position_from_mouse(Point::new(pointer.x, probe_y));
            if self.extend_selection_to(pos) {
                cx.notify();
            }
        }
        true
    }

    pub(super) fn handle_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dragging {
            if !ev.dragging() {
                self.stop_dragging();
            } else {
                self.update_drag_selection_at(ev.position, cx);
            }
            return;
        }

        // Reveal the bookmark dot for the line under the pointer's gutter.
        let hovered = (self.show_line_numbers && self.is_over_gutter(ev.position.x))
            .then(|| self.position_from_mouse(ev.position).line);
        if hovered != self.hovered_gutter_line {
            self.hovered_gutter_line = hovered;
            cx.notify();
        }
    }

    pub(super) fn handle_mouse_up(
        &mut self,
        _ev: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.stop_dragging();
    }

    pub(super) fn handle_right_mouse_down(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        // The context menu acts on the line under the pointer (bookmark toggle).
        let pos = self.position_from_mouse(ev.position);
        self.set_active_line(pos.line, window, cx);
        if self.on_context_menu.is_some() {
            let pos = ev.position;
            let has_selection = !self.selection.is_empty();
            let entity = cx.entity().clone();
            window.defer(cx, move |window, cx| {
                entity.update(cx, |this, cx| {
                    if let Some(cb) = &this.on_context_menu {
                        cb(pos, has_selection, window, cx);
                    }
                });
            });
        }
    }

    pub(super) fn handle_scroll_wheel(
        &mut self,
        ev: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ev.modifiers.control || ev.modifiers.platform {
            let delta = ev.delta.pixel_delta(self.row_height());
            if delta.y > px(0.) {
                window.dispatch_action(Box::new(ZoomIn), cx);
                cx.stop_propagation();
            } else if delta.y < px(0.) {
                window.dispatch_action(Box::new(ZoomOut), cx);
                cx.stop_propagation();
            }
        }
    }
}

fn byte_col_at_x(text: &str, local_x: f32, char_w: f32) -> usize {
    if local_x <= 0.0 || text.is_empty() {
        return 0;
    }
    let mut acc = 0.0f32;
    for (byte_idx, ch) in text.char_indices() {
        let w = unicode_width::UnicodeWidthChar::width(ch)
            .unwrap_or(1)
            .max(1) as f32
            * char_w;
        if acc + w * 0.5 >= local_x {
            return byte_idx;
        }
        acc += w;
    }
    text.len()
}
