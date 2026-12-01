//! Pointer handling, link navigation and text hit-testing.

use super::*;

impl MarkdownView {
    pub(super) fn navigate_link(&mut self, url: &str, cx: &mut Context<Self>) {
        match classify_link(url, self.base_dir.as_deref()) {
            LinkTarget::Anchor(fragment) => {
                self.scroll_to_anchor(&fragment, cx);
            }
            LinkTarget::LocalFile { path, fragment } => {
                cx.emit(MarkdownViewEvent::OpenLocalFile { path, fragment });
            }
            LinkTarget::LocalDirectory(path) => {
                cx.emit(MarkdownViewEvent::OpenLocalDirectory(path));
            }
            LinkTarget::Missing(path) => {
                cx.emit(MarkdownViewEvent::LocalLinkMissing(path));
            }
            LinkTarget::Remote(url) | LinkTarget::External(url) => {
                let _ = open::that(url);
            }
            LinkTarget::Ignored => {}
        }
    }

    pub(super) fn hit_test_text(&self, pos: Point<Pixels>) -> Option<(String, usize, String)> {
        let texts = self.rendered_texts.borrow();
        for item in texts.iter() {
            let Some(bounds) = item.prepainted_bounds.get() else {
                continue;
            };
            if pos.y >= bounds.top()
                && pos.y <= bounds.bottom()
                && pos.x >= bounds.left()
                && pos.x <= bounds.right()
            {
                let idx = match item.text_layout.index_for_position(pos) {
                    Ok(i) | Err(i) => i,
                };
                let clamped = floor_char_boundary(&item.full_text, idx.min(item.text_len));
                return Some((item.text_id.clone(), clamped, item.full_text.clone()));
            }
        }
        None
    }

    pub(super) fn handle_mouse_down(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        self.preview_select_all = false;
        if let Some((text_id, col, full_text)) = self.hit_test_text(ev.position) {
            if ev.click_count >= 3 {
                self.selected_text_id = Some(text_id);
                self.selected_range = Some(0..full_text.len());
                self.dragging = false;
            } else if ev.click_count == 2 {
                let r = word_range_at(&full_text, col);
                self.selected_text_id = Some(text_id);
                self.selected_range = Some(r);
                self.dragging = false;
            } else {
                self.selected_text_id = Some(text_id);
                self.anchor_idx = col;
                self.selected_range = Some(col..col);
                self.dragging = true;
            }
        } else {
            self.selected_text_id = None;
            self.selected_range = None;
            self.dragging = false;
        }
        cx.notify();
    }

    pub(super) fn handle_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.dragging || !ev.dragging() {
            return;
        }
        let Some(active_id) = &self.selected_text_id else {
            return;
        };
        let texts = self.rendered_texts.borrow();
        let Some(item) = texts.iter().find(|t| &t.text_id == active_id) else {
            return;
        };
        if item.prepainted_bounds.get().is_none() {
            return;
        }
        let idx = match item.text_layout.index_for_position(ev.position) {
            Ok(i) | Err(i) => i,
        };
        let clamped = floor_char_boundary(&item.full_text, idx.min(item.text_len));
        let new_range = if self.anchor_idx <= clamped {
            self.anchor_idx..clamped
        } else {
            clamped..self.anchor_idx
        };
        drop(texts);
        if self.selected_range.as_ref() != Some(&new_range) {
            self.selected_range = Some(new_range);
            cx.notify();
        }
    }

    pub(super) fn handle_mouse_up(
        &mut self,
        _ev: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.dragging = false;
    }

    pub(super) fn handle_right_mouse_down(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        let pos = ev.position;
        let has_selection =
            self.preview_select_all || self.selected_range.as_ref().is_some_and(|r| !r.is_empty());
        let entity = cx.entity().clone();
        window.defer(cx, move |_, cx| {
            entity.update(cx, |_, cx| {
                cx.emit(MarkdownViewEvent::ContextMenu {
                    position: pos,
                    has_selection,
                });
            });
        });
    }

    pub(super) fn handle_scroll_wheel(
        &mut self,
        ev: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ev.modifiers.control || ev.modifiers.platform {
            let delta = ev
                .delta
                .pixel_delta(px((self.font_size * self.line_height_ratio).max(16.0)));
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
