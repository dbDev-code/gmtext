//! One rendered line, including its line-number gutter and bookmark dot.

use super::*;

impl TextViewport {
    pub(super) fn build_line_highlights(
        &self,
        line_idx: usize,
        text: &str,
        is_dark: bool,
        theme_colors: &gpui_component::ThemeColor,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let syn_spans = self
            .highlighter
            .highlight_line(&self.doc, line_idx, text, is_dark);
        let search_ranges = self.find_search_ranges_cached(line_idx, text);
        let active_range_on_line = self
            .active_match
            .as_ref()
            .filter(|(l, _)| *l == line_idx)
            .map(|(_, r)| r);

        let match_bg = if is_dark {
            Hsla::from(Rgba {
                r: 0.92,
                g: 0.68,
                b: 0.16,
                a: 0.28,
            })
        } else {
            Hsla::from(Rgba {
                r: 0.98,
                g: 0.78,
                b: 0.18,
                a: 0.36,
            })
        };
        let active_match_bg = if is_dark {
            Hsla::from(Rgba {
                r: 0.98,
                g: 0.52,
                b: 0.14,
                a: 0.55,
            })
        } else {
            Hsla::from(Rgba {
                r: 0.96,
                g: 0.48,
                b: 0.12,
                a: 0.52,
            })
        };

        let selection = self
            .selection
            .line_selection(line_idx, text.len())
            .filter(|sel| !sel.is_empty());

        merge_line_highlights(
            text,
            &syn_spans,
            &search_ranges,
            active_range_on_line,
            selection,
            match_bg,
            active_match_bg,
            theme_colors.selection,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_line_row(
        &self,
        entity: &Entity<TextViewport>,
        line_idx: usize,
        row_h: Pixels,
        gutter_w: Pixels,
        is_dark: bool,
        colors: &gpui_component::ThemeColor,
        wrapped: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let s = strings(self.locale);
        let decoded = self.get_cached_line(line_idx);
        let line_text = decoded.map(|d| d.text.clone()).unwrap_or_default();

        let is_active = line_idx == self.active_line;
        let is_flashed = self.flash_line.is_some_and(|(fl, _)| fl == line_idx);
        let is_bookmarked = self.bookmarks.borrow().contains(self.doc.path(), line_idx);
        let is_hovered = self.hovered_gutter_line == Some(line_idx);

        let highlights = if line_text.is_empty() {
            Vec::new()
        } else {
            self.build_line_highlights(line_idx, &line_text, is_dark, colors)
        };

        let active_bg = colors.list_active.opacity(0.42);
        let flash_bg = colors.accent.opacity(0.28);

        let mut row = div()
            .id(line_idx)
            .w_full()
            .when(!wrapped, |d| d.h(row_h).overflow_hidden())
            .when(wrapped, |d| d.min_h(row_h))
            .flex()
            .items_stretch()
            .when(is_flashed, |d| d.bg(flash_bg))
            .when(!is_flashed && is_active, |d| d.bg(active_bg));

        if self.show_line_numbers {
            // The gutter stretches to the whole wrapped row so the line background
            // never shows through the number column below the first visual line.
            row = row.child(
                div()
                    .w(gutter_w)
                    .flex_shrink_0()
                    .bg(colors.background)
                    .when(self.show_line_numbers, |d| d.cursor(CursorStyle::Arrow))
                    .when(is_active, |d| d.border_l_2().border_color(colors.primary))
                    .border_r_1()
                    .border_color(colors.border.opacity(0.45))
                    .child(
                        div()
                            .h(row_h)
                            .w_full()
                            .pl_2()
                            .pr_3()
                            .flex()
                            .items_center()
                            .justify_end()
                            .text_size(px((self.font_size * 0.85).max(11.0)))
                            .text_color(if is_active {
                                colors.foreground
                            } else {
                                colors.muted_foreground.opacity(0.7)
                            })
                            .child({
                                let tip: SharedString = if is_bookmarked {
                                    s.bookmark_remove.into()
                                } else {
                                    s.bookmark_add.into()
                                };
                                let dot_entity = entity.clone();
                                div()
                                    .id(("bookmark-dot", line_idx))
                                    .w(px(14.0))
                                    .h_full()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .tooltip(move |window, cx| {
                                        Tooltip::new(tip.clone()).build(window, cx)
                                    })
                                    .on_mouse_down(MouseButton::Left, move |_, _window, cx| {
                                        cx.stop_propagation();
                                        dot_entity.update(cx, |tv, cx| {
                                            tv.toggle_bookmark_at(line_idx, cx)
                                        });
                                    })
                                    .child(
                                        div()
                                            .w(px(8.0))
                                            .h(px(8.0))
                                            .rounded_full()
                                            .when(is_bookmarked, |d| d.bg(colors.danger))
                                            .when(!is_bookmarked && is_hovered, |d| {
                                                d.border_1().border_color(
                                                    colors.muted_foreground.opacity(0.75),
                                                )
                                            }),
                                    )
                            })
                            .child(format!("{}", line_idx + 1)),
                    ),
            );
        }

        let prepainted_bounds = Rc::new(Cell::new(None));
        let bounds_writer = Rc::clone(&prepainted_bounds);
        // `top_0/left_0` are required: an absolute element without insets keeps its
        // static position, which is one text row below the line it belongs to.
        let bounds_canvas = gpui::canvas(
            move |bounds, _window, _cx| {
                bounds_writer.set(Some(bounds));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        let indent_guides = if self.highlighter.is_active() && !wrapped {
            leading_indent_columns(&line_text) / 4
        } else {
            0
        };
        let guide_step_px = self.approx_char_width() * 4.0;
        let guide_color = colors.border.opacity(0.42);

        let text_len = line_text.len();
        let (text_layout, text_child) = if line_text.is_empty() {
            (None, div().h(row_h).into_any_element())
        } else {
            let styled = StyledText::new(SharedString::from(line_text)).with_highlights(highlights);
            let layout = styled.layout().clone();
            (Some(layout), styled.into_any_element())
        };

        self.rendered_rows.borrow_mut().push(RenderedLineLayout {
            line_idx,
            text_len,
            text_layout,
            prepainted_bounds,
        });

        let mut text_el = div()
            .relative()
            .flex_1()
            .when(wrapped, |d| d.min_w_0())
            .when(!wrapped, |d| d.flex_shrink_0().whitespace_nowrap())
            .pl_3()
            .pr_6()
            .line_height(row_h)
            .child(text_child)
            .child(bounds_canvas);

        for g in 0..indent_guides.min(12) {
            let x = px(12.0 + (g as f32) * guide_step_px);
            text_el = text_el.child(
                div()
                    .absolute()
                    .left(x)
                    .top_0()
                    .bottom_0()
                    .w(px(1.0))
                    .bg(guide_color),
            );
        }

        row.child(text_el)
    }

    pub(super) fn estimated_wrap_chunk_height(&self) -> f32 {
        let row_h = f32::from(self.row_height()).max(16.0);
        let chunk_size = self.wrap_chunk_size.max(1) as f64;
        let total_lines = self.doc.total_lines().max(1) as f64;
        let avg_bytes_per_line = (self.doc.file_size() as f64 / total_lines).max(1.0);
        let vp_w = f32::from(self.last_viewport_bounds.get().size.width);
        let gutter_w = f32::from(self.gutter_width());
        let text_w = if vp_w > gutter_w + 48.0 {
            vp_w - gutter_w - 36.0
        } else {
            720.0
        };
        let chars_per_row = (text_w / self.approx_char_width().max(4.0)).max(20.0) as f64;
        let est_visual_lines_per_line =
            ((avg_bytes_per_line / 1.8) / chars_per_row).clamp(1.0, 16.0);
        ((chunk_size * est_visual_lines_per_line) * row_h as f64) as f32
    }
}

fn leading_indent_columns(text: &str) -> usize {
    let mut cols = 0usize;
    for b in text.bytes() {
        match b {
            b' ' => cols += 1,
            b'\t' => cols += 4,
            _ => break,
        }
        if cols >= 48 {
            break;
        }
    }
    cols
}

fn rgb_u32_to_hsla(rgb: u32) -> Hsla {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    Hsla::from(Rgba { r, g, b, a: 1.0 })
}
/// Flatten syntax, search, and selection highlight layers into strictly sorted,
/// non-overlapping byte ranges so `gpui::StyledText::with_highlights` renders
/// selection and search highlights cleanly on top of syntax highlighting.
#[allow(clippy::too_many_arguments)]
pub(super) fn merge_line_highlights(
    text: &str,
    syntax: &[LineSpan],
    search: &[Range<usize>],
    active_search: Option<&Range<usize>>,
    selection: Option<Range<usize>>,
    match_bg: Hsla,
    active_match_bg: Hsla,
    selection_bg: Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let valid = |r: &Range<usize>| -> bool {
        r.start < r.end
            && r.end <= text.len()
            && text.is_char_boundary(r.start)
            && text.is_char_boundary(r.end)
    };

    let mut points =
        Vec::with_capacity((syntax.len() + search.len() + usize::from(selection.is_some())) * 2);
    for sp in syntax {
        if valid(&sp.byte_range) {
            points.push(sp.byte_range.start);
            points.push(sp.byte_range.end);
        }
    }
    for r in search {
        if valid(r) {
            points.push(r.start);
            points.push(r.end);
        }
    }
    if let Some(r) = active_search
        && valid(r)
    {
        points.push(r.start);
        points.push(r.end);
    }
    if let Some(ref sel) = selection
        && valid(sel)
    {
        points.push(sel.start);
        points.push(sel.end);
    }

    if points.len() < 2 {
        return Vec::new();
    }
    points.sort_unstable();
    points.dedup();

    let mut out = Vec::new();
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a >= b {
            continue;
        }
        let mut style = HighlightStyle::default();
        let mut has_style = false;

        if let Some(sp) = syntax
            .iter()
            .find(|sp| valid(&sp.byte_range) && sp.byte_range.start <= a && sp.byte_range.end >= b)
        {
            style.color = Some(rgb_u32_to_hsla(sp.rgb));
            if sp.bold {
                style.font_weight = Some(FontWeight::BOLD);
            }
            if sp.italic {
                style.font_style = Some(FontStyle::Italic);
            }
            has_style = true;
        }

        if let Some(act) = active_search
            && valid(act)
            && act.start <= a
            && act.end >= b
        {
            style.background_color = Some(active_match_bg);
            has_style = true;
        } else if search
            .iter()
            .any(|r| valid(r) && r.start <= a && r.end >= b)
        {
            style.background_color = Some(match_bg);
            has_style = true;
        }

        if let Some(ref sel) = selection
            && valid(sel)
            && sel.start <= a
            && sel.end >= b
        {
            style.background_color = Some(selection_bg);
            has_style = true;
        }

        if has_style {
            out.push((a..b, style));
        }
    }
    out
}
