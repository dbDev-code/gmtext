//! Native GPUI LaTeX display-math renderer (`\frac`, `\sqrt`, scripts, limits, matrices).

use gpui::{
    AnyElement, App, ClipboardItem, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement, Rgba, SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{IconName, Sizable as _, ThemeColor};

use crate::markdown::{MathNode, MathStyle, parse_math};

pub struct MathRenderProps<'a> {
    pub id_prefix: &'a str,
    pub tex: &'a str,
    pub base_fs: f32,
    pub is_dark: bool,
    pub colors: &'a ThemeColor,
    pub mono_font: SharedString,
    pub copied: bool,
    pub copy_label: &'static str,
    pub copied_label: &'static str,
}

pub fn render_math_block(
    props: MathRenderProps<'_>,
    on_copy: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let nodes = parse_math(props.tex);
    let formula_fs = (props.base_fs + 1.5).clamp(13.0, 26.0);
    let card_bg = if props.is_dark {
        props.colors.muted.opacity(0.32)
    } else {
        props.colors.muted.opacity(0.45)
    };
    let tex_copy = props.tex.to_string();

    div()
        .w_full()
        .my_2()
        .rounded(px(8.0))
        .border_1()
        .border_color(props.colors.border.opacity(0.65))
        .bg(card_bg)
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .px_3()
                .pt_1p5()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_family(props.mono_font.clone())
                        .text_color(props.colors.muted_foreground.opacity(0.75))
                        .child("LaTeX"),
                )
                .child(
                    Button::new(ElementId::Name(format!("{}-math-copy", props.id_prefix).into()))
                        .ghost()
                        .xsmall()
                        .icon(if props.copied {
                            IconName::Check
                        } else {
                            IconName::Copy
                        })
                        .label(if props.copied {
                            props.copied_label
                        } else {
                            props.copy_label
                        })
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            cx.write_to_clipboard(ClipboardItem::new_string(tex_copy.clone()));
                            on_copy(window, cx);
                        }),
                ),
        )
        .child(
            div()
                .id(ElementId::Name(
                    format!("{}-math-scroll", props.id_prefix).into(),
                ))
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
                        .px_5()
                        .pt_1p5()
                        .pb_3p5()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(props.colors.foreground)
                        .child(render_nodes(&nodes, formula_fs, &props)),
                ),
        )
        .into_any_element()
}

fn render_nodes(nodes: &[MathNode], fs: f32, props: &MathRenderProps<'_>) -> AnyElement {
    if nodes.is_empty() {
        return div().into_any_element();
    }
    div()
        .flex()
        .flex_row()
        .items_center()
        .children(nodes.iter().map(|n| render_node(n, fs, props)))
        .into_any_element()
}

fn render_node(node: &MathNode, fs: f32, props: &MathRenderProps<'_>) -> AnyElement {
    let fg = props.colors.foreground;
    let accent_math = if props.is_dark {
        gpui::Hsla::from(Rgba {
            r: 0.78,
            g: 0.87,
            b: 1.0,
            a: 1.0,
        })
    } else {
        fg
    };

    match node {
        MathNode::Text(t) => div()
            .text_size(px(fs))
            .line_height(px(fs * 1.25))
            .text_color(fg)
            .when(t == ",", |d| d.pr(px(4.0)))
            .child(SharedString::from(t.clone()))
            .into_any_element(),

        MathNode::Ident(s) => div()
            .text_size(px(fs))
            .line_height(px(fs * 1.25))
            .italic()
            .text_color(accent_math)
            .child(SharedString::from(s.clone()))
            .into_any_element(),

        MathNode::Op(op) => {
            let is_big = matches!(
                op.as_str(),
                "∑" | "∏" | "∐" | "∫" | "∬" | "∭" | "∮" | "⋃" | "⋂"
            );
            let op_fs = if is_big { fs * 1.45 } else { fs };
            div()
                .px(px(if is_big { 4.0 } else { 3.5 }))
                .text_size(px(op_fs))
                .line_height(px(op_fs * 1.15))
                .text_color(fg)
                .child(SharedString::from(op.clone()))
                .into_any_element()
        }

        MathNode::Group(inner) => render_nodes(inner, fs, props),

        MathNode::Space(w) => div().w(px(*w)).h(px(1.0)).into_any_element(),

        MathNode::Styled { style, body } => {
            let inner = render_nodes(body, fs, props);
            let mut wrap = div();
            wrap = match style {
                MathStyle::Bold => wrap.font_weight(FontWeight::BOLD),
                MathStyle::Monospace => wrap.font_family(props.mono_font.clone()),
                _ => wrap,
            };
            wrap.child(inner).into_any_element()
        }

        MathNode::Frac { num, den } => {
            let sub_fs = (fs * 0.84).max(10.5);
            div()
                .mx_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .px_1p5()
                        .pb(px(2.0))
                        .flex()
                        .justify_center()
                        .child(render_nodes(num, sub_fs, props)),
                )
                .child(div().w_full().min_w(px(14.0)).h(px(1.2)).bg(fg.opacity(0.85)))
                .child(
                    div()
                        .px_1p5()
                        .pt(px(2.5))
                        .flex()
                        .justify_center()
                        .child(render_nodes(den, sub_fs, props)),
                )
                .into_any_element()
        }

        MathNode::Sqrt { index, body } => {
            let idx_fs = (fs * 0.65).max(9.5);
            div()
                .mx_0p5()
                .flex()
                .flex_row()
                .items_end()
                .when_some(index.as_ref(), |d, idx_nodes| {
                    d.child(
                        div()
                            .mb(px(fs * 0.55))
                            .mr(px(-2.0))
                            .child(render_nodes(idx_nodes, idx_fs, props)),
                    )
                })
                .child(
                    div()
                        .text_size(px(fs * 1.25))
                        .line_height(px(fs * 1.25))
                        .mr(px(1.0))
                        .text_color(fg)
                        .child("√"),
                )
                .child(
                    div()
                        .border_t_1()
                        .border_color(fg.opacity(0.85))
                        .pt(px(2.0))
                        .px_1()
                        .child(render_nodes(body, fs, props)),
                )
                .into_any_element()
        }

        MathNode::Script {
            base,
            sub,
            sup,
            limits,
        } => {
            let script_fs = (fs * 0.72).max(10.0);
            if *limits {
                div()
                    .mx_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .when_some(sup.as_ref(), |d, s| {
                        d.child(
                            div()
                                .mb(px(-2.0))
                                .child(render_nodes(s, script_fs, props)),
                        )
                    })
                    .child(render_node(base, fs, props))
                    .when_some(sub.as_ref(), |d, s| {
                        d.child(
                            div()
                                .mt(px(-2.0))
                                .child(render_nodes(s, script_fs, props)),
                        )
                    })
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(render_node(base, fs, props))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .justify_between()
                            .ml(px(0.5))
                            .when_some(sup.as_ref(), |d, s| {
                                d.child(
                                    div()
                                        .mb(px(if sub.is_some() { 1.0 } else { fs * 0.42 }))
                                        .child(render_nodes(s, script_fs, props)),
                                )
                            })
                            .when_some(sub.as_ref(), |d, s| {
                                d.child(
                                    div()
                                        .mt(px(if sup.is_some() { 1.0 } else { fs * 0.42 }))
                                        .child(render_nodes(s, script_fs, props)),
                                )
                            }),
                    )
                    .into_any_element()
            }
        }

        MathNode::Delimited { left, right, body } => {
            let delim_fs = (fs * 1.25).max(15.0);
            div()
                .flex()
                .flex_row()
                .items_center()
                .when(!left.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(delim_fs))
                            .text_color(fg.opacity(0.9))
                            .mr_0p5()
                            .child(SharedString::from(left.clone())),
                    )
                })
                .child(render_nodes(body, fs, props))
                .when(!right.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(delim_fs))
                            .text_color(fg.opacity(0.9))
                            .ml_0p5()
                            .child(SharedString::from(right.clone())),
                    )
                })
                .into_any_element()
        }

        MathNode::Matrix { left, right, rows } => {
            let row_count = rows.len().max(1) as f32;
            let delim_fs = (fs * (0.95 + 0.55 * row_count)).clamp(fs * 1.4, fs * 3.6);
            let grid = div()
                .flex()
                .flex_col()
                .gap_1p5()
                .px_1p5()
                .children(rows.iter().map(|row| {
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .children(row.iter().map(|cell| {
                            div()
                                .min_w(px(16.0))
                                .flex()
                                .justify_center()
                                .child(render_nodes(cell, fs * 0.94, props))
                        }))
                }));

            div()
                .mx_1()
                .flex()
                .flex_row()
                .items_center()
                .when(!left.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(delim_fs))
                            .line_height(px(delim_fs))
                            .text_color(fg.opacity(0.85))
                            .child(SharedString::from(left.clone())),
                    )
                })
                .child(grid)
                .when(!right.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(delim_fs))
                            .line_height(px(delim_fs))
                            .text_color(fg.opacity(0.85))
                            .child(SharedString::from(right.clone())),
                    )
                })
                .into_any_element()
        }
    }
}
