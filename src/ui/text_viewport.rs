//! Virtualized high-performance text viewport (`TextViewport`).
//!
//! - Uses `gpui::uniform_list` in non-wrap mode for O(1) rendering even on 100M+ line files,
//!   and `gpui::list` (`ListState`) in word-wrap mode for overlap-free dynamic wrapping with
//!   full syntax, search, and selection highlights preserved.
//! - Uses prepainted `TextLayout` hit-testing (`index_for_position`) for pixel-accurate CJK +
//!   Latin cursor/selection placement, plus drag auto-scroll and keyboard navigation.
//! - Applies batched LRU syntax highlighting, decoded-line caching, and line-level search caching.

use std::cell::{Cell, RefCell};
use std::num::NonZeroUsize;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, FocusHandle, Focusable, FontStyle,
    FontWeight, HighlightStyle, Hsla, InteractiveElement, IntoElement, ListAlignment,
    ListHorizontalSizingBehavior, ListOffset, ListState, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, Rgba, ScrollEvent,
    ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled, StyledText, TextLayout,
    UniformListScrollHandle, Window, div, prelude::FluentBuilder as _, px, uniform_list,
};
use gpui_component::ActiveTheme as _;
use gpui_component::scroll::ScrollableElement as _;
use lru::LruCache;

use crate::actions::{
    CopySelection, MoveLineDown, MoveLineUp, PageDown, PageUp, ScrollToBottom, ScrollToTop,
    SelectAll, ZoomIn, ZoomOut,
};
use crate::engine::{
    DecodedLine, Document, SearchJob, TextPosition, TextSelection, ViewportHighlighter,
    floor_char_boundary, word_range_at,
};

/// Upper line-count threshold for variable-height native GPUI word-wrap (`gpui::list`).
/// Files larger than this keep constant-height O(1) `uniform_list` so 100M-line logs stay instant.
pub const WRAP_LIST_MAX_LINES: usize = 200_000;

const DECODED_CACHE_CAP: usize = 256;
const SEARCH_CACHE_CAP: usize = 256;

type CopyFeedbackCallback = Box<dyn Fn(usize, bool, &mut Window, &mut App) + 'static>;
type ScrollLineCallback = Box<dyn Fn(usize, &mut Window, &mut App) + 'static>;
type ActiveLineCallback = Box<dyn Fn(usize, &mut Window, &mut App) + 'static>;
type SearchLineCache = RefCell<LruCache<(u64, usize), Arc<Vec<Range<usize>>>>>;

#[derive(Clone)]
struct RenderedLineLayout {
    line_idx: usize,
    text_len: usize,
    text_layout: Option<TextLayout>,
    prepainted_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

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
    wrap_list_state: Option<ListState>,
    wrap_list_synced_lines: usize,
    focus_handle: FocusHandle,
    font_size: f32,
    line_height_ratio: f32,
    word_wrap: bool,
    show_line_numbers: bool,
    selection: TextSelection,
    dragging: bool,
    active_line: usize,
    flash_line: Option<(usize, Instant)>,
    last_viewport_bounds: Rc<Cell<Bounds<Pixels>>>,
    rendered_rows: Rc<RefCell<Vec<RenderedLineLayout>>>,
    decoded_cache: RefCell<LruCache<usize, Arc<DecodedLine>>>,
    search_cache: SearchLineCache,
    search_job: SearchJob,
    search_version: u64,
    active_match: Option<(usize, Range<usize>)>,
    truncated_badge: SharedString,
    on_copy_feedback: Option<CopyFeedbackCallback>,
    on_scroll_callback: Option<ScrollLineCallback>,
    on_active_line_callback: Option<ActiveLineCallback>,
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
        let mut tv = Self {
            id,
            doc,
            highlighter,
            scroll_handle: UniformListScrollHandle::new(),
            wrap_list_state: None,
            wrap_list_synced_lines: 0,
            focus_handle: cx.focus_handle(),
            font_size: prefs.font_size,
            line_height_ratio: prefs.line_height_ratio,
            word_wrap: prefs.word_wrap,
            show_line_numbers: prefs.show_line_numbers,
            selection: TextSelection::default(),
            dragging: false,
            active_line: 0,
            flash_line: None,
            last_viewport_bounds: Rc::new(Cell::new(Bounds::default())),
            rendered_rows: Rc::new(RefCell::new(Vec::new())),
            decoded_cache: RefCell::new(LruCache::new(
                NonZeroUsize::new(DECODED_CACHE_CAP).unwrap(),
            )),
            search_cache: RefCell::new(LruCache::new(NonZeroUsize::new(SEARCH_CACHE_CAP).unwrap())),
            search_job: SearchJob::empty(),
            search_version: 0,
            active_match: None,
            truncated_badge: prefs.truncated_badge,
            on_copy_feedback: None,
            on_scroll_callback: None,
            on_active_line_callback: None,
            last_reported_top_line: 0,
        };
        tv.sync_wrap_list_state(None);
        tv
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
        self.flash_line = None;
        self.last_reported_top_line = 0;
        self.wrap_list_state = None;
        self.wrap_list_synced_lines = 0;
        self.clear_caches();
        self.sync_wrap_list_state(Some(0));
        self.scroll_handle.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    pub fn clear_caches(&mut self) {
        self.decoded_cache.borrow_mut().clear();
        self.search_cache.borrow_mut().clear();
        self.highlighter.clear_cache();
        self.rendered_rows.borrow_mut().clear();
    }

    pub fn set_preferences(&mut self, prefs: TextViewportPrefs, cx: &mut Context<Self>) {
        let prev_top = self.top_visible_line();
        let wrap_changed = self.word_wrap != prefs.word_wrap;
        let typography_changed = (self.font_size - prefs.font_size).abs() > f32::EPSILON
            || (self.line_height_ratio - prefs.line_height_ratio).abs() > f32::EPSILON;
        self.font_size = prefs.font_size;
        self.line_height_ratio = prefs.line_height_ratio;
        self.word_wrap = prefs.word_wrap;
        self.show_line_numbers = prefs.show_line_numbers;
        self.truncated_badge = prefs.truncated_badge;

        if wrap_changed || (typography_changed && self.word_wrap) {
            self.sync_wrap_list_state(Some(prev_top));
            if !self.use_wrap_list() {
                self.scroll_handle
                    .scroll_to_item(prev_top, ScrollStrategy::Top);
            }
        }
        cx.notify();
    }

    pub fn set_search_state(
        &mut self,
        job: SearchJob,
        active_match: Option<(usize, Range<usize>)>,
        cx: &mut Context<Self>,
    ) {
        self.search_job = job;
        self.search_version = self.search_version.wrapping_add(1);
        self.search_cache.borrow_mut().clear();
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

    pub fn set_on_active_line_change(
        &mut self,
        cb: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) {
        self.on_active_line_callback = Some(Box::new(cb));
    }

    pub fn active_line(&self) -> usize {
        self.active_line
    }

    pub fn is_wrap_capped(&self) -> bool {
        self.word_wrap && self.doc.total_lines() > WRAP_LIST_MAX_LINES
    }

    #[inline]
    fn use_wrap_list(&self) -> bool {
        self.word_wrap && self.doc.total_lines() <= WRAP_LIST_MAX_LINES
    }

    fn sync_wrap_list_state(&mut self, preserve_top: Option<usize>) {
        if !self.use_wrap_list() {
            self.wrap_list_state = None;
            self.wrap_list_synced_lines = 0;
            return;
        }
        let total = self.doc.total_lines().max(1);
        if let Some(state) = &self.wrap_list_state {
            if total > self.wrap_list_synced_lines {
                let old = self.wrap_list_synced_lines;
                state.splice(old..old, total - old);
                self.wrap_list_synced_lines = total;
            } else if total < self.wrap_list_synced_lines {
                state.reset(total);
                self.wrap_list_synced_lines = total;
            }
            if let Some(top) = preserve_top {
                state.scroll_to(ListOffset {
                    item_ix: top.min(total - 1),
                    offset_in_item: px(0.),
                });
            }
        } else {
            let state = ListState::new(total, ListAlignment::Top, px(240.0));
            let target = preserve_top.unwrap_or(0).min(total - 1);
            if target > 0 {
                state.scroll_to(ListOffset {
                    item_ix: target,
                    offset_in_item: px(0.),
                });
            }
            self.wrap_list_state = Some(state);
            self.wrap_list_synced_lines = total;
        }
    }

    pub fn top_visible_line(&self) -> usize {
        let max_line = self.doc.total_lines().saturating_sub(1);
        if let Some(state) = &self.wrap_list_state {
            return state.logical_scroll_top().item_ix.min(max_line);
        }
        let state = self.scroll_handle.0.borrow();
        let line_h = self.row_height();
        let offset_y = (-state.base_handle.offset().y).max(px(0.));
        let row_idx = (f32::from(offset_y) / f32::from(line_h)).floor() as usize;
        row_idx.min(max_line)
    }

    fn set_active_line(&mut self, new_line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let clamped = new_line.min(self.doc.total_lines().saturating_sub(1));
        if clamped != self.active_line {
            self.active_line = clamped;
            if let Some(cb) = &self.on_active_line_callback {
                cb(clamped, window, cx);
            }
        }
    }

    /// Scrolls smoothly to 0-based `line_idx` and optionally flashes the line briefly.
    pub fn scroll_to_line(
        &mut self,
        line_idx: usize,
        strategy: ScrollStrategy,
        flash: bool,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let max_line = self.doc.total_lines().saturating_sub(1);
        let clamped = line_idx.min(max_line);
        let changed = self.active_line != clamped;
        self.active_line = clamped;
        if flash {
            self.flash_line = Some((clamped, Instant::now()));
        }
        if let Some(state) = &self.wrap_list_state {
            match strategy {
                ScrollStrategy::Top => state.scroll_to(ListOffset {
                    item_ix: clamped,
                    offset_in_item: px(0.),
                }),
                _ => state.scroll_to_reveal_item(clamped),
            }
        } else {
            self.scroll_handle.scroll_to_item(clamped, strategy);
        }
        // Defer: callers inside a TabSession update (goto, outline, scroll sync)
        // cannot re-enter TabSession from this callback.
        if changed
            && let Some(w) = window
            && self.on_active_line_callback.is_some()
        {
            let entity = cx.entity().clone();
            w.defer(cx, move |window, cx| {
                entity.update(cx, |this, cx| {
                    if let Some(cb) = &this.on_active_line_callback {
                        cb(clamped, window, cx);
                    }
                });
            });
        }
        cx.notify();
    }

    /// Copies the active selection (or current line if empty) to the system clipboard.
    pub fn copy_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, capped) = if self.selection.is_empty() {
            match self.get_cached_line(self.active_line) {
                Some(line) => (line.text.clone(), false),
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
        // Defer: copy_selection is called from inside a TabSession update.
        if self.on_copy_feedback.is_some() {
            let entity = cx.entity().clone();
            window.defer(cx, move |window, cx| {
                entity.update(cx, |this, cx| {
                    if let Some(cb) = &this.on_copy_feedback {
                        cb(len, capped, window, cx);
                    }
                });
            });
        }
    }

    /// Selects the full document range (copying later enforces the 32 MB safety cap).
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let last_line = self.doc.total_lines().saturating_sub(1);
        let last_col = self
            .get_cached_line(last_line)
            .map(|l| l.text.len())
            .unwrap_or(0);
        self.selection = TextSelection::new(
            TextPosition::new(0, 0),
            TextPosition::new(last_line, last_col),
        );
        cx.notify();
    }

    fn get_cached_line(&self, line_idx: usize) -> Option<Arc<DecodedLine>> {
        if let Some(hit) = self.decoded_cache.borrow_mut().get(&line_idx) {
            return Some(Arc::clone(hit));
        }
        let decoded = Arc::new(self.doc.read_line(line_idx)?);
        self.decoded_cache
            .borrow_mut()
            .put(line_idx, Arc::clone(&decoded));
        Some(decoded)
    }

    fn find_search_ranges_cached(&self, line_idx: usize, text: &str) -> Arc<Vec<Range<usize>>> {
        let key = (self.search_version, line_idx);
        if let Some(hit) = self.search_cache.borrow_mut().get(&key) {
            return Arc::clone(hit);
        }
        let ranges = Arc::new(self.search_job.find_in_line(text));
        self.search_cache.borrow_mut().put(key, Arc::clone(&ranges));
        ranges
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

    /// Resolves pixel coordinates to exact `(line, utf8_byte_col)` using prepainted GPUI `TextLayout`s,
    /// falling back to row estimation only if the coordinate lies outside painted rows.
    fn position_from_mouse(&self, pos: Point<Pixels>) -> TextPosition {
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

    fn col_in_rendered_row(&self, row: &RenderedLineLayout, pos: Point<Pixels>) -> TextPosition {
        if row.text_len == 0 {
            return TextPosition::new(row.line_idx, 0);
        }
        let Some(layout) = &row.text_layout else {
            return TextPosition::new(row.line_idx, 0);
        };
        let idx = match layout.index_for_position(pos) {
            Ok(i) | Err(i) => i,
        };
        let clamped = if let Some(line) = self.get_cached_line(row.line_idx) {
            floor_char_boundary(&line.text, idx.min(line.text.len()))
        } else {
            idx.min(row.text_len)
        };
        TextPosition::new(row.line_idx, clamped)
    }

    fn handle_mouse_down(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        let pos = self.position_from_mouse(ev.position);
        self.set_active_line(pos.line, window, cx);

        if ev.click_count >= 3 {
            let line_len = self
                .get_cached_line(pos.line)
                .map(|l| l.text.len())
                .unwrap_or(0);
            self.selection = TextSelection::new(
                TextPosition::new(pos.line, 0),
                TextPosition::new(pos.line, line_len),
            );
            self.dragging = false;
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.dragging || !ev.dragging() {
            return;
        }

        // Edge drag auto-scroll when cursor drags above/below viewport bounds.
        let bounds = self.last_viewport_bounds.get();
        let max_line = self.doc.total_lines().saturating_sub(1);
        if bounds.size.height > px(0.) {
            if ev.position.y < bounds.top() {
                let target = self.top_visible_line().saturating_sub(2);
                self.scroll_to_line(target, ScrollStrategy::Top, false, Some(window), cx);
            } else if ev.position.y > bounds.bottom() {
                let step = (self.top_visible_line() + 2).min(max_line);
                if let Some(state) = &self.wrap_list_state {
                    let tail = (self.active_line + 2).min(max_line);
                    state.scroll_to_reveal_item(tail);
                } else {
                    self.scroll_handle.scroll_to_item(step, ScrollStrategy::Top);
                }
            }
        }

        let pos = self.position_from_mouse(ev.position);
        if pos != self.selection.head {
            self.selection.head = pos;
            self.set_active_line(pos.line, window, cx);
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

    fn handle_scroll_wheel(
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

    fn move_active_by(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let max_line = self.doc.total_lines().saturating_sub(1) as isize;
        let target = (self.active_line as isize + delta).clamp(0, max_line) as usize;
        self.selection = TextSelection::collapsed(TextPosition::new(target, 0));
        self.scroll_to_line(target, ScrollStrategy::Nearest, false, Some(window), cx);
    }

    fn page_stride(&self) -> isize {
        let h = f32::from(self.last_viewport_bounds.get().size.height);
        let row_h = f32::from(self.row_height()).max(1.0);
        if h > row_h {
            ((h / row_h).floor() as isize - 2).max(1)
        } else {
            24
        }
    }

    fn act_copy(&mut self, _: &CopySelection, window: &mut Window, cx: &mut Context<Self>) {
        self.copy_selection(window, cx);
    }

    fn act_select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all(cx);
    }

    fn act_move_up(&mut self, _: &MoveLineUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_active_by(-1, window, cx);
    }

    fn act_move_down(&mut self, _: &MoveLineDown, window: &mut Window, cx: &mut Context<Self>) {
        self.move_active_by(1, window, cx);
    }

    fn act_page_up(&mut self, _: &PageUp, window: &mut Window, cx: &mut Context<Self>) {
        let stride = self.page_stride();
        self.move_active_by(-stride, window, cx);
    }

    fn act_page_down(&mut self, _: &PageDown, window: &mut Window, cx: &mut Context<Self>) {
        let stride = self.page_stride();
        self.move_active_by(stride, window, cx);
    }

    fn act_scroll_top(&mut self, _: &ScrollToTop, window: &mut Window, cx: &mut Context<Self>) {
        self.selection = TextSelection::collapsed(TextPosition::new(0, 0));
        self.scroll_to_line(0, ScrollStrategy::Top, false, Some(window), cx);
    }

    fn act_scroll_bottom(
        &mut self,
        _: &ScrollToBottom,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let last = self.doc.total_lines().saturating_sub(1);
        self.selection = TextSelection::collapsed(TextPosition::new(last, 0));
        self.scroll_to_line(last, ScrollStrategy::Bottom, false, Some(window), cx);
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

        // 2. Search matches on this line (cached per query generation + line)
        let search_ranges = self.find_search_ranges_cached(line_idx, text);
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

        for r in search_ranges.iter() {
            if r.end <= text.len() && text.is_char_boundary(r.start) && text.is_char_boundary(r.end)
            {
                let is_active = active_range_on_line.as_ref() == Some(r);
                out.push((
                    r.clone(),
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

    fn render_line_row(
        &self,
        line_idx: usize,
        row_h: Pixels,
        gutter_w: Pixels,
        is_dark: bool,
        colors: &gpui_component::ThemeColor,
        wrapped: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let decoded = self.get_cached_line(line_idx);
        let (line_text, truncated) = match decoded {
            Some(d) => (d.text.clone(), d.truncated),
            None => (String::new(), false),
        };

        let is_active = line_idx == self.active_line;
        let is_flashed = self.flash_line.is_some_and(|(fl, _)| fl == line_idx);

        let highlights = if line_text.is_empty() {
            Vec::new()
        } else {
            self.build_line_highlights(line_idx, &line_text, is_dark, colors)
        };

        let active_bg = colors.list_active.opacity(0.35);
        let flash_bg = colors.accent.opacity(0.28);

        let mut row = div()
            .id(line_idx)
            .w_full()
            .when(!wrapped, |d| d.h(row_h).overflow_hidden())
            .when(wrapped, |d| d.min_h(row_h))
            .flex()
            .items_start()
            .when(is_flashed, |d| d.bg(flash_bg))
            .when(!is_flashed && is_active, |d| d.bg(active_bg));

        if self.show_line_numbers {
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
                    .bg(colors.background)
                    .border_r_1()
                    .border_color(colors.border.opacity(0.45))
                    .text_size(px((self.font_size * 0.85).max(11.0)))
                    .text_color(if is_active {
                        colors.foreground
                    } else {
                        colors.muted_foreground.opacity(0.7)
                    })
                    .child(format!("{}", line_idx + 1)),
            );
        }

        let prepainted_bounds = Rc::new(Cell::new(None));
        let bounds_writer = Rc::clone(&prepainted_bounds);
        let bounds_canvas = gpui::canvas(
            move |bounds, _window, _cx| {
                bounds_writer.set(Some(bounds));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();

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

        let text_el = div()
            .relative()
            .flex_1()
            .when(wrapped, |d| d.min_w_0())
            .when(!wrapped, |d| d.flex_shrink_0().whitespace_nowrap())
            .pl_3()
            .pr_6()
            .line_height(row_h)
            .child(text_child)
            .child(bounds_canvas);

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
                    .child(self.truncated_badge.clone()),
            );
        }

        row
    }
}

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
            div()
                .size_full()
                .child(
                    gpui::list(list_state.clone(), move |line_idx, _window, cx| {
                        let this = e_list.read(cx);
                        this.render_line_row(line_idx, row_h, gutter_w, is_dark, &colors, true)
                            .into_any_element()
                    })
                    .size_full(),
                )
                .vertical_scrollbar(&list_state)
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
                                line_idx, row_h, gutter_w, is_dark, &colors, false,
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
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_scroll(cx.listener(Self::handle_scroll_wheel))
            .on_action(cx.listener(Self::act_copy))
            .on_action(cx.listener(Self::act_select_all))
            .on_action(cx.listener(Self::act_move_up))
            .on_action(cx.listener(Self::act_move_down))
            .on_action(cx.listener(Self::act_page_up))
            .on_action(cx.listener(Self::act_page_down))
            .on_action(cx.listener(Self::act_scroll_top))
            .on_action(cx.listener(Self::act_scroll_bottom))
            .child(
                // Capture viewport bounds without calling `entity.update` each frame.
                gpui::canvas(
                    move |bounds, _window, _cx| {
                        bounds_cell.set(bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(list_body)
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

fn rgb_u32_to_hsla(rgb: u32) -> Hsla {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    Hsla::from(Rgba { r, g, b, a: 1.0 })
}
