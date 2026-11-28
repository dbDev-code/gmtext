//! Block-virtualized GFM Markdown preview viewport (`MarkdownView`).
//!
//! Renders flattened `MdBlock` elements via `gpui::list` (`ListState`) for
//! crisp typography, GFM tables, nested & task lists, syntax-highlighted code blocks
//! with one-click copy, clickable links, and local images.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, ClipboardItem, Context, ElementId, FontStyle, FontWeight, HighlightStyle,
    Hsla, InteractiveElement, InteractiveText, IntoElement, ListAlignment, ListState,
    ParentElement, Render, Rgba, SharedString, StatefulInteractiveElement as _, Styled, StyledText,
    Window, div, img, prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{IconName, Sizable as _};

use crate::engine::highlight_code_block;
use crate::i18n::{Locale, strings};
use crate::markdown::{MarkdownDoc, MdBlock, MdListItem, MdSpan, TableAlign};

type ScrollBlockCallback = Box<dyn Fn(usize, &mut Window, &mut App) + 'static>;

/// Virtualized Markdown preview entity.
pub struct MarkdownView {
    doc: Arc<MarkdownDoc>,
    list_state: ListState,
    font_size: f32,
    line_height_ratio: f32,
    max_width: u32,
    locale: Locale,
    copied_block: Option<(usize, Instant)>,
    on_scroll_block: Option<ScrollBlockCallback>,
    last_top_block: usize,
}

impl MarkdownView {
    pub fn new(
        doc: Arc<MarkdownDoc>,
        font_size: f32,
        line_height_ratio: f32,
        max_width: u32,
        locale: Locale,
        _cx: &mut Context<Self>,
    ) -> Self {
        let count = doc.blocks.len().max(1);
        Self {
            doc,
            list_state: ListState::new(count, ListAlignment::Top, px(240.0)),
            font_size,
            line_height_ratio,
            max_width,
            locale,
            copied_block: None,
            on_scroll_block: None,
            last_top_block: 0,
        }
    }

    pub fn set_document(&mut self, doc: Arc<MarkdownDoc>, cx: &mut Context<Self>) {
        let count = doc.blocks.len().max(1);
        self.doc = doc;
        self.list_state.reset(count);
        self.last_top_block = 0;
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
        self.list_state.scroll_to_reveal_item(clamped);
        cx.notify();
    }

    pub fn top_visible_block(&self) -> usize {
        self.list_state.logical_scroll_top().item_ix
    }
}

impl Render for MarkdownView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let top = self.top_visible_block();
        if top != self.last_top_block {
            self.last_top_block = top;
            if let Some(cb) = &self.on_scroll_block {
                cb(top, window, cx);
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
        let copied_block = self.copied_block.map(|(ix, _)| ix);
        let view_entity = cx.entity().clone();

        if doc.blocks.is_empty() {
            return div()
                .size_full()
                .bg(colors.background)
                .flex()
                .items_center()
                .justify_center()
                .text_color(colors.muted_foreground)
                .child("Empty Markdown")
                .into_any_element();
        }

        div()
            .id(ElementId::Name(
                format!("md-view-{}", cx.entity_id()).into(),
            ))
            .size_full()
            .bg(colors.background)
            .text_color(colors.foreground)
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
                    };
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
                                .child(render_block(ix, block, &ctx)),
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
}

fn render_block(block_ix: usize, block: &MdBlock, ctx: &MdRenderCtx) -> AnyElement {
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
                .child(render_spans(
                    ElementId::Name(format!("md-h-{block_ix}").into()),
                    spans,
                    ctx,
                ))
                .into_any_element()
        }

        MdBlock::Paragraph { spans, .. } => div()
            .w_full()
            .text_size(px(ctx.base_fs))
            .line_height(px(ctx.base_fs * (ctx.line_height_ratio + 0.12)))
            .child(render_spans(
                ElementId::Name(format!("md-p-{block_ix}").into()),
                spans,
                ctx,
            ))
            .into_any_element(),

        MdBlock::CodeBlock { lang, code, .. } => {
            let lang_label = lang.clone().unwrap_or_else(|| "text".to_string());
            let spans = highlight_code_block(lang.as_deref(), code, ctx.is_dark);
            let highlights: Vec<(Range<usize>, HighlightStyle)> = spans
                .into_iter()
                .filter(|sp| {
                    sp.byte_range.end <= code.len()
                        && code.is_char_boundary(sp.byte_range.start)
                        && code.is_char_boundary(sp.byte_range.end)
                })
                .map(|sp| {
                    (
                        sp.byte_range,
                        HighlightStyle {
                            color: Some(rgb_u32_to_hsla(sp.rgb)),
                            font_weight: sp.bold.then_some(FontWeight::BOLD),
                            font_style: sp.italic.then_some(FontStyle::Italic),
                            ..Default::default()
                        },
                    )
                })
                .collect();

            let code_for_copy = code.clone();
            let view_entity = ctx.view_entity.clone();
            let code_bg = if ctx.is_dark {
                ctx.colors.muted.opacity(0.45)
            } else {
                ctx.colors.muted.opacity(0.55)
            };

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
                            Button::new(("copy-code", block_ix))
                                .ghost()
                                .xsmall()
                                .icon(if ctx.copied {
                                    IconName::Check
                                } else {
                                    IconName::Copy
                                })
                                .label(if ctx.copied { s.copied } else { s.copy_code })
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        code_for_copy.clone(),
                                    ));
                                    view_entity.update(cx, |this, cx| {
                                        this.copied_block = Some((block_ix, Instant::now()));
                                        cx.notify();
                                    });
                                }),
                        ),
                )
                .child(
                    div()
                        .id(("code-scroll", block_ix))
                        .w_full()
                        .overflow_x_scroll()
                        .p_3()
                        .font_family(ctx.mono_font.clone())
                        .text_size(px((ctx.base_fs - 1.0).max(11.0)))
                        .line_height(px((ctx.base_fs - 1.0).max(11.0) * 1.5))
                        .child(
                            StyledText::new(SharedString::from(code.clone()))
                                .with_highlights(highlights),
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
            .children(
                blocks
                    .iter()
                    .enumerate()
                    .map(|(i, b)| render_block(block_ix * 1000 + i + 1, b, ctx)),
            )
            .into_any_element(),

        MdBlock::List {
            ordered_start,
            items,
            ..
        } => render_list(block_ix, *ordered_start, items, ctx),

        MdBlock::Table {
            alignments,
            headers,
            rows,
            ..
        } => render_table(block_ix, alignments, headers, rows, ctx),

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
    block_ix: usize,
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
                        ElementId::Name(format!("md-li-{block_ix}-{i}").into()),
                        &item.spans,
                        ctx,
                    )),
            );
        }
        for (ci, child_block) in item.children.iter().enumerate() {
            body = body.child(render_block(
                block_ix * 1000 + i * 32 + ci + 1,
                child_block,
                ctx,
            ));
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
    block_ix: usize,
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
        .id(("md-table", block_ix))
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
                ElementId::Name(format!("md-th-{block_ix}-{c}").into()),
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
                ElementId::Name(format!("md-td-{block_ix}-{r_idx}-{c}").into()),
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
    id: ElementId,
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
        .child(render_spans(id, spans, ctx))
        .into_any_element()
}

fn render_spans(id: ElementId, spans: &[MdSpan], ctx: &MdRenderCtx) -> AnyElement {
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

    let styled = StyledText::new(SharedString::from(full)).with_highlights(highlights);
    if link_ranges.is_empty() {
        styled.into_any_element()
    } else {
        let urls = Arc::new(link_urls);
        InteractiveText::new(id, styled)
            .on_click(link_ranges, move |ix, _, _| {
                if let Some(url) = urls.get(ix) {
                    let _ = open::that(url);
                }
            })
            .into_any_element()
    }
}

fn rgb_u32_to_hsla(rgb: u32) -> Hsla {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    Hsla::from(Rgba { r, g, b, a: 1.0 })
}

// Keep unused import lint quiet if HashSet not needed later
#[allow(dead_code)]
fn _touch_set() {
    let _ = HashSet::<usize>::new();
}
