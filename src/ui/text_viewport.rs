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
    App, Bounds, ClipboardItem, Context, CursorStyle, DispatchPhase, ElementId, Entity,
    FocusHandle, Focusable, FontStyle, FontWeight, HighlightStyle, Hsla, InteractiveElement,
    IntoElement, ListAlignment, ListHorizontalSizingBehavior, ListOffset, ListState, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, Rgba,
    ScrollEvent, ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled, StyledText,
    Task, TextLayout, UniformListScrollHandle, Window, div, prelude::FluentBuilder as _, px,
    uniform_list,
};
use gpui_component::ActiveTheme as _;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::tooltip::Tooltip;
use lru::LruCache;

use crate::actions::{
    CopySelection, MoveLineDown, MoveLineUp, NextBookmark, PageDown, PageUp, PrevBookmark,
    ScrollToBottom, ScrollToTop, SelectAll, ToggleBookmark, ZoomIn, ZoomOut,
};
use crate::bookmarks::SharedBookmarks;
use crate::engine::{
    DecodedLine, Document, LineSpan, SearchJob, TextPosition, TextSelection, ViewportHighlighter,
    floor_char_boundary, word_range_at,
};
use crate::i18n::{Locale, strings};
use crate::ui::virtual_scrollbar::ProportionalListScrollHandle;

/// Up to 200k lines use 1-line items in `gpui::list`; larger files automatically
/// chunk lines into multi-line `gpui::list` items so word-wrap works on any file size.
pub const WRAP_LIST_MAX_LINES: usize = 200_000;
const WRAP_TARGET_CHUNKS: usize = 100_000;
const WRAP_MAX_CHUNK_LINES: usize = 128;

/// Computes how many logical lines each `gpui::list` item should bundle in wrap mode.
pub const fn compute_wrap_chunk_size(total_lines: usize) -> usize {
    if total_lines <= WRAP_LIST_MAX_LINES {
        1
    } else {
        let chunk = total_lines.div_ceil(WRAP_TARGET_CHUNKS);
        if chunk < 2 {
            2
        } else if chunk > WRAP_MAX_CHUNK_LINES {
            WRAP_MAX_CHUNK_LINES
        } else {
            chunk
        }
    }
}

const DECODED_CACHE_CAP: usize = 256;
const SEARCH_CACHE_CAP: usize = 256;

type CopyFeedbackCallback = Box<dyn Fn(usize, bool, &mut Window, &mut App) + 'static>;
type ScrollLineCallback = Box<dyn Fn(usize, &mut Window, &mut App) + 'static>;
type ActiveLineCallback = Box<dyn Fn(usize, &mut Window, &mut App) + 'static>;
type ContextMenuCallback = Box<dyn Fn(Point<Pixels>, bool, &mut Window, &mut App) + 'static>;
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
    pub locale: Locale,
}

/// Virtualized text viewport entity.
pub struct TextViewport {
    id: ElementId,
    doc: Arc<Document>,
    highlighter: Arc<ViewportHighlighter>,
    scroll_handle: UniformListScrollHandle,
    wrap_list_state: Option<ListState>,
    wrap_list_synced_items: usize,
    wrap_chunk_size: usize,
    focus_handle: FocusHandle,
    font_size: f32,
    line_height_ratio: f32,
    word_wrap: bool,
    show_line_numbers: bool,
    locale: Locale,
    selection: TextSelection,
    dragging: bool,
    /// Set while a drag started on the line-number gutter: whole lines are selected.
    line_drag_anchor: Option<usize>,
    /// Line whose gutter dot is revealed by the pointer (VSCode-like bookmark affordance).
    hovered_gutter_line: Option<usize>,
    drag_pointer_pos: Option<Point<Pixels>>,
    drag_scroll_task: Option<Task<()>>,
    active_line: usize,
    flash_line: Option<(usize, Instant)>,
    bookmarks: SharedBookmarks,
    last_viewport_bounds: Rc<Cell<Bounds<Pixels>>>,
    rendered_rows: Rc<RefCell<Vec<RenderedLineLayout>>>,
    decoded_cache: RefCell<LruCache<usize, Arc<DecodedLine>>>,
    search_cache: SearchLineCache,
    search_job: SearchJob,
    search_version: u64,
    active_match: Option<(usize, Range<usize>)>,
    on_copy_feedback: Option<CopyFeedbackCallback>,
    on_scroll_callback: Option<ScrollLineCallback>,
    on_active_line_callback: Option<ActiveLineCallback>,
    on_context_menu: Option<ContextMenuCallback>,
    last_reported_top_line: usize,
    last_reported_active_line: usize,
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
        bookmarks: SharedBookmarks,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = ElementId::Name(format!("text-viewport-{}", cx.entity_id()).into());
        let mut tv = Self {
            id,
            doc,
            highlighter,
            scroll_handle: UniformListScrollHandle::new(),
            wrap_list_state: None,
            wrap_list_synced_items: 0,
            wrap_chunk_size: 1,
            focus_handle: cx.focus_handle(),
            font_size: prefs.font_size,
            line_height_ratio: prefs.line_height_ratio,
            word_wrap: prefs.word_wrap,
            show_line_numbers: prefs.show_line_numbers,
            locale: prefs.locale,
            selection: TextSelection::default(),
            dragging: false,
            line_drag_anchor: None,
            hovered_gutter_line: None,
            drag_pointer_pos: None,
            drag_scroll_task: None,
            active_line: 0,
            flash_line: None,
            bookmarks,
            last_viewport_bounds: Rc::new(Cell::new(Bounds::default())),
            rendered_rows: Rc::new(RefCell::new(Vec::new())),
            decoded_cache: RefCell::new(LruCache::new(
                NonZeroUsize::new(DECODED_CACHE_CAP).unwrap(),
            )),
            search_cache: RefCell::new(LruCache::new(NonZeroUsize::new(SEARCH_CACHE_CAP).unwrap())),
            search_job: SearchJob::empty(),
            search_version: 0,
            active_match: None,
            on_copy_feedback: None,
            on_scroll_callback: None,
            on_active_line_callback: None,
            on_context_menu: None,
            last_reported_top_line: 0,
            last_reported_active_line: 0,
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
        self.stop_dragging();
        self.active_line = 0;
        self.flash_line = None;
        self.last_reported_top_line = 0;
        self.last_reported_active_line = 0;
        self.wrap_list_state = None;
        self.wrap_list_synced_items = 0;
        self.wrap_chunk_size = 1;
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
        self.locale = prefs.locale;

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

    pub fn set_highlighter(
        &mut self,
        highlighter: Arc<ViewportHighlighter>,
        cx: &mut Context<Self>,
    ) {
        self.highlighter = highlighter;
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

    pub fn set_on_context_menu(
        &mut self,
        cb: impl Fn(Point<Pixels>, bool, &mut Window, &mut App) + 'static,
    ) {
        self.on_context_menu = Some(Box::new(cb));
    }

    pub fn active_line(&self) -> usize {
        self.active_line
    }

    /// Huge-file word-wrap skipping is not implemented.
    ///
    /// This stays false so the status bar never shows the unused
    /// "换行: 超大文件跳过" label. Oversized lines are segmented instead,
    /// and wrap lays out those segments.
    pub fn is_wrap_capped(&self) -> bool {
        false
    }

    #[inline]
    fn use_wrap_list(&self) -> bool {
        self.word_wrap
    }

    fn sync_wrap_list_state(&mut self, preserve_top: Option<usize>) {
        if !self.use_wrap_list() {
            self.wrap_list_state = None;
            self.wrap_list_synced_items = 0;
            self.wrap_chunk_size = 1;
            return;
        }
        let total_lines = self.doc.total_lines().max(1);
        let new_chunk = compute_wrap_chunk_size(total_lines);
        let new_items = total_lines.div_ceil(new_chunk).max(1);
        if let Some(state) = &self.wrap_list_state {
            if new_chunk != self.wrap_chunk_size || new_items < self.wrap_list_synced_items {
                let prev_line = preserve_top.unwrap_or_else(|| self.top_visible_line());
                state.reset(new_items);
                self.wrap_chunk_size = new_chunk;
                self.wrap_list_synced_items = new_items;
                let target_item = (prev_line / new_chunk).min(new_items - 1);
                if target_item > 0 {
                    state.scroll_to(ListOffset {
                        item_ix: target_item,
                        offset_in_item: px(0.),
                    });
                }
                return;
            }
            if new_items > self.wrap_list_synced_items {
                let old = self.wrap_list_synced_items;
                state.splice(old..old, new_items - old);
                self.wrap_list_synced_items = new_items;
            }
            if let Some(top) = preserve_top {
                let target_item = (top / new_chunk).min(new_items - 1);
                state.scroll_to(ListOffset {
                    item_ix: target_item,
                    offset_in_item: px(0.),
                });
            }
        } else {
            let state = ListState::new(new_items, ListAlignment::Top, px(240.0));
            let target_item = (preserve_top.unwrap_or(0) / new_chunk).min(new_items - 1);
            if target_item > 0 {
                state.scroll_to(ListOffset {
                    item_ix: target_item,
                    offset_in_item: px(0.),
                });
            }
            self.wrap_list_state = Some(state);
            self.wrap_chunk_size = new_chunk;
            self.wrap_list_synced_items = new_items;
        }
    }

    pub fn top_visible_line(&self) -> usize {
        let max_line = self.doc.total_lines().saturating_sub(1);
        if let Some(state) = &self.wrap_list_state {
            let item_ix = state.logical_scroll_top().item_ix;
            return item_ix
                .saturating_mul(self.wrap_chunk_size.max(1))
                .min(max_line);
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
            self.last_reported_active_line = clamped;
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
            let item_ix = clamped / self.wrap_chunk_size.max(1);
            if matches!(strategy, ScrollStrategy::Bottom) && clamped == max_line {
                state.scroll_to(ListOffset {
                    item_ix: self.wrap_list_synced_items,
                    offset_in_item: px(0.),
                });
            } else if matches!(strategy, ScrollStrategy::Top)
                || state.bounds_for_item(item_ix).is_none()
            {
                state.scroll_to(ListOffset {
                    item_ix,
                    offset_in_item: px(0.),
                });
            } else {
                state.scroll_to_reveal_item(item_ix);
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
            self.last_reported_active_line = clamped;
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
        px((digits.max(4) as f32 * char_w + 40.0).ceil())
    }

    #[inline]
    fn approx_char_width(&self) -> f32 {
        (self.font_size * 0.60).max(6.0)
    }

    fn line_byte_len(&self, line: usize) -> usize {
        self.get_cached_line(line)
            .map(|l| l.text.len())
            .unwrap_or(0)
    }

    /// Whether `x` (window coordinates) falls in the line-number gutter column.
    fn is_over_gutter(&self, x: Pixels) -> bool {
        let bounds = self.last_viewport_bounds.get();
        bounds.size.width > px(0.0) && x - bounds.origin.x < self.gutter_width()
    }

    /// Moves the drag head, extending whole lines when the drag began on the gutter.
    /// Returns whether the selection changed.
    fn extend_selection_to(&mut self, pos: TextPosition) -> bool {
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

    fn stop_dragging(&mut self) {
        self.dragging = false;
        self.line_drag_anchor = None;
        self.drag_pointer_pos = None;
        self.drag_scroll_task = None;
    }

    fn drag_scroll_delta_px(pos_y: f32, bounds_top: f32, bounds_bottom: f32) -> f32 {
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

    fn start_drag_scroll_task(&mut self, cx: &mut Context<Self>) {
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

    fn scroll_pixels(&self, delta_px: f32) {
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

    fn update_drag_selection_at(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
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

    fn tick_drag_autoscroll(&mut self, cx: &mut Context<Self>) -> bool {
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

    fn handle_mouse_move(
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

    fn handle_mouse_up(
        &mut self,
        _ev: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.stop_dragging();
    }

    fn handle_right_mouse_down(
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

    pub fn toggle_bookmark(&mut self, cx: &mut Context<Self>) {
        self.toggle_bookmark_at(self.active_line, cx);
    }

    pub fn toggle_bookmark_at(&mut self, line: usize, cx: &mut Context<Self>) {
        let clamped = line.min(self.doc.total_lines().saturating_sub(1));
        self.bookmarks.borrow_mut().toggle(self.doc.path(), clamped);
        cx.notify();
    }

    fn act_toggle_bookmark(
        &mut self,
        _: &ToggleBookmark,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_bookmark(cx);
    }

    pub fn next_bookmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = {
            let store = self.bookmarks.borrow();
            store.next(self.doc.path(), self.active_line)
        };
        if let Some(line) = target {
            self.scroll_to_line(line, ScrollStrategy::Center, true, Some(window), cx);
        }
    }

    fn act_next_bookmark(&mut self, _: &NextBookmark, window: &mut Window, cx: &mut Context<Self>) {
        self.next_bookmark(window, cx);
    }

    pub fn prev_bookmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = {
            let store = self.bookmarks.borrow();
            store.prev(self.doc.path(), self.active_line)
        };
        if let Some(line) = target {
            self.scroll_to_line(line, ScrollStrategy::Center, true, Some(window), cx);
        }
    }

    fn act_prev_bookmark(&mut self, _: &PrevBookmark, window: &mut Window, cx: &mut Context<Self>) {
        self.prev_bookmark(window, cx);
    }

    fn build_line_highlights(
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
    fn render_line_row(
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

    fn estimated_wrap_chunk_height(&self) -> f32 {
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
                        this.highlighter
                            .highlight_range(&this.doc, start..end, is_dark);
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

/// Whole-line selection spanning `anchor` and `current`, covering every touched line
/// fully in either drag direction.
fn whole_line_selection(
    anchor: usize,
    current: usize,
    line_len: impl Fn(usize) -> usize,
) -> TextSelection {
    let (first, last) = (anchor.min(current), anchor.max(current));
    TextSelection::new(
        TextPosition::new(first, 0),
        TextPosition::new(last, line_len(last)),
    )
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
fn merge_line_highlights(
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

#[cfg(test)]
mod tests {
    use super::{
        TextViewport, WRAP_LIST_MAX_LINES, WRAP_MAX_CHUNK_LINES, compute_wrap_chunk_size,
        merge_line_highlights, whole_line_selection,
    };
    use crate::engine::{LineSpan, TextPosition, TextSelection};
    use gpui::{Hsla, Rgba};

    #[test]
    fn wrap_chunk_size_scales_for_huge_files() {
        assert_eq!(compute_wrap_chunk_size(1), 1);
        assert_eq!(compute_wrap_chunk_size(200_000), 1);
        assert_eq!(compute_wrap_chunk_size(200_001), 3);
        assert_eq!(compute_wrap_chunk_size(1_000_000), 10);
        assert_eq!(compute_wrap_chunk_size(20_000_000), 128);
    }

    #[test]
    fn segmented_huge_lines_stay_inside_normal_wrap_chunks() {
        // A tens-of-MB physical line becomes a few thousand virtual lines,
        // each at most 16 KB, so wrap keeps one list item per segment.
        let segments = (40 * 1024 * 1024) / (16 * 1024);
        assert!(segments > 1_000);
        assert!(segments < WRAP_LIST_MAX_LINES);
        assert_eq!(compute_wrap_chunk_size(segments), 1);

        let millions = 5_000_000;
        let chunk = compute_wrap_chunk_size(millions);
        assert!(chunk >= 2);
        assert!(chunk <= WRAP_MAX_CHUNK_LINES);
    }

    #[test]
    fn gutter_drag_selects_every_touched_line_in_both_directions() {
        let lens = |line: usize| [3usize, 0, 5][line];
        let down = whole_line_selection(0, 2, lens);
        assert_eq!(
            down,
            TextSelection::new(TextPosition::new(0, 0), TextPosition::new(2, 5))
        );
        assert_eq!(down.line_selection(0, 3), Some(0..3));
        assert_eq!(down.line_selection(2, 5), Some(0..5));
        assert_eq!(whole_line_selection(2, 0, lens), down);
        assert_eq!(whole_line_selection(1, 1, lens).line_selection(1, 0), None);
    }

    #[test]
    fn merge_line_highlights_flattens_overlaps_and_preserves_syntax_plus_selection() {
        let line = "fn 测试(value: usize) {}";
        let fn_end = "fn".len();
        let val_start = line.find("value").unwrap();
        let val_end = val_start + "value".len();

        let syntax = vec![
            LineSpan {
                byte_range: 0..fn_end,
                rgb: 0x569CD6,
                bold: true,
                italic: false,
            },
            LineSpan {
                byte_range: val_start..val_end,
                rgb: 0x9CDCFE,
                bold: false,
                italic: false,
            },
        ];
        let search_range = val_start..val_end;
        let search = std::slice::from_ref(&search_range);
        let sel_start = 1; // inside "fn"
        let sel_end = val_start + 3; // partial overlap inside "value"
        let match_bg = Hsla::from(Rgba {
            r: 0.9,
            g: 0.7,
            b: 0.1,
            a: 0.3,
        });
        let active_bg = Hsla::from(Rgba {
            r: 1.0,
            g: 0.5,
            b: 0.1,
            a: 0.5,
        });
        let sel_bg = Hsla::from(Rgba {
            r: 0.2,
            g: 0.4,
            b: 0.8,
            a: 0.4,
        });

        let merged = merge_line_highlights(
            line,
            &syntax,
            search,
            None,
            Some(sel_start..sel_end),
            match_bg,
            active_bg,
            sel_bg,
        );

        // Strictly sorted and non-overlapping
        for w in merged.windows(2) {
            assert!(w[0].0.end <= w[1].0.start, "overlapping ranges: {w:?}");
        }
        assert!(
            merged
                .iter()
                .all(|(r, _)| r.start < r.end && r.end <= line.len())
        );

        // Slice [1..fn_end] keeps syntax foreground + gets selection background
        let selected_fn = merged
            .iter()
            .find(|(r, _)| *r == (1..fn_end))
            .expect("split syntax slice missing");
        assert!(selected_fn.1.color.is_some());
        assert_eq!(selected_fn.1.background_color, Some(sel_bg));

        // Tail of search after selection keeps search background + syntax foreground
        let tail_search = merged
            .iter()
            .find(|(r, _)| *r == (sel_end..val_end))
            .expect("tail search slice missing");
        assert!(tail_search.1.color.is_some());
        assert_eq!(tail_search.1.background_color, Some(match_bg));
    }

    #[test]
    fn drag_scroll_delta_accelerates_above_and_below_edge() {
        assert_eq!(TextViewport::drag_scroll_delta_px(300.0, 100.0, 600.0), 0.0);
        let up_edge = TextViewport::drag_scroll_delta_px(110.0, 100.0, 600.0);
        let up_far = TextViewport::drag_scroll_delta_px(20.0, 100.0, 600.0);
        assert!(up_far < up_edge && up_edge < 0.0);

        let down_edge = TextViewport::drag_scroll_delta_px(590.0, 100.0, 600.0);
        let down_far = TextViewport::drag_scroll_delta_px(720.0, 100.0, 600.0);
        assert!(down_far > down_edge && down_edge > 0.0);
    }
}
