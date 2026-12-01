//! The viewport element: list body, empty state and overlay scrollbar.

use super::*;

impl Render for TextViewport {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_wrap_list_state(None);
        self.rendered_rows.borrow_mut().clear();

        // Defer split-view scroll listener notification so we never mutate sibling entities mid-render.
        let top_line = self.top_visible_line();
        if top_line != self.last_reported_top_line {
            self.last_reported_top_line = top_line;
            if self.on_scroll_callback.is_some() {
                let entity = cx.entity().clone();
                window.defer(cx, move |window, cx| {
                    entity.update(cx, |this, cx| {
                        if let Some(cb) = &this.on_scroll_callback {
                            cb(top_line, window, cx);
                        }
                    });
                });
            }
        }

        if self.active_line != self.last_reported_active_line {
            let reported = self.active_line;
            self.last_reported_active_line = reported;
            if self.on_active_line_callback.is_some() {
                let entity = cx.entity().clone();
                window.defer(cx, move |window, cx| {
                    entity.update(cx, |this, cx| {
                        if let Some(cb) = &this.on_active_line_callback {
                            cb(reported, window, cx);
                        }
                    });
                });
            }
        }

        // Expire Goto-Line flash after 900ms.
        if let Some((_, ts)) = self.flash_line
            && ts.elapsed() > Duration::from_millis(900)
        {
            self.flash_line = None;
        }

        let total_lines = self.doc.total_lines().max(1);
        let row_h = self.row_height();
        let gutter_w = self.gutter_width();
        let font_size = px(self.font_size);
        let is_dark = cx.theme().is_dark();
        let colors = cx.theme().colors;
        let mono_font = cx.theme().mono_font_family.clone();
        let view_entity = cx.entity().clone();
        let bounds_cell = Rc::clone(&self.last_viewport_bounds);
        let use_wrap = self.use_wrap_list();

        let list_body = if let Some(list_state) = self.wrap_list_state.clone().filter(|_| use_wrap)
        {
            let e_list = view_entity.clone();
            let chunk_size = self.wrap_chunk_size.max(1);
            let chunk_count = total_lines.div_ceil(chunk_size);
            let est_chunk_h = self.estimated_wrap_chunk_height();
            let sb_handle =
                ProportionalListScrollHandle::new(list_state.clone(), chunk_count, est_chunk_h);
            div()
                .size_full()
                .child(
                    gpui::list(list_state.clone(), move |chunk_ix, _window, cx| {
                        let this = e_list.read(cx);
                        let start = chunk_ix * chunk_size;
                        let end = (start + chunk_size).min(total_lines);
                        if start >= end {
                            return div().into_any_element();
                        }
                        if (start..end).any(|ix| !this.highlighter.is_cached(ix, is_dark)) {
                            // Prefetch up to 64 lines in one `HighlightLines` pass so adjacent
                            // wrapped rows hit the cache instead of running per-line lookback.
                            let batch_end = end.max((start + 64).min(total_lines));
                            this.highlighter
                                .highlight_range(&this.doc, start..batch_end, is_dark);
                        }
                        if end - start == 1 {
                            return this
                                .render_line_row(
                                    &e_list, start, row_h, gutter_w, is_dark, &colors, true,
                                )
                                .into_any_element();
                        }
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .children((start..end).map(|line_idx| {
                                this.render_line_row(
                                    &e_list, line_idx, row_h, gutter_w, is_dark, &colors, true,
                                )
                            }))
                            .into_any_element()
                    })
                    .size_full(),
                )
                .vertical_scrollbar(&sb_handle)
                .into_any_element()
        } else {
            let e_ulist = view_entity.clone();
            let h_behavior = ListHorizontalSizingBehavior::Unconstrained;
            div()
                .size_full()
                .child(
                    uniform_list("gmtext-lines", total_lines, move |range, _window, cx| {
                        let this = e_ulist.read(cx);
                        // Batch syntax highlight once across visible range instead of O(N*9) warmup.
                        this.highlighter
                            .highlight_range(&this.doc, range.clone(), is_dark);
                        let mut rows = Vec::with_capacity(range.len());
                        for line_idx in range {
                            rows.push(this.render_line_row(
                                &e_ulist, line_idx, row_h, gutter_w, is_dark, &colors, false,
                            ));
                        }
                        rows
                    })
                    .size_full()
                    .with_horizontal_sizing_behavior(h_behavior)
                    .track_scroll(&self.scroll_handle),
                )
                .vertical_scrollbar(&self.scroll_handle)
                .horizontal_scrollbar(&self.scroll_handle)
                .into_any_element()
        };

        div()
            .id(self.id.clone())
            .role(gpui::Role::Document)
            .track_focus(&self.focus_handle)
            .key_context("TextViewport")
            .size_full()
            .relative()
            .bg(colors.background)
            .text_color(colors.foreground)
            .font_family(mono_font)
            .text_size(font_size)
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_mouse_down))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(Self::handle_right_mouse_down),
            )
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_scroll(cx.listener(Self::handle_scroll_wheel))
            .on_action(cx.listener(Self::act_copy))
            .on_action(cx.listener(Self::act_select_all))
            .on_action(cx.listener(Self::act_move_up))
            .on_action(cx.listener(Self::act_move_down))
            .on_action(cx.listener(Self::act_page_up))
            .on_action(cx.listener(Self::act_page_down))
            .on_action(cx.listener(Self::act_scroll_top))
            .on_action(cx.listener(Self::act_scroll_bottom))
            .on_action(cx.listener(Self::act_toggle_bookmark))
            .on_action(cx.listener(Self::act_next_bookmark))
            .on_action(cx.listener(Self::act_prev_bookmark))
            .child({
                let is_dragging = self.dragging;
                let drag_entity = view_entity.clone();
                // Capture viewport bounds without calling `entity.update` each frame,
                // and track global pointer movement/release when dragging beyond bounds.
                gpui::canvas(
                    move |bounds, _window, _cx| {
                        bounds_cell.set(bounds);
                    },
                    move |_bounds, _, window, _cx| {
                        if !is_dragging {
                            return;
                        }
                        let move_entity = drag_entity.clone();
                        window.on_mouse_event::<MouseMoveEvent>(move |ev, phase, _window, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            let ev = ev.clone();
                            move_entity.update(cx, |tv, cx| {
                                if !ev.dragging() {
                                    tv.stop_dragging();
                                } else if tv.dragging {
                                    tv.update_drag_selection_at(ev.position, cx);
                                }
                            });
                        });
                        let up_entity = drag_entity.clone();
                        window.on_mouse_event::<MouseUpEvent>(move |ev, phase, _window, cx| {
                            if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left {
                                up_entity.update(cx, |tv, _cx| {
                                    if tv.dragging {
                                        tv.stop_dragging();
                                    }
                                });
                            }
                        });
                    },
                )
                .absolute()
                .size_full()
            })
            .child(list_body)
    }
}
