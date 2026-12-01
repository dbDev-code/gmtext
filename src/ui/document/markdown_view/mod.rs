//! Block-virtualized GFM Markdown preview viewport (`MarkdownView`).
//!
//! Renders flattened `MdBlock` elements via `gpui::list` (`ListState`) for
//! crisp typography, GFM tables, nested & task lists, cached syntax-highlighted code blocks
//! with one-click copy, clickable external/anchor/local-file links, local images,
//! and preview text selection + `Ctrl+C` clipboard copy.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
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
use crate::engine::{
    LineSpan, MAX_COPY_BYTES, SearchOptions, floor_char_boundary, highlight_code_block,
    word_range_at,
};
use crate::i18n::{Locale, strings};
use crate::markdown::{
    AlertKind, ImageDisplay, ImageNotice, LinkTarget, MarkdownDoc, MathNode, MdBlock, MdListItem,
    MdSpan, MermaidDiagram, ResolvedImage, TableAlign, classify_link, collect_remote_image_urls,
    enqueue_remote_image_fetch, find_anchor_block, format_inline_math,
    lookup_remote_image_in_memory, parse_math, parse_mermaid, plan_image,
    resolve_or_fetch_remote_image_blocking,
};
use crate::ui::common::virtual_scrollbar::ProportionalListScrollHandle;
use crate::ui::document::math_view::{MathRenderProps, render_math_block};
use crate::ui::document::mermaid_view::render_mermaid_inline;
use crate::ui::styles::{MarkdownStyleSpec, active_style_spec};

mod image;
mod mouse;
mod render;

use render::render_block;

type ScrollBlockCallback = Box<dyn Fn(usize, &mut Window, &mut App) + 'static>;
type CodeHighlightCache = Rc<RefCell<HashMap<(usize, bool), Arc<Vec<LineSpan>>>>>;
type MermaidParseCache = Rc<RefCell<HashMap<usize, Option<Arc<MermaidDiagram>>>>>;
type MathParseCache = Rc<RefCell<HashMap<usize, Arc<Vec<MathNode>>>>>;
type InlineMathCache = Rc<RefCell<HashMap<String, String>>>;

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
    mermaid_cache: MermaidParseCache,
    math_cache: MathParseCache,
    inline_math_cache: InlineMathCache,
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
            mermaid_cache: Rc::new(RefCell::new(HashMap::new())),
            math_cache: Rc::new(RefCell::new(HashMap::new())),
            inline_math_cache: Rc::new(RefCell::new(HashMap::new())),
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
        self.mermaid_cache.borrow_mut().clear();
        self.math_cache.borrow_mut().clear();
        self.inline_math_cache.borrow_mut().clear();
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
            SearchOptions {
                query: self.search_query.clone(),
                case_sensitive,
                use_regex: true,
            }
            .compile_line_regex()
            .ok()
            .flatten()
        };
        cx.notify();
    }

    fn trigger_remote_image_fetches(&self, cx: &mut Context<Self>) {
        let pending: VecDeque<String> = collect_remote_image_urls(&self.doc)
            .into_iter()
            .filter(|url| enqueue_remote_image_fetch(url))
            .collect();
        if pending.is_empty() {
            return;
        }
        let workers = pending.len().min(4);
        let queue = Arc::new(parking_lot::Mutex::new(pending));
        for _ in 0..workers {
            let q = Arc::clone(&queue);
            cx.spawn(async move |this, cx| {
                loop {
                    let next_url = q.lock().pop_front();
                    let Some(url) = next_url else {
                        break;
                    };
                    let _ = cx
                        .background_executor()
                        .spawn(async move { resolve_or_fetch_remote_image_blocking(&url) })
                        .await;
                    if this
                        .update(cx, |this, cx| {
                            this.list_state.remeasure_items(0..this.doc.blocks.len());
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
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

    /// Scrolls with one preceding block of headroom so the target isn't covered by the search bar.
    pub fn scroll_to_block_for_search(&mut self, block_idx: usize, cx: &mut Context<Self>) {
        if self.doc.blocks.is_empty() {
            return;
        }
        let clamped = block_idx.min(self.doc.blocks.len() - 1);
        self.list_state.scroll_to(ListOffset {
            item_ix: clamped.saturating_sub(1),
            offset_in_item: px(0.),
        });
        cx.notify();
    }

    pub fn top_visible_block(&self) -> usize {
        self.list_state.logical_scroll_top().item_ix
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
        let markdown_style = active_style_spec(cx).markdown;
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
        let mermaid_cache = Rc::clone(&self.mermaid_cache);
        let math_cache = Rc::clone(&self.math_cache);
        let inline_math_cache = Rc::clone(&self.inline_math_cache);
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
                                ent.update(cx, |this, cx| {
                                    this.list_state.remeasure_items(0..this.doc.blocks.len());
                                    cx.notify();
                                });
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
                        style: markdown_style,
                        mono_font: mono_font.clone(),
                        locale,
                        load_remote_images,
                        copied_block,
                        mermaid_source_blocks: Rc::clone(&mermaid_source_blocks),
                        available_diagram_width,
                        view_entity: view_entity.clone(),
                        code_cache: Rc::clone(&code_cache),
                        mermaid_cache: Rc::clone(&mermaid_cache),
                        math_cache: Rc::clone(&math_cache),
                        inline_math_cache: Rc::clone(&inline_math_cache),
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
    style: MarkdownStyleSpec,
    mono_font: SharedString,
    locale: Locale,
    load_remote_images: bool,
    copied_block: Option<usize>,
    mermaid_source_blocks: Rc<HashSet<usize>>,
    available_diagram_width: f32,
    view_entity: gpui::Entity<MarkdownView>,
    code_cache: CodeHighlightCache,
    mermaid_cache: MermaidParseCache,
    math_cache: MathParseCache,
    inline_math_cache: InlineMathCache,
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
