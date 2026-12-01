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
use crate::ui::common::virtual_scrollbar::ProportionalListScrollHandle;

mod mouse;
mod render;
mod row;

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
type BookmarksChangedCallback = Box<dyn Fn(&mut App) + 'static>;
type SearchLineCache = RefCell<LruCache<(u64, usize), Arc<Vec<Range<usize>>>>>;

#[derive(Clone)]
struct RenderedLineLayout {
    line_idx: usize,
    byte_offset: usize,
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
    bookmark_key: String,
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
    on_bookmarks_changed: Option<BookmarksChangedCallback>,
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
        let bookmark_key = crate::bookmarks::path_key(doc.path());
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
            bookmark_key,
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
            on_bookmarks_changed: None,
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
        self.bookmark_key = crate::bookmarks::path_key(doc.path());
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

    pub fn set_on_bookmarks_changed(&mut self, cb: impl Fn(&mut App) + 'static) {
        self.on_bookmarks_changed = Some(Box::new(cb));
    }

    pub fn active_line(&self) -> usize {
        self.active_line
    }

    /// Returns the active single-line selection if small enough to seed search.
    pub fn selected_single_line_text(&self) -> Option<String> {
        if self.selection.is_empty() {
            return None;
        }
        let (start, end) = self.selection.ordered();
        if start.line != end.line {
            return None;
        }
        let decoded = self.get_cached_line(start.line)?;
        let s = floor_char_boundary(&decoded.text, start.col.min(decoded.text.len()));
        let e = floor_char_boundary(&decoded.text, end.col.min(decoded.text.len()));
        if s >= e || e - s > 200 {
            return None;
        }
        let slice = &decoded.text[s..e];
        if slice.is_empty() || slice.contains('\n') || slice.contains('\r') {
            return None;
        }
        Some(slice.to_string())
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
            let chunk = self.wrap_chunk_size.max(1);
            let item_ix = (clamped / chunk).min(self.wrap_list_synced_items.saturating_sub(1));
            if matches!(strategy, ScrollStrategy::Bottom) && clamped == max_line {
                state.scroll_to(ListOffset {
                    item_ix: self.wrap_list_synced_items,
                    offset_in_item: px(0.),
                });
            } else if matches!(strategy, ScrollStrategy::Nearest)
                && chunk == 1
                && state.bounds_for_item(item_ix).is_some()
            {
                state.scroll_to_reveal_item(item_ix);
            } else {
                let offset = compute_wrap_scroll_offset(
                    clamped,
                    chunk,
                    self.wrap_list_synced_items,
                    f32::from(self.row_height()),
                    f32::from(self.last_viewport_bounds.get().size.height),
                    strategy,
                );
                state.scroll_to(offset);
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

    fn visible_max_line_number(&self) -> usize {
        let total = self.doc.total_lines().max(1);
        let top = self.top_visible_line();
        let row_h = f32::from(self.row_height()).max(16.0);
        let vp_h = f32::from(self.last_viewport_bounds.get().size.height);
        let visible_rows = if vp_h > row_h {
            (vp_h / row_h).ceil() as usize + 4
        } else {
            60
        };
        top.saturating_add(visible_rows).min(total).max(1)
    }

    #[inline]
    fn gutter_width(&self) -> Pixels {
        if !self.show_line_numbers {
            return px(12.0);
        }
        px(compute_gutter_width(
            self.visible_max_line_number(),
            self.font_size,
        ))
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
        if self.on_bookmarks_changed.is_some() {
            cx.spawn(async move |this, cx| {
                let _ = this.update(cx, |tv, cx| {
                    if let Some(cb) = &tv.on_bookmarks_changed {
                        cb(cx);
                    }
                });
            })
            .detach();
        }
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
}

fn compute_wrap_scroll_offset(
    line_idx: usize,
    chunk_size: usize,
    total_items: usize,
    row_h: f32,
    vp_h: f32,
    strategy: ScrollStrategy,
) -> ListOffset {
    let chunk = chunk_size.max(1);
    let max_item = total_items.saturating_sub(1);
    let row_h = row_h.max(18.0);
    let top_line = match strategy {
        ScrollStrategy::Center => {
            let lead_lines = if vp_h > row_h * 2.0 {
                ((vp_h * 0.35) / row_h).floor() as usize
            } else {
                6
            };
            line_idx.saturating_sub(lead_lines)
        }
        ScrollStrategy::Bottom => {
            let lead_lines = if vp_h > row_h * 2.0 {
                ((vp_h / row_h).floor() as usize).saturating_sub(2)
            } else {
                10
            };
            line_idx.saturating_sub(lead_lines)
        }
        ScrollStrategy::Top | ScrollStrategy::Nearest => line_idx,
    };
    ListOffset {
        item_ix: (top_line / chunk).min(max_item),
        offset_in_item: px(((top_line % chunk) as f32) * row_h),
    }
}

pub(crate) fn compute_gutter_width(max_visible_line: usize, font_size: f32) -> f32 {
    let digits = max_visible_line.max(1).ilog10() as usize + 1;
    let num_fs = (font_size * 0.85).max(11.0);
    let char_w = num_fs * 0.62;
    (digits.max(3) as f32 * char_w + 26.0).ceil()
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

#[cfg(test)]
mod tests {
    use super::row::merge_line_highlights;
    use super::{
        TextViewport, WRAP_LIST_MAX_LINES, WRAP_MAX_CHUNK_LINES, compute_gutter_width,
        compute_wrap_chunk_size, compute_wrap_scroll_offset, whole_line_selection,
    };
    use crate::engine::{LineSpan, TextPosition, TextSelection};
    use gpui::{Hsla, ListOffset, Rgba, ScrollStrategy, px};

    #[test]
    fn wrap_chunk_size_scales_for_huge_files() {
        assert_eq!(compute_wrap_chunk_size(1), 1);
        assert_eq!(compute_wrap_chunk_size(200_000), 1);
        assert_eq!(compute_wrap_chunk_size(200_001), 3);
        assert_eq!(compute_wrap_chunk_size(1_000_000), 10);
        assert_eq!(compute_wrap_chunk_size(20_000_000), 128);
    }

    #[test]
    fn dynamic_gutter_width_stays_compact_and_scales_with_digits() {
        let small = compute_gutter_width(21, 14.0);
        let millions = compute_gutter_width(1_500_000, 14.0);
        assert!(small <= 52.0, "expected compact <= 52px, got {small}");
        assert!(millions > small);
        assert!(millions <= 84.0, "expected <= 84px, got {millions}");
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

        // Active search overrides search, selection overrides active search
        let merged_active = merge_line_highlights(
            line,
            &syntax,
            search,
            Some(&(val_start..val_end)),
            Some(val_start..val_start + 2),
            match_bg,
            active_bg,
            sel_bg,
        );
        let sel_slice = merged_active
            .iter()
            .find(|(r, _)| *r == (val_start..val_start + 2))
            .unwrap();
        assert_eq!(sel_slice.1.background_color, Some(sel_bg));
        let act_slice = merged_active
            .iter()
            .find(|(r, _)| *r == (val_start + 2..val_end))
            .unwrap();
        assert_eq!(act_slice.1.background_color, Some(active_bg));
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

    #[test]
    fn wrap_scroll_offset_centers_lines_across_single_and_multi_line_chunks() {
        // Chunk size 1: row_h=20, vp_h=400 -> 35% is 7 lines above target.
        assert_eq!(
            compute_wrap_scroll_offset(50, 1, 1_000, 20.0, 400.0, ScrollStrategy::Center),
            ListOffset {
                item_ix: 43,
                offset_in_item: px(0.0),
            }
        );

        // Chunk size 64: match near the end of chunk 1 (line 120) centers to line 113 inside chunk 1.
        assert_eq!(
            compute_wrap_scroll_offset(120, 64, 1_000, 20.0, 400.0, ScrollStrategy::Center),
            ListOffset {
                item_ix: 1,
                offset_in_item: px(49.0 * 20.0),
            }
        );

        // Top strategy targets exact line offset inside multi-line chunk, and clamps at 0.
        assert_eq!(
            compute_wrap_scroll_offset(67, 64, 1_000, 20.0, 400.0, ScrollStrategy::Top),
            ListOffset {
                item_ix: 1,
                offset_in_item: px(3.0 * 20.0),
            }
        );
        assert_eq!(
            compute_wrap_scroll_offset(2, 1, 100, 20.0, 400.0, ScrollStrategy::Center),
            ListOffset {
                item_ix: 0,
                offset_in_item: px(0.0),
            }
        );
    }
}
