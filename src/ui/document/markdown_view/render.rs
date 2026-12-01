//! Block, list, table and span rendering.

use super::image::render_image;
use super::*;

const MAX_RENDER_NESTING_DEPTH: usize = 8;

/// Unwraps nested non-alert blockquotes iteratively in document order.
fn flatten_deep_blocks<'a>(blocks: &'a [MdBlock]) -> Vec<&'a MdBlock> {
    let mut flat = Vec::with_capacity(blocks.len());
    let mut stack: Vec<&'a MdBlock> = blocks.iter().rev().collect();
    while let Some(block) = stack.pop() {
        match block {
            MdBlock::BlockQuote {
                alert: None,
                blocks: inner,
                ..
            } => {
                for child in inner.iter().rev() {
                    stack.push(child);
                }
            }
            other => flat.push(other),
        }
    }
    flat
}

pub(super) fn render_block(
    id_prefix: &str,
    top_block_ix: Option<usize>,
    block: &MdBlock,
    ctx: &MdRenderCtx,
) -> AnyElement {
    render_block_at_depth(id_prefix, top_block_ix, block, ctx, 0)
}

fn render_block_at_depth(
    id_prefix: &str,
    top_block_ix: Option<usize>,
    block: &MdBlock,
    ctx: &MdRenderCtx,
    depth: usize,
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
                    d.border_b_1()
                        .border_color(ctx.colors.border.opacity(ctx.style.heading_divider_opacity))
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
                .rounded(px(ctx.style.card_radius))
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
                let mut cache = ctx.mermaid_cache.borrow_mut();
                if let Some(hit) = cache.get(&block_key) {
                    hit.clone()
                } else {
                    let parsed = parse_mermaid(code).map(Arc::new);
                    cache.insert(block_key, parsed.clone());
                    parsed
                }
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
                            .cursor_pointer()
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
                    .cursor_pointer()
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
                    .cursor_pointer()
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
                    .rounded_bl(px((ctx.style.code_block_radius - 1.0).max(0.0)))
                    .rounded_br(px((ctx.style.code_block_radius - 1.0).max(0.0)))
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
                .rounded(px(ctx.style.code_block_radius))
                .border_1()
                .border_color(ctx.colors.border.opacity(0.75))
                .bg(code_bg)
                .child(
                    div()
                        .w_full()
                        .px_3()
                        .py_1()
                        .rounded_tl(px((ctx.style.code_block_radius - 1.0).max(0.0)))
                        .rounded_tr(px((ctx.style.code_block_radius - 1.0).max(0.0)))
                        .flex()
                        .items_center()
                        .justify_between()
                        .border_b_1()
                        .border_color(ctx.colors.border.opacity(0.55))
                        .bg(header_bg)
                        .child(
                            div()
                                .px_1p5()
                                .rounded(px(ctx.style.inline_code_radius))
                                .bg(ctx.colors.muted.opacity(0.45))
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
            let nodes = {
                let mut cache = ctx.math_cache.borrow_mut();
                if let Some(hit) = cache.get(&block_key) {
                    Arc::clone(hit)
                } else {
                    let parsed = Arc::new(parse_math(tex));
                    cache.insert(block_key, Arc::clone(&parsed));
                    parsed
                }
            };
            render_math_block(
                MathRenderProps {
                    id_prefix,
                    tex,
                    nodes: &nodes,
                    base_fs: ctx.base_fs,
                    is_dark: ctx.is_dark,
                    card_radius: ctx.style.code_block_radius,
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
            Some(kind) => render_alert_blockquote(id_prefix, *kind, blocks, ctx, depth + 1),
            None if depth >= MAX_RENDER_NESTING_DEPTH => {
                let flat = flatten_deep_blocks(blocks);
                div()
                    .w_full()
                    .my_1()
                    .pl_3()
                    .pr_2()
                    .py_1p5()
                    .border_l(px(ctx.style.quote_bar_width.max(1.0)))
                    .border_color(ctx.colors.primary.opacity(0.45))
                    .bg(ctx.colors.muted.opacity(ctx.style.quote_bg_opacity * 0.65))
                    .rounded_r(px(ctx.style.quote_radius * 0.6))
                    .text_color(ctx.colors.muted_foreground)
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(flat.into_iter().enumerate().map(|(i, b)| {
                        let child_prefix = format!("{id_prefix}-flat-{i}");
                        render_block_at_depth(&child_prefix, None, b, ctx, MAX_RENDER_NESTING_DEPTH)
                    }))
                    .into_any_element()
            }
            None => div()
                .w_full()
                .my_1p5()
                .pl_4()
                .pr_3()
                .py_2()
                .border_l(px(ctx.style.quote_bar_width.max(1.0)))
                .border_color(ctx.colors.primary.opacity(0.7))
                .bg(ctx.colors.muted.opacity(ctx.style.quote_bg_opacity))
                .rounded_r(px(ctx.style.quote_radius))
                .text_color(ctx.colors.muted_foreground)
                .flex()
                .flex_col()
                .gap_1p5()
                .children(blocks.iter().enumerate().map(|(i, b)| {
                    let child_prefix = format!("{id_prefix}-q{i}");
                    render_block_at_depth(&child_prefix, None, b, ctx, depth + 1)
                }))
                .into_any_element(),
        },

        MdBlock::List {
            ordered_start,
            items,
            ..
        } => render_list(id_prefix, *ordered_start, items, ctx, depth),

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
    depth: usize,
) -> AnyElement {
    let mut col = div().w_full().flex().flex_col().gap_1().pl_2();
    for (i, item) in items.iter().enumerate() {
        let marker: AnyElement = if let Some(checked) = item.checked {
            div()
                .w(px(16.0))
                .h(px(16.0))
                .mt(px(3.0))
                .rounded(px((ctx.style.inline_code_radius * 0.75).clamp(2.0, 4.0)))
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
        if depth >= MAX_RENDER_NESTING_DEPTH {
            // Render deeply nested list/blockquote subtrees iteratively so deeply nested lists
            // cannot overflow the stack during UI layout.
            enum DeepItem<'a> {
                Block(&'a MdBlock),
                ListItem(&'a MdListItem),
            }
            let mut stack: Vec<DeepItem<'_>> =
                item.children.iter().rev().map(DeepItem::Block).collect();
            let mut flat_ix = 0usize;
            while let Some(next) = stack.pop() {
                match next {
                    DeepItem::Block(MdBlock::BlockQuote {
                        alert: None,
                        blocks,
                        ..
                    }) => {
                        for b in blocks.iter().rev() {
                            stack.push(DeepItem::Block(b));
                        }
                    }
                    DeepItem::Block(MdBlock::List { items: sub, .. }) => {
                        for li in sub.iter().rev() {
                            stack.push(DeepItem::ListItem(li));
                        }
                    }
                    DeepItem::ListItem(li) => {
                        if !li.spans.is_empty() {
                            body = body.child(
                                div()
                                    .text_size(px(ctx.base_fs))
                                    .line_height(px(ctx.base_fs * 1.6))
                                    .child(render_spans(
                                        &format!("{id_prefix}-li-{i}-flat-{flat_ix}"),
                                        &li.spans,
                                        ctx,
                                    )),
                            );
                            flat_ix += 1;
                        }
                        for b in li.children.iter().rev() {
                            stack.push(DeepItem::Block(b));
                        }
                    }
                    DeepItem::Block(leaf) => {
                        let child_prefix = format!("{id_prefix}-li-{i}-leaf-{flat_ix}");
                        body = body.child(render_block_at_depth(
                            &child_prefix,
                            None,
                            leaf,
                            ctx,
                            MAX_RENDER_NESTING_DEPTH,
                        ));
                        flat_ix += 1;
                    }
                }
            }
        } else {
            for (ci, child_block) in item.children.iter().enumerate() {
                let child_prefix = format!("{id_prefix}-li-{i}-c{ci}");
                body = body.child(render_block_at_depth(
                    &child_prefix,
                    None,
                    child_block,
                    ctx,
                    depth + 1,
                ));
            }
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
        .rounded(px(ctx.style.card_radius))
        .border_1()
        .border_color(ctx.colors.border)
        .flex()
        .flex_col();

    if !headers.is_empty() {
        let mut head_row = div()
            .w_full()
            .flex()
            .rounded_tl(px((ctx.style.card_radius - 1.0).max(0.0)))
            .rounded_tr(px((ctx.style.card_radius - 1.0).max(0.0)))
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
            let mut cache = ctx.inline_math_cache.borrow_mut();
            if let Some(hit) = cache.get(&span.text) {
                Cow::Owned(hit.clone())
            } else {
                let formatted = format_inline_math(&span.text);
                if cache.len() >= 2048 {
                    cache.clear();
                }
                cache.insert(span.text.clone(), formatted.clone());
                Cow::Owned(formatted)
            }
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
    depth: usize,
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
        .rounded(px(ctx.style.card_radius))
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
                            render_block_at_depth(
                                &child_prefix,
                                None,
                                b,
                                ctx,
                                depth.min(MAX_RENDER_NESTING_DEPTH),
                            )
                        })),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatten_deep_blocks_unwraps_32_nested_blockquotes_iteratively() {
        let leaf = MdBlock::Paragraph {
            spans: vec![MdSpan {
                text: "deep leaf".into(),
                bold: false,
                italic: false,
                strikethrough: false,
                code: false,
                math: false,
                link_url: None,
            }],
            source_lines: 0..1,
        };
        let mut current = leaf;
        for _ in 0..32 {
            current = MdBlock::BlockQuote {
                alert: None,
                blocks: vec![current],
                source_lines: 0..1,
            };
        }
        let wrapped = [current];
        let flat = flatten_deep_blocks(&wrapped);
        assert_eq!(flat.len(), 1);
        assert!(matches!(flat[0], MdBlock::Paragraph { .. }));
    }
}
