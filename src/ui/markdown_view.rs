//! Block-virtualized GFM Markdown preview viewport (`MarkdownView`).
//!
//! Renders flattened `MdBlock` elements via `gpui::list` (`ListState`) for
//! crisp typography, GFM tables, nested & task lists, cached syntax-highlighted code blocks
//! with one-click copy, clickable external/anchor/local-file links, local images,
//! and preview text selection + `Ctrl+C` clipboard copy.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, FocusHandle,
    Focusable, FontStyle, FontWeight, HighlightStyle, Hsla, InteractiveElement, InteractiveText,
    IntoElement, ListAlignment, ListOffset, ListState, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Render, Rgba, SharedString,
    StatefulInteractiveElement as _, Styled, StyledText, TextLayout, Window, div, img,
    prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{IconName, Sizable as _};

use crate::actions::CopySelection;
use crate::engine::{LineSpan, floor_char_boundary, highlight_code_block, word_range_at};
use crate::i18n::{Locale, strings};
use crate::markdown::{
    MarkdownDoc, MdBlock, MdListItem, MdSpan, TableAlign, normalize_heading_slug,
    resolve_local_file_link,
};

type ScrollBlockCallback = Box<dyn Fn(usize, &mut Window, &mut App) + 'static>;
type CodeHighlightCache = Rc<RefCell<HashMap<(usize, bool), Arc<Vec<LineSpan>>>>>;

/// Events emitted by [`MarkdownView`] to parent [`super::tab_session::TabSession`].
#[derive(Debug, Clone)]
pub enum MarkdownViewEvent {
    OpenLocalFile(PathBuf),
    CopyFeedback { chars: usize },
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
    copied_block: Option<(usize, Instant)>,
    code_highlight_cache: CodeHighlightCache,
    rendered_texts: Rc<RefCell<Vec<RenderedMdText>>>,
    selected_text_id: Option<String>,
    selected_range: Option<Range<usize>>,
    anchor_idx: usize,
    dragging: bool,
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
        font_size: f32,
        line_height_ratio: f32,
        max_width: u32,
        locale: Locale,
        cx: &mut Context<Self>,
    ) -> Self {
        let count = doc.blocks.len().max(1);
        Self {
            doc,
            base_dir,
            list_state: ListState::new(count, ListAlignment::Top, px(240.0)),
            focus_handle: cx.focus_handle(),
            font_size,
            line_height_ratio,
            max_width,
            locale,
            copied_block: None,
            code_highlight_cache: Rc::new(RefCell::new(HashMap::new())),
            rendered_texts: Rc::new(RefCell::new(Vec::new())),
            selected_text_id: None,
            selected_range: None,
            anchor_idx: 0,
            dragging: false,
            on_scroll_block: None,
            last_top_block: 0,
        }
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
        self.code_highlight_cache.borrow_mut().clear();
        self.rendered_texts.borrow_mut().clear();
        self.selected_text_id = None;
        self.selected_range = None;
        cx.notify();
    }

    pub fn set_preferences(
        &mut self,
        font_size: f32,
        line_height_ratio: f32,
        max_width: u32,
        locale: Locale,
        cx: &mut Context<Self>,
    ) {
        self.font_size = font_size;
        self.line_height_ratio = line_height_ratio;
        self.max_width = max_width;
        self.locale = locale;
        cx.notify();
    }

    pub fn set_on_scroll(&mut self, cb: impl Fn(usize, &mut Window, &mut App) + 'static) {
        self.on_scroll_block = Some(Box::new(cb));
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
        let trimmed = url.trim();
        if let Some(fragment) = trimmed.strip_prefix('#') {
            let target_slug = normalize_heading_slug(fragment);
            if let Some(toc_hit) = self.doc.toc.iter().find(|item| {
                normalize_heading_slug(&item.title) == target_slug
                    || item.title.eq_ignore_ascii_case(fragment)
            }) {
                self.scroll_to_block(toc_hit.block_idx, cx);
                return;
            }
        }

        if let Some(local_path) = resolve_local_file_link(trimmed, self.base_dir.as_deref()) {
            cx.emit(MarkdownViewEvent::OpenLocalFile(local_path));
            return;
        }

        let _ = open::that(trimmed);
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

    pub fn copy_selection(&mut self, cx: &mut Context<Self>) {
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
        let view_entity = cx.entity().clone();
        let code_cache = Rc::clone(&self.code_highlight_cache);
        let rendered_texts = Rc::clone(&self.rendered_texts);
        let selected_text_id = self.selected_text_id.clone();
        let selected_range = self.selected_range.clone();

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
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_action(cx.listener(Self::act_copy))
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
                        copied: copied_block == Some(ix),
                        view_entity: view_entity.clone(),
                        code_cache: Rc::clone(&code_cache),
                        rendered_texts: Rc::clone(&rendered_texts),
                        selected_text_id: selected_text_id.clone(),
                        selected_range: selected_range.clone(),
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
            .vertical_scrollbar(&self.list_state)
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
    copied: bool,
    view_entity: gpui::Entity<MarkdownView>,
    code_cache: CodeHighlightCache,
    rendered_texts: Rc<RefCell<Vec<RenderedMdText>>>,
    selected_text_id: Option<String>,
    selected_range: Option<Range<usize>>,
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

        MdBlock::CodeBlock { lang, code, .. } => {
            let lang_label = lang.clone().unwrap_or_else(|| "text".to_string());
            let cache_ix = top_block_ix.unwrap_or_else(|| stable_hash_str(id_prefix));
            let spans = {
                let mut cache = ctx.code_cache.borrow_mut();
                if let Some(hit) = cache.get(&(cache_ix, ctx.is_dark)) {
                    Arc::clone(hit)
                } else {
                    let computed =
                        Arc::new(highlight_code_block(lang.as_deref(), code, ctx.is_dark));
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

            if ctx.selected_text_id.as_deref() == Some(code_text_id.as_str())
                && let Some(sel) = &ctx.selected_range
                && !sel.is_empty()
                && sel.end <= code.len()
                && code.is_char_boundary(sel.start)
                && code.is_char_boundary(sel.end)
            {
                highlights.push((
                    sel.clone(),
                    HighlightStyle {
                        background_color: Some(ctx.colors.selection),
                        ..Default::default()
                    },
                ));
            }

            let code_for_copy = code.clone();
            let view_entity = ctx.view_entity.clone();
            let copy_block_ix = top_block_ix.unwrap_or(0);
            let code_bg = if ctx.is_dark {
                ctx.colors.muted.opacity(0.45)
            } else {
                ctx.colors.muted.opacity(0.55)
            };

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
                .w_full()
                .my_1p5()
                .rounded_md()
                .border_1()
                .border_color(ctx.colors.border.opacity(0.75))
                .bg(code_bg)
                .overflow_hidden()
                .child(
                    div()
                        .w_full()
                        .px_3()
                        .py_1()
                        .flex()
                        .items_center()
                        .justify_between()
                        .border_b_1()
                        .border_color(ctx.colors.border.opacity(0.5))
                        .bg(ctx.colors.muted.opacity(0.65))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_family(ctx.mono_font.clone())
                                .text_color(ctx.colors.muted_foreground)
                                .child(lang_label),
                        )
                        .child(
                            Button::new(ElementId::Name(format!("{id_prefix}-copy-btn").into()))
                                .ghost()
                                .xsmall()
                                .icon(if ctx.copied {
                                    IconName::Check
                                } else {
                                    IconName::Copy
                                })
                                .label(if ctx.copied { s.copied } else { s.copy_code })
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        code_for_copy.clone(),
                                    ));
                                    view_entity.update(cx, |this, cx| {
                                        this.copied_block = Some((copy_block_ix, Instant::now()));
                                        cx.notify();
                                    });
                                }),
                        ),
                )
                .child(
                    div()
                        .id(ElementId::Name(format!("{id_prefix}-code-scroll").into()))
                        .relative()
                        .w_full()
                        .overflow_x_scroll()
                        .p_3()
                        .font_family(ctx.mono_font.clone())
                        .text_size(px((ctx.base_fs - 1.0).max(11.0)))
                        .line_height(px((ctx.base_fs - 1.0).max(11.0) * 1.5))
                        .child(styled_code)
                        .child(
                            gpui::canvas(
                                move |bounds, _, _| bounds_writer.set(Some(bounds)),
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .size_full(),
                        ),
                )
                .into_any_element()
        }

        MdBlock::BlockQuote { blocks, .. } => div()
            .w_full()
            .my_1()
            .pl_4()
            .pr_3()
            .py_1p5()
            .border_l_4()
            .border_color(ctx.colors.primary.opacity(0.7))
            .bg(ctx.colors.muted.opacity(0.28))
            .rounded_r_sm()
            .text_color(ctx.colors.muted_foreground)
            .flex()
            .flex_col()
            .gap_1p5()
            .children(blocks.iter().enumerate().map(|(i, b)| {
                let child_prefix = format!("{id_prefix}-q{i}");
                render_block(&child_prefix, None, b, ctx)
            }))
            .into_any_element(),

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

        MdBlock::Image {
            alt,
            url,
            resolved_path,
            ..
        } => {
            if let Some(path) = resolved_path {
                div()
                    .w_full()
                    .my_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        img(path.clone())
                            .max_w(px(820.0))
                            .rounded_md()
                            .border_1()
                            .border_color(ctx.colors.border.opacity(0.5)),
                    )
                    .when(!alt.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(ctx.colors.muted_foreground)
                                .child(alt.clone()),
                        )
                    })
                    .into_any_element()
            } else {
                div()
                    .w_full()
                    .my_1p5()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(ctx.colors.border)
                    .bg(ctx.colors.muted.opacity(0.35))
                    .text_size(px(12.5))
                    .text_color(ctx.colors.muted_foreground)
                    .child(format!(
                        "{}: {} ({})",
                        s.image_missing,
                        if alt.is_empty() {
                            "image"
                        } else {
                            alt.as_str()
                        },
                        url
                    ))
                    .into_any_element()
            }
        }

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
        .rounded_md()
        .border_1()
        .border_color(ctx.colors.border)
        .flex()
        .flex_col();

    if !headers.is_empty() {
        let mut head_row = div()
            .w_full()
            .flex()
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
        let start = full.len();
        full.push_str(&span.text);
        let end = full.len();
        if start == end {
            continue;
        }

        let has_style =
            span.bold || span.italic || span.strikethrough || span.code || span.link_url.is_some();

        if has_style {
            let mut hs = HighlightStyle::default();
            if span.bold {
                hs.font_weight = Some(FontWeight::BOLD);
            }
            if span.italic {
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

    if ctx.selected_text_id.as_deref() == Some(text_id)
        && let Some(sel) = &ctx.selected_range
        && !sel.is_empty()
        && sel.end <= full.len()
        && full.is_char_boundary(sel.start)
        && full.is_char_boundary(sel.end)
    {
        highlights.push((
            sel.clone(),
            HighlightStyle {
                background_color: Some(ctx.colors.selection),
                ..Default::default()
            },
        ));
    }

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
