//! Block-virtualized GFM Markdown preview viewport (`MarkdownView`).
//!
//! Renders flattened `MdBlock` elements via `gpui::list` (`ListState`) for
//! crisp typography, GFM tables, nested & task lists, cached syntax-highlighted code blocks
//! with one-click copy, clickable external/anchor/local-file links, local images,
//! and preview text selection + `Ctrl+C` clipboard copy.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::StyledImage as _;
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, FocusHandle,
    Focusable, FontStyle, FontWeight, HighlightStyle, Hsla, InteractiveElement, InteractiveText,
    IntoElement, ListAlignment, ListOffset, ListState, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Render, Rgba, ScrollEvent, SharedString,
    StatefulInteractiveElement as _, Styled, StyledText, TextLayout, Window, div, img,
    prelude::FluentBuilder as _, px, svg,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{IconName, Sizable as _};
use gpui_kit_assets::IconName as LucideIcon;

use crate::actions::{CopySelection, SelectAll, ZoomIn, ZoomOut};
use crate::engine::MAX_COPY_BYTES;
use crate::engine::{LineSpan, floor_char_boundary, highlight_code_block, word_range_at};
use crate::i18n::{Locale, strings};
use crate::markdown::{
    AlertKind, LinkTarget, MarkdownDoc, MdBlock, MdListItem, MdSpan, MermaidDiagram,
    RemoteImageState, ResolvedImage, TableAlign, begin_remote_image_fetch, classify_link,
    fetch_remote_image_blocking, format_inline_math, lookup_remote_image, normalize_heading_slug,
    parse_mermaid,
};
use crate::ui::math_view::{MathRenderProps, render_math_block};
use crate::ui::mermaid_view::render_mermaid_inline;
use crate::ui::virtual_scrollbar::ProportionalListScrollHandle;

type ScrollBlockCallback = Box<dyn Fn(usize, &mut Window, &mut App) + 'static>;
type CodeHighlightCache = Rc<RefCell<HashMap<(usize, bool), Arc<Vec<LineSpan>>>>>;

/// Events emitted by [`MarkdownView`] to parent [`super::tab_session::TabSession`].
#[derive(Debug, Clone)]
pub enum MarkdownViewEvent {
    OpenLocalFile {
        path: PathBuf,
        fragment: Option<String>,
    },
    OpenLocalDirectory(PathBuf),
    LocalLinkMissing(PathBuf),
    CopyFeedback {
        chars: usize,
    },
    OpenImageLightbox {
        path: PathBuf,
        title: String,
        external_url: Option<String>,
    },
    OpenMermaidLightbox {
        diagram: Arc<MermaidDiagram>,
        source: String,
    },
    ContextMenu {
        position: Point<Pixels>,
        has_selection: bool,
    },
}

impl gpui::EventEmitter<MarkdownViewEvent> for MarkdownView {}

#[derive(Clone)]
struct RenderedMdText {
    text_id: String,
    text_len: usize,
    full_text: String,
    text_layout: TextLayout,
    prepainted_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// Everything the Markdown preview reads from the app config.
#[derive(Debug, Clone, Copy)]
pub struct MarkdownPrefs {
    pub font_size: f32,
    pub line_height: f32,
    pub max_width: u32,
    pub locale: Locale,
    pub load_remote_images: bool,
}

/// Virtualized Markdown preview entity.
pub struct MarkdownView {
    doc: Arc<MarkdownDoc>,
    base_dir: Option<PathBuf>,
    list_state: ListState,
    focus_handle: FocusHandle,
    font_size: f32,
    line_height_ratio: f32,
    max_width: u32,
    locale: Locale,
    load_remote_images: bool,
    search_query: String,
    search_case_sensitive: bool,
    search_use_regex: bool,
    search_regex: Option<regex::Regex>,
    active_search_block: Option<usize>,
    copied_block: Option<(usize, Instant)>,
    mermaid_source_blocks: HashSet<usize>,
    viewport_width: Rc<Cell<f32>>,
    code_highlight_cache: CodeHighlightCache,
    rendered_texts: Rc<RefCell<Vec<RenderedMdText>>>,
    selected_text_id: Option<String>,
    selected_range: Option<Range<usize>>,
    anchor_idx: usize,
    dragging: bool,
    preview_select_all: bool,
    on_scroll_block: Option<ScrollBlockCallback>,
    last_top_block: usize,
}

impl Focusable for MarkdownView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MarkdownView {
    pub fn new(
        doc: Arc<MarkdownDoc>,
        base_dir: Option<PathBuf>,
        prefs: MarkdownPrefs,
        cx: &mut Context<Self>,
    ) -> Self {
        let count = doc.blocks.len().max(1);
        let view = Self {
            doc,
            base_dir,
            list_state: ListState::new(count, ListAlignment::Top, px(240.0)),
            focus_handle: cx.focus_handle(),
            font_size: prefs.font_size,
            line_height_ratio: prefs.line_height,
            max_width: prefs.max_width,
            locale: prefs.locale,
            load_remote_images: prefs.load_remote_images,
            search_query: String::new(),
            search_case_sensitive: false,
            search_use_regex: false,
            search_regex: None,
            active_search_block: None,
            copied_block: None,
            mermaid_source_blocks: HashSet::new(),
            viewport_width: Rc::new(Cell::new(0.0)),
            code_highlight_cache: Rc::new(RefCell::new(HashMap::new())),
            rendered_texts: Rc::new(RefCell::new(Vec::new())),
            selected_text_id: None,
            selected_range: None,
            anchor_idx: 0,
            dragging: false,
            preview_select_all: false,
            on_scroll_block: None,
            last_top_block: 0,
        };
        if view.load_remote_images {
            view.trigger_remote_image_fetches(cx);
        }
        view
    }

    pub fn set_document(
        &mut self,
        doc: Arc<MarkdownDoc>,
        base_dir: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let count = doc.blocks.len().max(1);
        self.doc = doc;
        self.base_dir = base_dir;
        self.list_state.reset(count);
        self.last_top_block = 0;
        self.copied_block = None;
        self.mermaid_source_blocks.clear();
        self.code_highlight_cache.borrow_mut().clear();
        self.rendered_texts.borrow_mut().clear();
        self.selected_text_id = None;
        self.selected_range = None;
        self.preview_select_all = false;
        if self.load_remote_images {
            self.trigger_remote_image_fetches(cx);
        }
        cx.notify();
    }

    pub fn set_preferences(&mut self, prefs: MarkdownPrefs, cx: &mut Context<Self>) {
        let enabled_remote = !self.load_remote_images && prefs.load_remote_images;
        self.font_size = prefs.font_size;
        self.line_height_ratio = prefs.line_height;
        self.max_width = prefs.max_width;
        self.locale = prefs.locale;
        self.load_remote_images = prefs.load_remote_images;
        if enabled_remote {
            self.trigger_remote_image_fetches(cx);
        }
        cx.notify();
    }

    pub fn set_search_highlight(
        &mut self,
        query: String,
        case_sensitive: bool,
        use_regex: bool,
        active_block: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.search_query = query;
        self.search_case_sensitive = case_sensitive;
        self.search_use_regex = use_regex;
        self.active_search_block = active_block;
        self.search_regex = if self.search_query.is_empty() || !use_regex {
            None
        } else {
            regex::RegexBuilder::new(&self.search_query)
                .case_insensitive(!case_sensitive)
                .build()
                .ok()
        };
        cx.notify();
    }

    fn trigger_remote_image_fetches(&self, cx: &mut Context<Self>) {
        let mut urls = Vec::new();
        for block in &self.doc.blocks {
            collect_remote_urls(block, &mut urls);
        }
        for url in urls {
            if begin_remote_image_fetch(&url) {
                cx.spawn(async move |this, cx| {
                    let _ = cx
                        .background_executor()
                        .spawn(async move { fetch_remote_image_blocking(&url) })
                        .await;
                    let _ = this.update(cx, |_, cx| {
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    pub fn set_on_scroll(&mut self, cb: impl Fn(usize, &mut Window, &mut App) + 'static) {
        self.on_scroll_block = Some(Box::new(cb));
    }

    pub fn scroll_to_anchor(&mut self, fragment: &str, cx: &mut Context<Self>) -> bool {
        let Some(block_idx) = find_anchor_block(&self.doc, fragment) else {
            return false;
        };
        self.scroll_to_block(block_idx, cx);
        true
    }

    pub fn scroll_to_block(&mut self, block_idx: usize, cx: &mut Context<Self>) {
        if self.doc.blocks.is_empty() {
            return;
        }
        let clamped = block_idx.min(self.doc.blocks.len() - 1);
        self.list_state.scroll_to(ListOffset {
            item_ix: clamped,
            offset_in_item: px(0.),
        });
        cx.notify();
    }

    pub fn top_visible_block(&self) -> usize {
        self.list_state.logical_scroll_top().item_ix
    }

    fn navigate_link(&mut self, url: &str, cx: &mut Context<Self>) {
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

    fn hit_test_text(&self, pos: Point<Pixels>) -> Option<(String, usize, String)> {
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

    fn handle_mouse_down(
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

    fn handle_mouse_move(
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

    fn handle_mouse_up(
        &mut self,
        _ev: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.dragging = false;
    }

    fn handle_right_mouse_down(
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

    fn handle_scroll_wheel(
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

    pub fn select_all_text(&mut self, cx: &mut Context<Self>) {
        self.preview_select_all = true;
        self.selected_text_id = None;
        self.selected_range = None;
        cx.notify();
    }

    pub fn copy_selection(&mut self, cx: &mut Context<Self>) {
        if self.preview_select_all {
            let (mut text, capped) = self.doc.plain_text(MAX_COPY_BYTES);
            if capped {
                let end = floor_char_boundary(&text, MAX_COPY_BYTES.min(text.len()));
                text.truncate(end);
            }
            if text.is_empty() {
                return;
            }
            let chars = text.chars().count();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            cx.emit(MarkdownViewEvent::CopyFeedback { chars });
            return;
        }
        let (Some(sel_id), Some(range)) = (&self.selected_text_id, &self.selected_range) else {
            return;
        };
        if range.is_empty() {
            return;
        }
        let piece = {
            let texts = self.rendered_texts.borrow();
            let Some(item) = texts.iter().find(|t| &t.text_id == sel_id) else {
                return;
            };
            let start = floor_char_boundary(&item.full_text, range.start.min(item.full_text.len()));
            let end = floor_char_boundary(&item.full_text, range.end.min(item.full_text.len()));
            if start >= end {
                return;
            }
            item.full_text[start..end].to_string()
        };
        let chars = piece.chars().count();
        cx.write_to_clipboard(ClipboardItem::new_string(piece));
        cx.emit(MarkdownViewEvent::CopyFeedback { chars });
    }

    fn act_copy(&mut self, _: &CopySelection, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_selection(cx);
    }

    fn act_select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all_text(cx);
    }
}

impl Render for MarkdownView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.rendered_texts.borrow_mut().clear();

        let top = self.top_visible_block();
        if top != self.last_top_block {
            self.last_top_block = top;
            if self.on_scroll_block.is_some() {
                let entity = cx.entity().clone();
                window.defer(cx, move |window, cx| {
                    entity.update(cx, |this, cx| {
                        if let Some(cb) = &this.on_scroll_block {
                            cb(top, window, cx);
                        }
                    });
                });
            }
        }

        if let Some((_, ts)) = self.copied_block
            && ts.elapsed() > Duration::from_secs(2)
        {
            self.copied_block = None;
        }

        let colors = cx.theme().colors;
        let is_dark = cx.theme().is_dark();
        let mono_font = cx.theme().mono_font_family.clone();
        let base_fs = self.font_size;
        let line_height_ratio = self.line_height_ratio;
        let max_width = self.max_width;
        let doc = Arc::clone(&self.doc);
        let locale = self.locale;
        let s = strings(locale);
        let copied_block = self.copied_block.map(|(ix, _)| ix);
        let mermaid_source_blocks = Rc::new(self.mermaid_source_blocks.clone());
        let view_entity = cx.entity().clone();
        let viewport_width_cell = Rc::clone(&self.viewport_width);
        let resize_entity = cx.entity().clone();
        let measured_w = self.viewport_width.get();
        let pane_w = if measured_w > 100.0 {
            measured_w
        } else {
            (f32::from(window.viewport_size().width) - 260.0).max(360.0)
        };
        let col_w = (pane_w - 64.0).max(260.0);
        let col_w = if max_width > 0 {
            col_w.min(max_width as f32)
        } else {
            col_w
        };
        let available_diagram_width = (col_w - 16.0).max(220.0);
        let code_cache = Rc::clone(&self.code_highlight_cache);
        let rendered_texts = Rc::clone(&self.rendered_texts);
        let selected_text_id = self.selected_text_id.clone();
        let selected_range = self.selected_range.clone();
        let preview_select_all = self.preview_select_all;
        let load_remote_images = self.load_remote_images;
        let search_query = self.search_query.clone();
        let search_case_sensitive = self.search_case_sensitive;
        let search_use_regex = self.search_use_regex;
        let search_regex = self.search_regex.clone();
        let active_search_block = self.active_search_block;

        if doc.blocks.is_empty() {
            return div()
                .id(ElementId::Name(
                    format!("md-view-{}", cx.entity_id()).into(),
                ))
                .role(gpui::Role::Document)
                .track_focus(&self.focus_handle)
                .key_context("MarkdownView")
                .size_full()
                .bg(colors.background)
                .flex()
                .items_center()
                .justify_center()
                .text_color(colors.muted_foreground)
                .child(s.empty_markdown)
                .into_any_element();
        }

        div()
            .id(ElementId::Name(
                format!("md-view-{}", cx.entity_id()).into(),
            ))
            .role(gpui::Role::Document)
            .track_focus(&self.focus_handle)
            .key_context("MarkdownView")
            .size_full()
            .bg(colors.background)
            .text_color(colors.foreground)
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_mouse_down))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(Self::handle_right_mouse_down),
            )
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_scroll(cx.listener(Self::handle_scroll_wheel))
            .on_action(cx.listener(Self::act_copy))
            .on_action(cx.listener(Self::act_select_all))
            .child(
                gpui::canvas(
                    move |bounds, window, cx| {
                        let new_w = f32::from(bounds.size.width);
                        let old_w = viewport_width_cell.get();
                        if new_w > 60.0 && (new_w - old_w).abs() > 4.0 {
                            viewport_width_cell.set(new_w);
                            let ent = resize_entity.clone();
                            window.defer(cx, move |_, cx| {
                                ent.update(cx, |_, cx| cx.notify());
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                gpui::list(self.list_state.clone(), move |ix, _window, cx| {
                    let Some(block) = doc.blocks.get(ix) else {
                        return div().into_any_element();
                    };
                    let ctx = MdRenderCtx {
                        base_fs,
                        line_height_ratio,
                        is_dark,
                        colors: cx.theme().colors,
                        mono_font: mono_font.clone(),
                        locale,
                        load_remote_images,
                        copied_block,
                        mermaid_source_blocks: Rc::clone(&mermaid_source_blocks),
                        available_diagram_width,
                        view_entity: view_entity.clone(),
                        code_cache: Rc::clone(&code_cache),
                        rendered_texts: Rc::clone(&rendered_texts),
                        selected_text_id: selected_text_id.clone(),
                        selected_range: selected_range.clone(),
                        preview_select_all,
                        search_query: search_query.clone(),
                        search_case_sensitive,
                        search_use_regex,
                        search_regex: search_regex.clone(),
                        is_active_search_block: active_search_block == Some(ix),
                    };
                    let prefix = format!("md-{ix}");
                    div()
                        .w_full()
                        .flex()
                        .justify_center()
                        .px_8()
                        .child(
                            div()
                                .w_full()
                                .when(max_width > 0, |d| d.max_w(px(max_width as f32)))
                                .py_1p5()
                                .child(render_block(&prefix, Some(ix), block, &ctx)),
                        )
                        .into_any_element()
                })
                .size_full()
                .py_6(),
            )
            .vertical_scrollbar(&ProportionalListScrollHandle::new(
                self.list_state.clone(),
                self.doc.blocks.len(),
                (base_fs * line_height_ratio * 2.4).max(36.0),
            ))
            .into_any_element()
    }
}

#[derive(Clone)]
struct MdRenderCtx {
    base_fs: f32,
    line_height_ratio: f32,
    is_dark: bool,
    colors: gpui_component::ThemeColor,
    mono_font: SharedString,
    locale: Locale,
    load_remote_images: bool,
    copied_block: Option<usize>,
    mermaid_source_blocks: Rc<HashSet<usize>>,
    available_diagram_width: f32,
    view_entity: gpui::Entity<MarkdownView>,
    code_cache: CodeHighlightCache,
    rendered_texts: Rc<RefCell<Vec<RenderedMdText>>>,
    selected_text_id: Option<String>,
    selected_range: Option<Range<usize>>,
    preview_select_all: bool,
    search_query: String,
    search_case_sensitive: bool,
    search_use_regex: bool,
    search_regex: Option<regex::Regex>,
    is_active_search_block: bool,
}

fn render_block(
    id_prefix: &str,
    top_block_ix: Option<usize>,
    block: &MdBlock,
    ctx: &MdRenderCtx,
) -> AnyElement {
    let s = strings(ctx.locale);
    match block {
        MdBlock::Heading { level, spans, .. } => {
            let scale = match level {
                1 => 1.85,
                2 => 1.48,
                3 => 1.25,
                4 => 1.10,
                5 => 1.0,
                _ => 0.92,
            };
            let fs = (ctx.base_fs * scale).round();
            let has_divider = *level <= 2;

            div()
                .w_full()
                .pt_3()
                .pb_1p5()
                .when(has_divider, |d| {
                    d.border_b_1().border_color(ctx.colors.border.opacity(0.6))
                })
                .text_size(px(fs))
                .font_weight(FontWeight::BOLD)
                .line_height(px(fs * 1.35))
                .child(render_spans(&format!("{id_prefix}-h"), spans, ctx))
                .into_any_element()
        }

        MdBlock::Paragraph { spans, .. } => div()
            .w_full()
            .text_size(px(ctx.base_fs))
            .line_height(px(ctx.base_fs * (ctx.line_height_ratio + 0.12)))
            .child(render_spans(&format!("{id_prefix}-p"), spans, ctx))
            .into_any_element(),

        MdBlock::Frontmatter { entries, raw, .. } => {
            if entries.is_empty() {
                // Nested frontmatter falls back to the existing code-block view (and copy button).
                let code = MdBlock::CodeBlock {
                    lang: Some("yaml".to_string()),
                    code: raw.clone(),
                    source_lines: 0..0,
                };
                return render_block(id_prefix, top_block_ix, &code, ctx);
            }
            div()
                .w_full()
                .my_2()
                .rounded(px(8.0))
                .border_1()
                .border_color(ctx.colors.border.opacity(0.7))
                .bg(ctx
                    .colors
                    .muted
                    .opacity(if ctx.is_dark { 0.32 } else { 0.42 }))
                .px_4()
                .py_3()
                .flex()
                .flex_col()
                .gap_1p5()
                .children(entries.iter().map(|(key, value)| {
                    div()
                        .w_full()
                        .flex()
                        .items_start()
                        .gap_3()
                        .text_size(px((ctx.base_fs - 1.0).max(12.0)))
                        .child(
                            div()
                                .flex_shrink_0()
                                .min_w(px(120.0))
                                .text_color(ctx.colors.muted_foreground)
                                .child(key.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_color(ctx.colors.foreground)
                                .child(value.clone()),
                        )
                }))
                .into_any_element()
        }

        MdBlock::CodeBlock { lang, code, .. } => {
            let block_key = top_block_ix.unwrap_or_else(|| stable_hash_str(id_prefix));
            let is_copied = ctx.copied_block == Some(block_key);
            let is_mermaid = lang
                .as_deref()
                .is_some_and(|l| l.eq_ignore_ascii_case("mermaid"));
            let parsed_mermaid = if is_mermaid {
                parse_mermaid(code).map(Arc::new)
            } else {
                None
            };
            let show_source =
                parsed_mermaid.is_none() || ctx.mermaid_source_blocks.contains(&block_key);
            let lang_label = lang.clone().unwrap_or_else(|| "text".to_string());

            let code_bg = if ctx.is_dark {
                ctx.colors.muted.opacity(0.45)
            } else {
                ctx.colors.muted.opacity(0.52)
            };
            let header_bg = if ctx.is_dark {
                ctx.colors.muted.opacity(0.68)
            } else {
                ctx.colors.muted.opacity(0.72)
            };

            let code_for_copy = code.clone();
            let view_entity_copy = ctx.view_entity.clone();
            let view_entity_toggle = ctx.view_entity.clone();

            let mut header_actions = div().flex().items_center().gap_1p5();
            if let Some(diag) = &parsed_mermaid {
                if !show_source {
                    let diag_btn = Arc::clone(diag);
                    let src_btn = code.clone();
                    let ent_zoom = ctx.view_entity.clone();
                    header_actions = header_actions.child(
                        Button::new(ElementId::Name(format!("{id_prefix}-mermaid-zoom").into()))
                            .ghost()
                            .xsmall()
                            .icon(LucideIcon::Maximize2)
                            .label(s.md_zoom_diagram)
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                let d = Arc::clone(&diag_btn);
                                let s = src_btn.clone();
                                ent_zoom.update(cx, |_, cx| {
                                    cx.emit(MarkdownViewEvent::OpenMermaidLightbox {
                                        diagram: d,
                                        source: s,
                                    });
                                });
                            }),
                    );
                }
                header_actions = header_actions.child(
                    Button::new(ElementId::Name(
                        format!("{id_prefix}-mermaid-toggle").into(),
                    ))
                    .ghost()
                    .xsmall()
                    .icon(if show_source {
                        LucideIcon::Eye
                    } else {
                        LucideIcon::Code
                    })
                    .label(if show_source {
                        s.md_view_diagram
                    } else {
                        s.md_view_source
                    })
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        view_entity_toggle.update(cx, |this, cx| {
                            if !this.mermaid_source_blocks.remove(&block_key) {
                                this.mermaid_source_blocks.insert(block_key);
                            }
                            cx.notify();
                        });
                    }),
                );
            }
            header_actions = header_actions.child(
                Button::new(ElementId::Name(format!("{id_prefix}-copy-btn").into()))
                    .ghost()
                    .xsmall()
                    .icon(if is_copied {
                        IconName::Check
                    } else {
                        IconName::Copy
                    })
                    .label(if is_copied { s.copied } else { s.copy_code })
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cx.write_to_clipboard(ClipboardItem::new_string(code_for_copy.clone()));
                        view_entity_copy.update(cx, |this, cx| {
                            this.copied_block = Some((block_key, Instant::now()));
                            cx.notify();
                        });
                    }),
            );

            let body: AnyElement = if !show_source {
                if let Some(diagram) = &parsed_mermaid {
                    let diag_click = Arc::clone(diagram);
                    let src_click = code.clone();
                    let ent_click = ctx.view_entity.clone();
                    render_mermaid_inline(
                        id_prefix,
                        diagram,
                        ctx.available_diagram_width,
                        ctx.is_dark,
                        &ctx.colors,
                        move |_, cx| {
                            let d = Arc::clone(&diag_click);
                            let s = src_click.clone();
                            ent_click.update(cx, |_, cx| {
                                cx.emit(MarkdownViewEvent::OpenMermaidLightbox {
                                    diagram: d,
                                    source: s,
                                });
                            });
                        },
                    )
                } else {
                    div().into_any_element()
                }
            } else {
                let cache_ix = top_block_ix.unwrap_or_else(|| stable_hash_str(id_prefix));
                let spans = {
                    let mut cache = ctx.code_cache.borrow_mut();
                    if let Some(hit) = cache.get(&(cache_ix, ctx.is_dark)) {
                        Arc::clone(hit)
                    } else {
                        let computed =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                highlight_code_block(lang.as_deref(), code, ctx.is_dark)
                            }))
                            .unwrap_or_default();
                        let computed = Arc::new(computed);
                        cache.insert((cache_ix, ctx.is_dark), Arc::clone(&computed));
                        computed
                    }
                };

                let code_text_id = format!("{id_prefix}-code");
                let mut highlights: Vec<(Range<usize>, HighlightStyle)> = spans
                    .iter()
                    .filter(|sp| {
                        sp.byte_range.end <= code.len()
                            && code.is_char_boundary(sp.byte_range.start)
                            && code.is_char_boundary(sp.byte_range.end)
                    })
                    .map(|sp| {
                        (
                            sp.byte_range.clone(),
                            HighlightStyle {
                                color: Some(rgb_u32_to_hsla(sp.rgb)),
                                font_weight: sp.bold.then_some(FontWeight::BOLD),
                                font_style: sp.italic.then_some(FontStyle::Italic),
                                ..Default::default()
                            },
                        )
                    })
                    .collect();

                highlights = overlay_search_highlights(highlights, code, ctx);
                highlights = overlay_selection(
                    highlights,
                    selection_range(
                        ctx.preview_select_all,
                        ctx.selected_text_id.as_deref(),
                        &code_text_id,
                        ctx.selected_range.as_ref(),
                        code.len(),
                    ),
                    ctx.colors.selection,
                );

                let prepainted_bounds = Rc::new(Cell::new(None));
                let bounds_writer = Rc::clone(&prepainted_bounds);
                let styled_code =
                    StyledText::new(SharedString::from(code.clone())).with_highlights(highlights);
                ctx.rendered_texts.borrow_mut().push(RenderedMdText {
                    text_id: code_text_id,
                    text_len: code.len(),
                    full_text: code.clone(),
                    text_layout: styled_code.layout().clone(),
                    prepainted_bounds,
                });

                div()
                    .id(ElementId::Name(format!("{id_prefix}-code-scroll").into()))
                    .w_full()
                    .flex()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .rounded_bl(px(7.0))
                    .rounded_br(px(7.0))
                    .child(
                        div()
                            .min_w_full()
                            .flex_shrink_0()
                            .px_4()
                            .py_3()
                            .font_family(ctx.mono_font.clone())
                            .text_size(px((ctx.base_fs - 1.0).max(11.0)))
                            .line_height(px((ctx.base_fs - 1.0).max(11.0) * 1.55))
                            .child(
                                div()
                                    .relative()
                                    .whitespace_nowrap()
                                    .child(styled_code)
                                    .child(
                                        gpui::canvas(
                                            move |bounds, _, _| bounds_writer.set(Some(bounds)),
                                            |_, _, _, _| {},
                                        )
                                        .absolute()
                                        .size_full(),
                                    ),
                            ),
                    )
                    .into_any_element()
            };

            div()
                .w_full()
                .my_2()
                .rounded(px(8.0))
                .border_1()
                .border_color(ctx.colors.border.opacity(0.75))
                .bg(code_bg)
                .child(
                    div()
                        .w_full()
                        .px_3()
                        .py_1()
                        .rounded_tl(px(7.0))
                        .rounded_tr(px(7.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .border_b_1()
                        .border_color(ctx.colors.border.opacity(0.55))
                        .bg(header_bg)
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_family(ctx.mono_font.clone())
                                .text_color(ctx.colors.muted_foreground)
                                .child(lang_label),
                        )
                        .child(header_actions),
                )
                .child(body)
                .into_any_element()
        }

        MdBlock::MathBlock { tex, .. } => {
            let block_key = top_block_ix.unwrap_or_else(|| stable_hash_str(id_prefix));
            let is_copied = ctx.copied_block == Some(block_key);
            let view_entity = ctx.view_entity.clone();
            render_math_block(
                MathRenderProps {
                    id_prefix,
                    tex,
                    base_fs: ctx.base_fs,
                    is_dark: ctx.is_dark,
                    colors: &ctx.colors,
                    mono_font: ctx.mono_font.clone(),
                    copied: is_copied,
                    copy_label: s.copy_code,
                    copied_label: s.copied,
                },
                move |_, cx| {
                    view_entity.update(cx, |this, cx| {
                        this.copied_block = Some((block_key, Instant::now()));
                        cx.notify();
                    });
                },
            )
        }

        MdBlock::BlockQuote { alert, blocks, .. } => match alert {
            Some(kind) => render_alert_blockquote(id_prefix, *kind, blocks, ctx),
            None => div()
                .w_full()
                .my_1p5()
                .pl_4()
                .pr_3()
                .py_2()
                .border_l_4()
                .border_color(ctx.colors.primary.opacity(0.7))
                .bg(ctx.colors.muted.opacity(0.28))
                .rounded_r(px(6.0))
                .text_color(ctx.colors.muted_foreground)
                .flex()
                .flex_col()
                .gap_1p5()
                .children(blocks.iter().enumerate().map(|(i, b)| {
                    let child_prefix = format!("{id_prefix}-q{i}");
                    render_block(&child_prefix, None, b, ctx)
                }))
                .into_any_element(),
        },

        MdBlock::List {
            ordered_start,
            items,
            ..
        } => render_list(id_prefix, *ordered_start, items, ctx),

        MdBlock::Table {
            alignments,
            headers,
            rows,
            ..
        } => render_table(id_prefix, alignments, headers, rows, ctx),

        MdBlock::Image { alt, source, .. } => render_image(id_prefix, alt, source, ctx),

        MdBlock::ThematicBreak { .. } => div()
            .w_full()
            .my_3()
            .h(px(1.0))
            .bg(ctx.colors.border)
            .into_any_element(),
    }
}

fn render_list(
    id_prefix: &str,
    ordered_start: Option<u64>,
    items: &[MdListItem],
    ctx: &MdRenderCtx,
) -> AnyElement {
    let mut col = div().w_full().flex().flex_col().gap_1().pl_2();
    for (i, item) in items.iter().enumerate() {
        let marker: AnyElement = if let Some(checked) = item.checked {
            div()
                .w(px(16.0))
                .h(px(16.0))
                .mt(px(3.0))
                .rounded_sm()
                .border_1()
                .border_color(if checked {
                    ctx.colors.primary
                } else {
                    ctx.colors.border
                })
                .bg(if checked {
                    ctx.colors.primary.opacity(0.2)
                } else {
                    gpui::transparent_black()
                })
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.0))
                .text_color(ctx.colors.primary)
                .child(if checked { "✓" } else { "" })
                .into_any_element()
        } else if let Some(start) = ordered_start {
            div()
                .min_w(px(22.0))
                .text_color(ctx.colors.muted_foreground)
                .text_size(px(ctx.base_fs))
                .child(format!("{}.", start + i as u64))
                .into_any_element()
        } else {
            div()
                .min_w(px(16.0))
                .text_color(ctx.colors.muted_foreground)
                .text_size(px(ctx.base_fs))
                .child("•")
                .into_any_element()
        };

        let mut body = div().flex_1().min_w_0().flex().flex_col().gap_1();
        if !item.spans.is_empty() {
            body = body.child(
                div()
                    .text_size(px(ctx.base_fs))
                    .line_height(px(ctx.base_fs * 1.6))
                    .child(render_spans(
                        &format!("{id_prefix}-li-{i}"),
                        &item.spans,
                        ctx,
                    )),
            );
        }
        for (ci, child_block) in item.children.iter().enumerate() {
            let child_prefix = format!("{id_prefix}-li-{i}-c{ci}");
            body = body.child(render_block(&child_prefix, None, child_block, ctx));
        }

        col = col.child(
            div()
                .w_full()
                .flex()
                .items_start()
                .gap_2()
                .child(marker)
                .child(body),
        );
    }
    col.into_any_element()
}

fn render_table(
    id_prefix: &str,
    alignments: &[TableAlign],
    headers: &[Vec<MdSpan>],
    rows: &[Vec<Vec<MdSpan>>],
    ctx: &MdRenderCtx,
) -> AnyElement {
    let col_count = headers
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0))
        .max(1);

    let mut table = div()
        .id(ElementId::Name(format!("{id_prefix}-tbl").into()))
        .w_full()
        .my_2()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .rounded(px(8.0))
        .border_1()
        .border_color(ctx.colors.border)
        .flex()
        .flex_col();

    if !headers.is_empty() {
        let mut head_row = div()
            .w_full()
            .flex()
            .rounded_tl(px(7.0))
            .rounded_tr(px(7.0))
            .bg(ctx.colors.muted.opacity(0.65))
            .border_b_1()
            .border_color(ctx.colors.border)
            .font_weight(FontWeight::SEMIBOLD);

        for c in 0..col_count {
            let cell = headers.get(c).map(Vec::as_slice).unwrap_or(&[]);
            let align = alignments.get(c).copied().unwrap_or_default();
            head_row = head_row.child(render_table_cell(
                &format!("{id_prefix}-th-{c}"),
                cell,
                align,
                c + 1 < col_count,
                ctx,
            ));
        }
        table = table.child(head_row);
    }

    for (r_idx, row) in rows.iter().enumerate() {
        let zebra = r_idx % 2 == 1;
        let mut r_div = div()
            .w_full()
            .flex()
            .when(zebra, |d| d.bg(ctx.colors.muted.opacity(0.22)))
            .when(r_idx + 1 < rows.len(), |d| {
                d.border_b_1().border_color(ctx.colors.border.opacity(0.5))
            });

        for c in 0..col_count {
            let cell = row.get(c).map(Vec::as_slice).unwrap_or(&[]);
            let align = alignments.get(c).copied().unwrap_or_default();
            r_div = r_div.child(render_table_cell(
                &format!("{id_prefix}-td-{r_idx}-{c}"),
                cell,
                align,
                c + 1 < col_count,
                ctx,
            ));
        }
        table = table.child(r_div);
    }

    table.into_any_element()
}

fn render_table_cell(
    id_str: &str,
    spans: &[MdSpan],
    align: TableAlign,
    border_right: bool,
    ctx: &MdRenderCtx,
) -> AnyElement {
    div()
        .flex_1()
        .min_w(px(110.0))
        .px_3()
        .py_1p5()
        .text_size(px((ctx.base_fs - 0.5).max(12.0)))
        .when(border_right, |d| {
            d.border_r_1().border_color(ctx.colors.border.opacity(0.45))
        })
        .flex()
        .items_center()
        .when(align == TableAlign::Center, |d| d.justify_center())
        .when(align == TableAlign::Right, |d| d.justify_end())
        .child(render_spans(id_str, spans, ctx))
        .into_any_element()
}

fn render_spans(text_id: &str, spans: &[MdSpan], ctx: &MdRenderCtx) -> AnyElement {
    if spans.is_empty() {
        return div().into_any_element();
    }

    let mut full = String::new();
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let mut link_ranges: Vec<Range<usize>> = Vec::new();
    let mut link_urls: Vec<String> = Vec::new();

    for span in spans {
        let display: Cow<'_, str> = if span.math {
            Cow::Owned(format_inline_math(&span.text))
        } else {
            Cow::Borrowed(&span.text)
        };
        let start = full.len();
        full.push_str(&display);
        let end = full.len();
        if start == end {
            continue;
        }

        let has_style = span.bold
            || span.italic
            || span.strikethrough
            || span.code
            || span.math
            || span.link_url.is_some();

        if has_style {
            let mut hs = HighlightStyle::default();
            if span.bold {
                hs.font_weight = Some(FontWeight::BOLD);
            }
            if span.italic || span.math {
                hs.font_style = Some(FontStyle::Italic);
            }
            if span.strikethrough {
                hs.strikethrough = Some(gpui::StrikethroughStyle {
                    thickness: px(1.0),
                    color: Some(ctx.colors.muted_foreground),
                });
            }
            if span.code {
                hs.background_color = Some(ctx.colors.muted.opacity(0.75));
                hs.color = Some(ctx.colors.accent_foreground);
            }
            if span.math {
                hs.background_color =
                    Some(
                        ctx.colors
                            .primary
                            .opacity(if ctx.is_dark { 0.14 } else { 0.08 }),
                    );
                hs.color = Some(if ctx.is_dark {
                    Hsla::from(Rgba {
                        r: 0.76,
                        g: 0.87,
                        b: 1.0,
                        a: 1.0,
                    })
                } else {
                    ctx.colors.foreground
                });
            }
            if let Some(url) = &span.link_url {
                hs.color = Some(ctx.colors.link);
                hs.underline = Some(gpui::UnderlineStyle {
                    thickness: px(1.0),
                    color: Some(ctx.colors.link),
                    wavy: false,
                });
                link_ranges.push(start..end);
                link_urls.push(url.clone());
            }
            highlights.push((start..end, hs));
        }
    }

    highlights = overlay_search_highlights(highlights, &full, ctx);
    highlights = overlay_selection(
        highlights,
        selection_range(
            ctx.preview_select_all,
            ctx.selected_text_id.as_deref(),
            text_id,
            ctx.selected_range.as_ref(),
            full.len(),
        ),
        ctx.colors.selection,
    );

    let prepainted_bounds = Rc::new(Cell::new(None));
    let bounds_writer = Rc::clone(&prepainted_bounds);
    let styled = StyledText::new(SharedString::from(full.clone())).with_highlights(highlights);
    let text_layout = styled.layout().clone();

    ctx.rendered_texts.borrow_mut().push(RenderedMdText {
        text_id: text_id.to_string(),
        text_len: full.len(),
        full_text: full,
        text_layout,
        prepainted_bounds,
    });

    let inner: AnyElement = if link_ranges.is_empty() {
        styled.into_any_element()
    } else {
        let urls = Arc::new(link_urls);
        let view_entity = ctx.view_entity.clone();
        let elem_id = ElementId::Name(SharedString::from(text_id.to_string()));
        InteractiveText::new(elem_id, styled)
            .on_click(link_ranges, move |ix, _, cx| {
                if let Some(url) = urls.get(ix) {
                    let u = url.clone();
                    view_entity.update(cx, |this, cx| {
                        this.navigate_link(&u, cx);
                    });
                }
            })
            .into_any_element()
    };

    div()
        .relative()
        .w_full()
        .child(inner)
        .child(
            gpui::canvas(
                move |bounds, _, _| bounds_writer.set(Some(bounds)),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .into_any_element()
}

fn render_local_image_element(
    id_prefix: &str,
    path: PathBuf,
    title: String,
    external_url: Option<String>,
    caption: Option<&str>,
    fallback_url: Option<String>,
    ctx: &MdRenderCtx,
) -> AnyElement {
    let s = strings(ctx.locale);
    let fallback_detail = path.display().to_string();
    let fallback_label = s.image_unsupported.to_string();
    let muted = ctx.colors.muted_foreground;
    let border = ctx.colors.border;
    let bg = ctx.colors.muted;
    let view_entity = ctx.view_entity.clone();
    let click_path = path.clone();
    let click_title = title;
    let click_ext = external_url;

    div()
        .w_full()
        .my_2()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .id(ElementId::Name(format!("{id_prefix}-img-wrap").into()))
                .cursor(CursorStyle::PointingHand)
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    let p = click_path.clone();
                    let t = click_title.clone();
                    let ext = click_ext.clone();
                    view_entity.update(cx, |_, cx| {
                        cx.emit(MarkdownViewEvent::OpenImageLightbox {
                            path: p,
                            title: t,
                            external_url: ext,
                        });
                    });
                })
                .child(
                    img(path)
                        .id(ElementId::Name(format!("{id_prefix}-img").into()))
                        .max_w(px(820.0))
                        .max_h(px(720.0))
                        .object_fit(gpui::ObjectFit::Contain)
                        .rounded_md()
                        .with_fallback(move || {
                            let label = fallback_label.clone();
                            let detail = fallback_url
                                .clone()
                                .unwrap_or_else(|| fallback_detail.clone());
                            image_notice(label, detail, muted, border, bg)
                        }),
                ),
        )
        .when_some(caption, |d, alt| {
            d.child(
                div()
                    .text_size(px(12.0))
                    .text_color(ctx.colors.muted_foreground)
                    .child(alt.to_string()),
            )
        })
        .into_any_element()
}

fn render_image(
    id_prefix: &str,
    alt: &str,
    source: &ResolvedImage,
    ctx: &MdRenderCtx,
) -> AnyElement {
    let s = strings(ctx.locale);
    let caption = if alt.is_empty() { None } else { Some(alt) };
    match source {
        ResolvedImage::Local(path) => {
            let title = if alt.is_empty() {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("image")
                    .to_string()
            } else {
                alt.to_string()
            };
            render_local_image_element(id_prefix, path.clone(), title, None, caption, None, ctx)
        }
        ResolvedImage::Remote(remote) => {
            if !ctx.load_remote_images {
                return clickable_remote_notice(
                    id_prefix,
                    s.image_remote_disabled,
                    remote,
                    ctx.colors.link,
                    ctx.colors.border,
                    ctx.colors.muted,
                );
            }
            match lookup_remote_image(remote) {
                Some(RemoteImageState::Ready(local_path)) => {
                    let title = if alt.is_empty() {
                        remote.clone()
                    } else {
                        alt.to_string()
                    };
                    render_local_image_element(
                        id_prefix,
                        local_path,
                        title,
                        Some(remote.clone()),
                        caption,
                        Some(truncate_middle(remote, 180)),
                        ctx,
                    )
                }
                Some(RemoteImageState::Failed(_)) => clickable_remote_notice(
                    id_prefix,
                    s.image_remote_failed,
                    remote,
                    ctx.colors.link,
                    ctx.colors.border,
                    ctx.colors.muted,
                ),
                Some(RemoteImageState::Loading) | None => clickable_remote_notice(
                    id_prefix,
                    s.image_loading,
                    remote,
                    ctx.colors.muted_foreground,
                    ctx.colors.border,
                    ctx.colors.muted,
                ),
            }
        }
        ResolvedImage::Missing(detail) => image_notice(
            s.image_missing.to_string(),
            truncate_middle(detail, 180),
            ctx.colors.muted_foreground,
            ctx.colors.border,
            ctx.colors.muted,
        ),
        ResolvedImage::Unsupported(detail) => image_notice(
            s.image_unsupported.to_string(),
            truncate_middle(detail, 180),
            ctx.colors.muted_foreground,
            ctx.colors.border,
            ctx.colors.muted,
        ),
        ResolvedImage::TooLarge(detail) => image_notice(
            s.image_too_large.to_string(),
            truncate_middle(detail, 180),
            ctx.colors.muted_foreground,
            ctx.colors.border,
            ctx.colors.muted,
        ),
    }
}

fn clickable_remote_notice(
    id_prefix: &str,
    message: &str,
    remote: &str,
    fg: Hsla,
    border: Hsla,
    bg: Hsla,
) -> AnyElement {
    let remote_url = remote.to_string();
    let detail = truncate_middle(remote, 180);
    div()
        .id(ElementId::Name(format!("{id_prefix}-remote").into()))
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            let _ = open::that(&remote_url);
        })
        .child(image_notice(message.to_string(), detail, fg, border, bg))
        .into_any_element()
}

fn image_notice(message: String, detail: String, fg: Hsla, border: Hsla, bg: Hsla) -> AnyElement {
    div()
        .w_full()
        .my_1p5()
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(border)
        .bg(bg.opacity(0.35))
        .flex()
        .flex_col()
        .gap_1()
        .text_size(px(12.5))
        .text_color(fg)
        .child(message)
        .child(detail)
        .into_any_element()
}

fn truncate_middle(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(1) / 2;
    let start: String = text.chars().take(keep).collect();
    let end: String = text
        .chars()
        .rev()
        .take(keep)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("{start}…{end}")
}

fn find_anchor_block(doc: &MarkdownDoc, fragment: &str) -> Option<usize> {
    let fragment = fragment.trim();
    if fragment.is_empty() {
        return None;
    }
    let decoded = crate::markdown::paths::percent_decode(fragment);
    let slug = normalize_heading_slug(&decoded);
    doc.toc.iter().find_map(|item| {
        let matches = item.anchor.eq_ignore_ascii_case(&decoded)
            || item.title.eq_ignore_ascii_case(&decoded)
            || (!slug.is_empty()
                && (normalize_heading_slug(&item.anchor) == slug
                    || normalize_heading_slug(&item.title) == slug
                    || item.anchor.eq_ignore_ascii_case(&slug)));
        matches.then_some(item.block_idx)
    })
}

fn selection_range(
    select_all: bool,
    selected_id: Option<&str>,
    text_id: &str,
    selected: Option<&Range<usize>>,
    text_len: usize,
) -> Option<Range<usize>> {
    if select_all && text_len > 0 {
        return Some(0..text_len);
    }
    let range = selected?;
    if selected_id != Some(text_id) || range.is_empty() || range.end > text_len {
        return None;
    }
    Some(range.clone())
}

/// Paints a selection without overlapping highlight ranges.
///
/// GPUI's styled text panics when highlight ranges overlap or are unsorted.
fn overlay_selection(
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    selection: Option<Range<usize>>,
    background: Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let Some(sel) = selection else {
        return highlights;
    };
    if sel.start >= sel.end {
        return highlights;
    }
    let background_only = HighlightStyle {
        background_color: Some(background),
        ..Default::default()
    };
    let mut before = Vec::new();
    let mut middle = Vec::new();
    let mut tails = Vec::new();
    let mut after = Vec::new();
    let mut sel_cursor = sel.start;
    for (range, style) in highlights {
        if range.end <= sel.start {
            before.push((range, style));
        } else if range.start >= sel.end {
            after.push((range, style));
        } else {
            if range.start < sel.start {
                before.push((range.start..sel.start, style));
            }
            let overlap = range.start.max(sel.start)..range.end.min(sel.end);
            if sel_cursor < overlap.start {
                middle.push((sel_cursor..overlap.start, background_only));
            }
            if overlap.start < overlap.end {
                let mut overlapped = style;
                overlapped.background_color = Some(background);
                middle.push((overlap.clone(), overlapped));
                sel_cursor = overlap.end;
            }
            if range.end > sel.end {
                tails.push((sel.end..range.end, style));
            }
        }
    }
    if sel_cursor < sel.end {
        middle.push((sel_cursor..sel.end, background_only));
    }
    before.extend(middle);
    before.extend(tails);
    before.extend(after);
    before
}

fn collect_remote_urls(block: &MdBlock, out: &mut Vec<String>) {
    match block {
        MdBlock::Image {
            source: ResolvedImage::Remote(url),
            ..
        } => {
            if !out.contains(url) {
                out.push(url.clone());
            }
        }
        MdBlock::BlockQuote { blocks, .. } => {
            for b in blocks {
                collect_remote_urls(b, out);
            }
        }
        MdBlock::List { items, .. } => {
            for item in items {
                for b in &item.children {
                    collect_remote_urls(b, out);
                }
            }
        }
        _ => {}
    }
}

fn overlay_search_highlights(
    mut highlights: Vec<(Range<usize>, HighlightStyle)>,
    text: &str,
    ctx: &MdRenderCtx,
) -> Vec<(Range<usize>, HighlightStyle)> {
    if ctx.search_query.is_empty() || text.is_empty() {
        return highlights;
    }
    let mut matches: Vec<Range<usize>> = Vec::new();
    if ctx.search_use_regex {
        if let Some(re) = &ctx.search_regex {
            for m in re.find_iter(text).take(64) {
                if m.start() < m.end()
                    && text.is_char_boundary(m.start())
                    && text.is_char_boundary(m.end())
                {
                    matches.push(m.start()..m.end());
                }
            }
        }
    } else if ctx.search_case_sensitive {
        let mut from = 0;
        while let Some(pos) = text[from..].find(&ctx.search_query) {
            let start = from + pos;
            let end = start + ctx.search_query.len();
            matches.push(start..end);
            from = end;
            if matches.len() >= 64 {
                break;
            }
        }
    } else {
        let lower_text = text.to_ascii_lowercase();
        let lower_q = ctx.search_query.to_ascii_lowercase();
        if !lower_q.is_empty() && lower_text.len() == text.len() {
            let mut from = 0;
            while let Some(pos) = lower_text[from..].find(&lower_q) {
                let start = from + pos;
                let end = start + lower_q.len();
                if text.is_char_boundary(start) && text.is_char_boundary(end) {
                    matches.push(start..end);
                }
                from = end;
                if matches.len() >= 64 {
                    break;
                }
            }
        } else {
            let mut from = 0;
            while let Some(pos) = text[from..].find(&ctx.search_query) {
                let start = from + pos;
                let end = start + ctx.search_query.len();
                matches.push(start..end);
                from = end;
                if matches.len() >= 64 {
                    break;
                }
            }
        }
    }

    if matches.is_empty() {
        return highlights;
    }
    let bg = if ctx.is_active_search_block {
        if ctx.is_dark {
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
        }
    } else if ctx.is_dark {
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
    for m in matches {
        highlights = overlay_selection(highlights, Some(m), bg);
    }
    highlights
}

fn stable_hash_str(s: &str) -> usize {
    let mut h: usize = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as usize;
        h = h.wrapping_mul(0x100000001b3);
    }
    h | (1usize << (usize::BITS - 1))
}

fn rgb_u32_to_hsla(rgb: u32) -> Hsla {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    Hsla::from(Rgba { r, g, b, a: 1.0 })
}

fn render_alert_blockquote(
    id_prefix: &str,
    kind: AlertKind,
    blocks: &[MdBlock],
    ctx: &MdRenderCtx,
) -> AnyElement {
    let s = strings(ctx.locale);
    let (title, icon, accent) = match kind {
        AlertKind::Note => (
            s.md_alert_note,
            LucideIcon::Info,
            if ctx.is_dark {
                Hsla::from(Rgba {
                    r: 0.38,
                    g: 0.65,
                    b: 0.98,
                    a: 1.0,
                })
            } else {
                Hsla::from(Rgba {
                    r: 0.15,
                    g: 0.39,
                    b: 0.92,
                    a: 1.0,
                })
            },
        ),
        AlertKind::Tip => (
            s.md_alert_tip,
            LucideIcon::Lightbulb,
            if ctx.is_dark {
                Hsla::from(Rgba {
                    r: 0.20,
                    g: 0.83,
                    b: 0.60,
                    a: 1.0,
                })
            } else {
                Hsla::from(Rgba {
                    r: 0.02,
                    g: 0.59,
                    b: 0.41,
                    a: 1.0,
                })
            },
        ),
        AlertKind::Important => (
            s.md_alert_important,
            LucideIcon::CircleAlert,
            if ctx.is_dark {
                Hsla::from(Rgba {
                    r: 0.65,
                    g: 0.55,
                    b: 0.98,
                    a: 1.0,
                })
            } else {
                Hsla::from(Rgba {
                    r: 0.49,
                    g: 0.23,
                    b: 0.93,
                    a: 1.0,
                })
            },
        ),
        AlertKind::Warning => (
            s.md_alert_warning,
            LucideIcon::TriangleAlert,
            if ctx.is_dark {
                Hsla::from(Rgba {
                    r: 0.98,
                    g: 0.75,
                    b: 0.14,
                    a: 1.0,
                })
            } else {
                Hsla::from(Rgba {
                    r: 0.85,
                    g: 0.47,
                    b: 0.02,
                    a: 1.0,
                })
            },
        ),
        AlertKind::Caution => (
            s.md_alert_caution,
            LucideIcon::OctagonAlert,
            if ctx.is_dark {
                Hsla::from(Rgba {
                    r: 0.97,
                    g: 0.44,
                    b: 0.44,
                    a: 1.0,
                })
            } else {
                Hsla::from(Rgba {
                    r: 0.86,
                    g: 0.15,
                    b: 0.15,
                    a: 1.0,
                })
            },
        ),
    };

    div()
        .w_full()
        .my_2()
        .rounded(px(8.0))
        .border_1()
        .border_color(accent.opacity(if ctx.is_dark { 0.35 } else { 0.28 }))
        .bg(accent.opacity(if ctx.is_dark { 0.10 } else { 0.06 }))
        .pr_4()
        .py_3()
        .flex()
        .flex_row()
        .items_stretch()
        .gap_3()
        .child(
            div()
                .w(px(3.5))
                .ml_2p5()
                .rounded_full()
                .bg(accent)
                .flex_shrink_0(),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_color(accent)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(ctx.base_fs.max(13.0)))
                        .child(svg().path(icon.path()).size(px(16.0)).text_color(accent))
                        .child(title),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .text_color(ctx.colors.foreground.opacity(0.92))
                        .children(blocks.iter().enumerate().map(|(i, b)| {
                            let child_prefix = format!("{id_prefix}-alert-{i}");
                            render_block(&child_prefix, None, b, ctx)
                        })),
                ),
        )
        .into_any_element()
}
