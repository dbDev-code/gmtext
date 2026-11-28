//! Virtualized high-performance text viewport (`TextViewport`).
//!
//! - Renders only the visible lines via `gpui::uniform_list` (even on 100M+ line files).
//! - Applies viewport-only LRU syntax highlighting, live search match highlights, and selection.
//! - Supports soft word wrap, dynamic line-number gutter, mouse drag/double/triple click selection,
//!   line flash highlight on `Ctrl+G`, and safe `Ctrl+C` clipboard copy.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, FocusHandle, Focusable, FontStyle,
    FontWeight, HighlightStyle, Hsla, InteractiveElement, IntoElement,
    ListHorizontalSizingBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Point, Render, Rgba, ScrollStrategy, SharedString, Styled, StyledText,
    UniformListScrollHandle, Window, div, prelude::FluentBuilder as _, px, uniform_list,
};
use gpui_component::ActiveTheme as _;
use gpui_component::scroll::ScrollableElement as _;

use crate::engine::{
    Document, SearchJob, TextPosition, TextSelection, ViewportHighlighter, word_range_at,
};

type CopyFeedbackCallback = Box<dyn Fn(usize, bool, &mut Window, &mut App) + 'static>;
type ScrollLineCallback = Box<dyn Fn(usize, &mut Window, &mut App) + 'static>;

/// Display preferences for [`TextViewport`].
#[derive(Debug, Clone)]
pub struct TextViewportPrefs {
    pub font_size: f32,
    pub line_height_ratio: f32,
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    pub truncated_badge: SharedString,
}

/// Virtualized text viewport entity.
pub struct TextViewport {
    id: ElementId,
    doc: Arc<Document>,
    highlighter: Arc<ViewportHighlighter>,
    scroll_handle: UniformListScrollHandle,
    focus_handle: FocusHandle,
    font_size: f32,
    line_height_ratio: f32,
    word_wrap: bool,
    show_line_numbers: bool,
    selection: TextSelection,
    dragging: bool,
    active_line: usize,
    flash_line: Option<(usize, Instant)>,
    last_viewport_bounds: Bounds<Pixels>,
    search_job: SearchJob,
    active_match: Option<(usize, Range<usize>)>,
    truncated_badge: SharedString,
    on_copy_feedback: Option<CopyFeedbackCallback>,
    on_scroll_callback: Option<ScrollLineCallback>,
    last_reported_top_line: usize,
}

impl Focusable for TextViewport {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextViewport {
    pub fn new(
        doc: Arc<Document>,
        highlighter: Arc<ViewportHighlighter>,
        prefs: TextViewportPrefs,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = ElementId::Name(format!("text-viewport-{}", cx.entity_id()).into());
        Self {
            id,
            doc,
            highlighter,
            scroll_handle: UniformListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            font_size: prefs.font_size,
            line_height_ratio: prefs.line_height_ratio,
            word_wrap: prefs.word_wrap,
            show_line_numbers: prefs.show_line_numbers,
            selection: TextSelection::default(),
            dragging: false,
            active_line: 0,
            flash_line: None,
            last_viewport_bounds: Bounds::default(),
            search_job: SearchJob::empty(),
            active_match: None,
            truncated_badge: prefs.truncated_badge,
            on_copy_feedback: None,
            on_scroll_callback: None,
            last_reported_top_line: 0,
        }
    }

    pub fn set_document(
        &mut self,
        doc: Arc<Document>,
        highlighter: Arc<ViewportHighlighter>,
        cx: &mut Context<Self>,
    ) {
        self.doc = doc;
        self.highlighter = highlighter;
        self.selection = TextSelection::default();
        self.active_line = 0;
        self.scroll_handle.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    pub fn set_preferences(&mut self, prefs: TextViewportPrefs, cx: &mut Context<Self>) {
        self.font_size = prefs.font_size;
        self.line_height_ratio = prefs.line_height_ratio;
        self.word_wrap = prefs.word_wrap;
        self.show_line_numbers = prefs.show_line_numbers;
        self.truncated_badge = prefs.truncated_badge;
        cx.notify();
    }

    pub fn set_search_state(
        &mut self,
        job: SearchJob,
        active_match: Option<(usize, Range<usize>)>,
        cx: &mut Context<Self>,
    ) {
        self.search_job = job;
        self.active_match = active_match;
        cx.notify();
    }

    pub fn set_on_copy_feedback(
        &mut self,
        cb: impl Fn(usize, bool, &mut Window, &mut App) + 'static,
    ) {
        self.on_copy_feedback = Some(Box::new(cb));
    }

    pub fn set_on_scroll(&mut self, cb: impl Fn(usize, &mut Window, &mut App) + 'static) {
        self.on_scroll_callback = Some(Box::new(cb));
    }

    pub fn active_line(&self) -> usize {
        self.active_line
    }

    pub fn top_visible_line(&self) -> usize {
        let state = self.scroll_handle.0.borrow();
        let line_h = self.row_height();
        let offset_y = (-state.base_handle.offset().y).max(px(0.));
        let row_idx = (f32::from(offset_y) / f32::from(line_h)).floor() as usize;
        row_idx.min(self.doc.total_lines().saturating_sub(1))
    }

    /// Scrolls smoothly to 0-based `line_idx` and flashes the line briefly.
    pub fn scroll_to_line(
        &mut self,
        line_idx: usize,
        strategy: ScrollStrategy,
        flash: bool,
        cx: &mut Context<Self>,
    ) {
        let max_line = self.doc.total_lines().saturating_sub(1);
        let clamped = line_idx.min(max_line);
        self.active_line = clamped;
        if flash {
            self.flash_line = Some((clamped, Instant::now()));
        }
        self.scroll_handle.scroll_to_item(clamped, strategy);
        cx.notify();
    }

    /// Copies the active selection (or current line if empty) to the system clipboard.
    pub fn copy_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, capped) = if self.selection.is_empty() {
            match self.doc.read_line(self.active_line) {
                Some(line) => (line.text, false),
                None => return,
            }
        } else {
            let (s, e) = self.selection.ordered();
            match self.doc.extract_range(s.line, s.col, e.line, e.col) {
                Ok(res) => res,
                Err(_) => return,
            }
        };

        if text.is_empty() {
            return;
        }
        let len = text.chars().count();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        if let Some(cb) = &self.on_copy_feedback {
            cb(len, capped, window, cx);
        }
    }

    /// Selects the full document range (copying later enforces the 32 MB safety cap).
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let last_line = self.doc.total_lines().saturating_sub(1);
        let last_col = self
            .doc
            .read_line(last_line)
            .map(|l| l.text.len())
            .unwrap_or(0);
        self.selection = TextSelection::new(
            TextPosition::new(0, 0),
            TextPosition::new(last_line, last_col),
        );
        cx.notify();
    }

    #[inline]
    fn row_height(&self) -> Pixels {
        px((self.font_size * self.line_height_ratio).round().max(18.0))
    }

    #[inline]
    fn gutter_width(&self) -> Pixels {
        if !self.show_line_numbers {
            return px(12.0);
        }
        let digits = self.doc.total_lines().max(1).ilog10() as usize + 1;
        let char_w = self.font_size * 0.62;
        px((digits.max(4) as f32 * char_w + 26.0).ceil())
    }

    #[inline]
    fn approx_char_width(&self) -> f32 {
        (self.font_size * 0.60).max(6.0)
    }

    fn max_wrap_cols(&self) -> usize {
        let avail =
            f32::from(self.last_viewport_bounds.size.width) - f32::from(self.gutter_width()) - 32.0;
        if avail <= 40.0 {
            80
        } else {
            (avail / self.approx_char_width()).floor().max(24.0) as usize
        }
    }

    fn position_from_mouse(&self, pos: Point<Pixels>) -> TextPosition {
        let bounds = self.last_viewport_bounds;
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
        let col_idx = byte_col_at_x(
            &self
                .doc
                .read_line(line_idx)
                .map(|l| l.text)
                .unwrap_or_default(),
            local_x,
            self.approx_char_width(),
        );

        TextPosition::new(line_idx, col_idx)
    }

    fn handle_mouse_down(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        let pos = self.position_from_mouse(ev.position);
        self.active_line = pos.line;

        if ev.click_count >= 3 {
            let line_len = self
                .doc
                .read_line(pos.line)
                .map(|l| l.text.len())
                .unwrap_or(0);
            self.selection = TextSelection::new(
                TextPosition::new(pos.line, 0),
                TextPosition::new(pos.line, line_len),
            );
            self.dragging = false;
        } else if ev.click_count == 2 {
            let text = self
                .doc
                .read_line(pos.line)
                .map(|l| l.text)
                .unwrap_or_default();
            let range = word_range_at(&text, pos.col);
            self.selection = TextSelection::new(
                TextPosition::new(pos.line, range.start),
                TextPosition::new(pos.line, range.end),
            );
            self.dragging = false;
        } else if ev.modifiers.shift {
            self.selection.head = pos;
            self.dragging = true;
        } else {
            self.selection = TextSelection::collapsed(pos);
            self.dragging = true;
        }
        cx.notify();
    }

    fn handle_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.dragging || !ev.dragging() {
            return;
        }
        let pos = self.position_from_mouse(ev.position);
        if pos != self.selection.head {
            self.selection.head = pos;
            self.active_line = pos.line;
            cx.notify();
        }
    }

    fn handle_mouse_up(
        &mut self,
        _ev: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.dragging = false;
    }

    fn build_line_highlights(
        &self,
        line_idx: usize,
        text: &str,
        is_dark: bool,
        theme_colors: &gpui_component::ThemeColor,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut out: Vec<(Range<usize>, HighlightStyle)> = Vec::new();

        // 1. Syntax highlights (lowest layer)
        let syn_spans = self
            .highlighter
            .highlight_line(&self.doc, line_idx, text, is_dark);
        for span in syn_spans.iter() {
            if span.byte_range.end <= text.len()
                && text.is_char_boundary(span.byte_range.start)
                && text.is_char_boundary(span.byte_range.end)
            {
                out.push((
                    span.byte_range.clone(),
                    HighlightStyle {
                        color: Some(rgb_u32_to_hsla(span.rgb)),
                        font_weight: span.bold.then_some(FontWeight::BOLD),
                        font_style: span.italic.then_some(FontStyle::Italic),
                        ..Default::default()
                    },
                ));
            }
        }

        // 2. Search matches on this line
        let search_ranges = self.search_job.find_in_line(text);
        let active_range_on_line = self
            .active_match
            .as_ref()
            .filter(|(l, _)| *l == line_idx)
            .map(|(_, r)| r.clone());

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

        for r in search_ranges {
            if r.end <= text.len() && text.is_char_boundary(r.start) && text.is_char_boundary(r.end)
            {
                let is_active = active_range_on_line.as_ref() == Some(&r);
                out.push((
                    r,
                    HighlightStyle {
                        background_color: Some(if is_active { active_match_bg } else { match_bg }),
                        ..Default::default()
                    },
                ));
            }
        }

        // 3. User text selection (top layer)
        if let Some(sel) = self.selection.line_selection(line_idx, text.len())
            && !sel.is_empty()
            && sel.end <= text.len()
            && text.is_char_boundary(sel.start)
            && text.is_char_boundary(sel.end)
        {
            out.push((
                sel,
                HighlightStyle {
                    background_color: Some(theme_colors.selection),
                    ..Default::default()
                },
            ));
        }

        out
    }
}

impl Render for TextViewport {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Notify split-view scroll listener if top line changed since last render.
        let top_line = self.top_visible_line();
        if top_line != self.last_reported_top_line {
            self.last_reported_top_line = top_line;
            if let Some(cb) = &self.on_scroll_callback {
                cb(top_line, window, cx);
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
        let word_wrap = self.word_wrap;
        let show_line_numbers = self.show_line_numbers;
        let wrap_cols = self.max_wrap_cols();

        let view_entity = cx.entity().clone();
        let bg = colors.background;
        let fg = colors.foreground;
        let muted_fg = colors.muted_foreground;
        let border = colors.border;
        let active_bg = colors.list_active.opacity(0.35);
        let flash_bg = colors.accent.opacity(0.28);
        let gutter_bg = colors.background;

        div()
            .id(self.id.clone())
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .bg(bg)
            .text_color(fg)
            .font_family(mono_font)
            .text_size(font_size)
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_mouse_down))
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .child(
                // Capture viewport bounds for mouse-to-line hit testing.
                gpui::canvas(
                    {
                        let view_entity = view_entity.clone();
                        move |bounds, _window, cx| {
                            view_entity.update(cx, |this, _| {
                                this.last_viewport_bounds = bounds;
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                uniform_list("gmtext-lines", total_lines, move |range, _window, cx| {
                    let this = view_entity.read(cx);
                    let mut rows = Vec::with_capacity(range.len());
                    for line_idx in range {
                        let decoded = this.doc.read_line(line_idx);
                        let (line_text, truncated) = match decoded {
                            Some(d) => (d.text, d.truncated),
                            None => (String::new(), false),
                        };

                        let is_active = line_idx == this.active_line;
                        let is_flashed = this.flash_line.is_some_and(|(fl, _)| fl == line_idx);

                        let display_text = if word_wrap && line_text.chars().count() > wrap_cols {
                            wrap_for_uniform_row(&line_text, wrap_cols)
                        } else {
                            line_text.clone()
                        };

                        let highlights = if !word_wrap || display_text == line_text {
                            this.build_line_highlights(line_idx, &display_text, is_dark, &colors)
                        } else {
                            Vec::new()
                        };

                        let mut row = div()
                            .id(line_idx)
                            .w_full()
                            .when(!word_wrap, |d| d.h(row_h))
                            .when(word_wrap, |d| d.min_h(row_h))
                            .flex()
                            .items_start()
                            .when(is_flashed, |d| d.bg(flash_bg))
                            .when(!is_flashed && is_active, |d| d.bg(active_bg));

                        if show_line_numbers {
                            row = row.child(
                                div()
                                    .w(gutter_w)
                                    .flex_shrink_0()
                                    .pr_3()
                                    .pl_2()
                                    .h(row_h)
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .bg(gutter_bg)
                                    .border_r_1()
                                    .border_color(border.opacity(0.45))
                                    .text_size(px((this.font_size * 0.85).max(11.0)))
                                    .text_color(if is_active { fg } else { muted_fg.opacity(0.7) })
                                    .child(format!("{}", line_idx + 1)),
                            );
                        }

                        let text_el = if highlights.is_empty() {
                            div()
                                .flex_1()
                                .when(word_wrap, |d| d.min_w_0())
                                .when(!word_wrap, |d| d.flex_shrink_0().whitespace_nowrap())
                                .pl_3()
                                .pr_6()
                                .line_height(row_h)
                                .child(SharedString::from(display_text))
                                .into_any_element()
                        } else {
                            div()
                                .flex_1()
                                .when(word_wrap, |d| d.min_w_0())
                                .when(!word_wrap, |d| d.flex_shrink_0().whitespace_nowrap())
                                .pl_3()
                                .pr_6()
                                .line_height(row_h)
                                .child(
                                    StyledText::new(SharedString::from(display_text))
                                        .with_highlights(highlights),
                                )
                                .into_any_element()
                        };

                        row = row.child(text_el);

                        if truncated {
                            row = row.child(
                                div()
                                    .flex_shrink_0()
                                    .px_2()
                                    .mr_3()
                                    .my_auto()
                                    .rounded_sm()
                                    .bg(colors.warning.opacity(0.2))
                                    .text_color(colors.warning)
                                    .text_size(px(11.0))
                                    .child(this.truncated_badge.clone()),
                            );
                        }

                        rows.push(row);
                    }
                    rows
                })
                .size_full()
                .with_horizontal_sizing_behavior(if word_wrap {
                    ListHorizontalSizingBehavior::FitList
                } else {
                    ListHorizontalSizingBehavior::Unconstrained
                })
                .track_scroll(&self.scroll_handle),
            )
            .vertical_scrollbar(&self.scroll_handle)
            .when(!word_wrap, |d| d.horizontal_scrollbar(&self.scroll_handle))
    }
}

/// Inserts soft line breaks into a line when word-wrap is enabled so `uniform_list`
/// keeps O(1) virtualized height estimation while still showing wrapped text cleanly.
fn wrap_for_uniform_row(text: &str, max_cols: usize) -> String {
    if max_cols == 0 || text.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut col = 0usize;
    for ch in text.chars() {
        let w = unicode_width::UnicodeWidthChar::width(ch)
            .unwrap_or(1)
            .max(1);
        if col + w > max_cols && col > 0 {
            out.push('\n');
            col = 0;
        }
        out.push(ch);
        col += w;
    }
    out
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

fn rgb_u32_to_hsla(rgb: u32) -> Hsla {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    Hsla::from(Rgba { r, g, b, a: 1.0 })
}
