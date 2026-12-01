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
        let (is_bookmarked, bookmark_note) = {
            let store = self.bookmarks.borrow();
            (
                store.contains_key(&self.bookmark_key, line_idx),
                store
                    .note_for_key(&self.bookmark_key, line_idx)
                    .map(ToOwned::to_owned),
            )
        };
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
                    .cursor(CursorStyle::Arrow)
                    .when(is_active, |d| d.border_l_2().border_color(colors.primary))
                    .border_r_1()
                    .border_color(colors.border.opacity(0.45))
                    .child(
                        div()
                            .h(row_h)
                            .w_full()
                            .pl(px(4.0))
                            .pr(px(8.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(2.0))
                            .text_size(px((self.font_size * 0.85).max(11.0)))
                            .text_color(if is_active {
                                colors.foreground
                            } else {
                                colors.muted_foreground.opacity(0.7)
                            })
                            .child({
                                let tip: SharedString = if is_bookmarked {
                                    match bookmark_note {
                                        Some(note) => {
                                            format!("{} · {note}", s.bookmark_remove).into()
                                        }
                                        None => s.bookmark_remove.into(),
                                    }
                                } else {
                                    s.bookmark_add.into()
                                };
                                let dot_entity = entity.clone();
                                div()
                                    .id(("bookmark-dot", line_idx))
                                    .w(px(12.0))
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
                                            .w(px(7.0))
                                            .h(px(7.0))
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

        const WRAP_SUBCHUNK_TARGET_BYTES: usize = 1024;
        const WRAP_SUBCHUNK_THRESHOLD_BYTES: usize = 2048;

        let indent_guides = if self.highlighter.is_active() && !wrapped {
            leading_indent_columns(&line_text) / 4
        } else {
            0
        };
        let guide_step_px = self.approx_char_width() * 4.0;
        let guide_color = colors.border.opacity(0.42);

        let text_len = line_text.len();
        let mut text_el = div()
            .relative()
            .flex_1()
            .when(wrapped, |d| d.min_w_0())
            .when(!wrapped, |d| d.flex_shrink_0().whitespace_nowrap())
            .pl_3()
            .pr_6()
            .line_height(row_h);

        if line_text.is_empty() {
            let prepainted_bounds = Rc::new(Cell::new(None));
            let bounds_writer = Rc::clone(&prepainted_bounds);
            self.rendered_rows.borrow_mut().push(RenderedLineLayout {
                line_idx,
                byte_offset: 0,
                text_len: 0,
                text_layout: None,
                prepainted_bounds,
            });
            text_el = text_el.child(div().h(row_h)).child(
                gpui::canvas(
                    move |bounds, _window, _cx| bounds_writer.set(Some(bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        } else if wrapped && text_len > WRAP_SUBCHUNK_THRESHOLD_BYTES {
            let chunks = split_wrap_subchunks(&line_text, WRAP_SUBCHUNK_TARGET_BYTES);
            let mut chunk_els = Vec::with_capacity(chunks.len());
            for chunk in chunks {
                let chunk_str = line_text[chunk.clone()].to_string();
                let chunk_hl = slice_highlights_for_chunk(&highlights, chunk.clone());
                let styled =
                    StyledText::new(SharedString::from(chunk_str)).with_highlights(chunk_hl);
                let layout = styled.layout().clone();
                let prepainted_bounds = Rc::new(Cell::new(None));
                let bounds_writer = Rc::clone(&prepainted_bounds);
                self.rendered_rows.borrow_mut().push(RenderedLineLayout {
                    line_idx,
                    byte_offset: chunk.start,
                    text_len: chunk.len(),
                    text_layout: Some(layout),
                    prepainted_bounds,
                });
                chunk_els.push(
                    div()
                        .relative()
                        .w_full()
                        .child(styled)
                        .child(
                            gpui::canvas(
                                move |bounds, _window, _cx| bounds_writer.set(Some(bounds)),
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                        )
                        .into_any_element(),
                );
            }
            text_el = text_el.child(div().w_full().flex().flex_col().children(chunk_els));
        } else {
            let prepainted_bounds = Rc::new(Cell::new(None));
            let bounds_writer = Rc::clone(&prepainted_bounds);
            let styled = StyledText::new(SharedString::from(line_text)).with_highlights(highlights);
            let layout = styled.layout().clone();
            self.rendered_rows.borrow_mut().push(RenderedLineLayout {
                line_idx,
                byte_offset: 0,
                text_len,
                text_layout: Some(layout),
                prepainted_bounds,
            });
            text_el = text_el.child(styled).child(
                // `top_0/left_0` are required: an absolute element without insets keeps its
                // static position, which is one text row below the line it belongs to.
                gpui::canvas(
                    move |bounds, _window, _cx| bounds_writer.set(Some(bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        }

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

    let mut valid_syn: Vec<&LineSpan> = syntax.iter().filter(|sp| valid(&sp.byte_range)).collect();
    valid_syn.sort_by_key(|sp| sp.byte_range.start);

    let mut valid_search: Vec<&Range<usize>> = search.iter().filter(|r| valid(r)).collect();
    valid_search.sort_by_key(|r| r.start);

    let active_search = active_search.filter(|r| valid(r));
    let selection = selection.filter(|r| valid(r));

    let mut points = Vec::with_capacity(
        (valid_syn.len()
            + valid_search.len()
            + usize::from(active_search.is_some())
            + usize::from(selection.is_some()))
            * 2,
    );
    for sp in &valid_syn {
        points.push(sp.byte_range.start);
        points.push(sp.byte_range.end);
    }
    for r in &valid_search {
        points.push(r.start);
        points.push(r.end);
    }
    if let Some(r) = active_search {
        points.push(r.start);
        points.push(r.end);
    }
    if let Some(ref sel) = selection {
        points.push(sel.start);
        points.push(sel.end);
    }

    if points.len() < 2 {
        return Vec::new();
    }
    points.sort_unstable();
    points.dedup();

    let mut out = Vec::with_capacity(points.len().saturating_sub(1));
    let mut syn_ix = 0usize;
    let mut search_ix = 0usize;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a >= b {
            continue;
        }
        while syn_ix < valid_syn.len() && valid_syn[syn_ix].byte_range.end <= a {
            syn_ix += 1;
        }
        while search_ix < valid_search.len() && valid_search[search_ix].end <= a {
            search_ix += 1;
        }

        let mut style = HighlightStyle::default();
        let mut has_style = false;

        if let Some(sp) = valid_syn[syn_ix..]
            .iter()
            .take_while(|sp| sp.byte_range.start <= a)
            .find(|sp| sp.byte_range.end >= b)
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
            && act.start <= a
            && act.end >= b
        {
            style.background_color = Some(active_match_bg);
            has_style = true;
        } else if valid_search[search_ix..]
            .iter()
            .take_while(|r| r.start <= a)
            .any(|r| r.end >= b)
        {
            style.background_color = Some(match_bg);
            has_style = true;
        }

        if let Some(ref sel) = selection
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

pub(super) fn split_wrap_subchunks(text: &str, max_bytes: usize) -> Vec<Range<usize>> {
    if text.is_empty() {
        return Vec::new();
    }
    let step = max_bytes.max(64);
    let mut chunks = Vec::with_capacity(text.len().div_ceil(step));
    let mut start = 0usize;
    while start < text.len() {
        let target = start.saturating_add(step).min(text.len());
        let mut end = floor_char_boundary(text, target);
        if end <= start {
            end = text[start..]
                .chars()
                .next()
                .map(|c| start + c.len_utf8())
                .unwrap_or(text.len());
        }
        chunks.push(start..end);
        start = end;
    }
    chunks
}

pub(super) fn slice_highlights_for_chunk(
    highlights: &[(Range<usize>, HighlightStyle)],
    chunk: Range<usize>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut out = Vec::new();
    for (r, style) in highlights {
        if r.end <= chunk.start {
            continue;
        }
        if r.start >= chunk.end {
            break;
        }
        let s = r.start.max(chunk.start) - chunk.start;
        let e = r.end.min(chunk.end) - chunk.start;
        if s < e {
            out.push((s..e, *style));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_wrap_subchunks_preserves_utf8_boundaries_and_concatenates_cleanly() {
        let mut sample = String::new();
        for i in 0..400 {
            sample.push_str(&format!("{{\"id\":{i},\"label\":\"中文分段测试\"}},"));
        }
        let chunks = split_wrap_subchunks(&sample, 1024);
        assert!(chunks.len() > 2);
        let mut rebuilt = String::new();
        for (ix, r) in chunks.iter().enumerate() {
            assert!(sample.is_char_boundary(r.start));
            assert!(sample.is_char_boundary(r.end));
            assert!(r.len() <= 1024 || sample[r.clone()].chars().count() == 1);
            if ix > 0 {
                assert_eq!(r.start, chunks[ix - 1].end);
            }
            rebuilt.push_str(&sample[r.clone()]);
        }
        assert_eq!(rebuilt, sample);
    }

    #[test]
    fn slice_highlights_for_chunk_clips_and_shifts_ranges() {
        let style = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        };
        let highlights = vec![(0..4, style), (8..20, style), (24..30, style)];
        let sliced = slice_highlights_for_chunk(&highlights, 10..26);
        assert_eq!(sliced.len(), 2);
        assert_eq!(sliced[0].0, 0..10);
        assert_eq!(sliced[1].0, 14..16);
    }
}
