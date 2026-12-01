//! Native hybrid GPUI renderer for parsed [`MermaidDiagram`] layouts.
//!
//! Supports arbitrary proportional scaling (`scale`):
//! - [`render_mermaid_inline`] fits the entire diagram into the reading column
//!   without horizontal cutoff and opens the zoom/pan lightbox on click.
//! - [`render_mermaid_canvas`] renders the diagram at any zoom factor (`0.25`..`3.0`)
//!   inside the full-window interactive lightbox.

use std::sync::Arc;

use gpui::{
    AnyElement, App, CursorStyle, ElementId, FontWeight, Hsla, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement, PathBuilder, Pixels, Rgba, SharedString, Styled,
    Window, canvas, div, point, prelude::FluentBuilder as _, px,
};
use gpui_component::ThemeColor;

use crate::markdown::{EdgeStyle, FlowNodeLayout, MermaidDiagram, NodeShape, SequenceItemLayout};

/// Renders the entire Mermaid diagram scaled proportionally to fit `available_width`,
/// and invokes `on_open_lightbox` when clicked.
pub fn render_mermaid_inline(
    id_prefix: &str,
    diagram: &Arc<MermaidDiagram>,
    available_width: f32,
    is_dark: bool,
    colors: &ThemeColor,
    on_open_lightbox: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let (nat_w, _) = diagram.size();
    let usable_w = (available_width - 24.0).max(200.0);
    let fit_scale = if nat_w > usable_w && nat_w > 0.0 {
        (usable_w / nat_w).clamp(0.28, 1.0)
    } else {
        1.0
    };

    div()
        .id(ElementId::Name(
            format!("{id_prefix}-mermaid-inline").into(),
        ))
        .w_full()
        .px_3()
        .py_3()
        .rounded_bl(px(7.0))
        .rounded_br(px(7.0))
        .flex()
        .justify_center()
        .items_center()
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            on_open_lightbox(window, cx);
        })
        .child(render_mermaid_canvas(diagram, fit_scale, is_dark, colors))
        .into_any_element()
}

/// Renders a Mermaid diagram at an explicit zoom `scale` factor.
pub fn render_mermaid_canvas(
    diagram: &Arc<MermaidDiagram>,
    scale: f32,
    is_dark: bool,
    colors: &ThemeColor,
) -> AnyElement {
    let s = scale.clamp(0.25, 3.0);
    match diagram.as_ref() {
        MermaidDiagram::Flowchart(_) => render_flowchart(diagram, s, is_dark, colors),
        MermaidDiagram::Sequence(_) => render_sequence(diagram, s, is_dark, colors),
    }
}

fn render_flowchart(
    diagram: &Arc<MermaidDiagram>,
    s: f32,
    is_dark: bool,
    colors: &ThemeColor,
) -> AnyElement {
    let MermaidDiagram::Flowchart(layout) = diagram.as_ref() else {
        return div().into_any_element();
    };
    let w = (layout.width * s).ceil();
    let h = (layout.height * s).ceil();

    let edge_color = colors
        .muted_foreground
        .opacity(if is_dark { 0.85 } else { 0.88 });
    let node_bg = if is_dark {
        Hsla::from(Rgba {
            r: 0.14,
            g: 0.17,
            b: 0.22,
            a: 0.96,
        })
    } else {
        Hsla::from(Rgba {
            r: 0.99,
            g: 0.99,
            b: 1.0,
            a: 1.0,
        })
    };
    let node_border = colors.primary.opacity(if is_dark { 0.52 } else { 0.42 });
    let label_pill_bg = colors.background.opacity(if is_dark { 0.95 } else { 0.98 });

    let diagram_for_paint = Arc::clone(diagram);
    let paths_canvas = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let MermaidDiagram::Flowchart(layout) = diagram_for_paint.as_ref() else {
                return;
            };
            let ox = bounds.origin.x;
            let oy = bounds.origin.y;

            for d in layout
                .nodes
                .iter()
                .filter(|n| n.shape == NodeShape::Diamond)
            {
                let pts = [
                    point(ox + px((d.x + d.w * 0.5) * s), oy + px(d.y * s)),
                    point(ox + px((d.x + d.w) * s), oy + px((d.y + d.h * 0.5) * s)),
                    point(ox + px((d.x + d.w * 0.5) * s), oy + px((d.y + d.h) * s)),
                    point(ox + px(d.x * s), oy + px((d.y + d.h * 0.5) * s)),
                ];
                let mut fill_pb = PathBuilder::fill();
                fill_pb.add_polygon(&pts, true);
                if let Ok(path) = fill_pb.build() {
                    window.paint_path(path, node_bg);
                }
                let mut stroke_pb = PathBuilder::stroke(px((1.2 * s).clamp(0.8, 2.2)));
                stroke_pb.add_polygon(&pts, true);
                if let Ok(path) = stroke_pb.build() {
                    window.paint_path(path, node_border);
                }
            }

            for edge in &layout.edges {
                if edge.points.len() < 2 {
                    continue;
                }
                let scaled_pts: Vec<(f32, f32)> = edge
                    .points
                    .iter()
                    .map(|&(px0, py0)| (px0 * s, py0 * s))
                    .collect();
                let base_w = match edge.style {
                    EdgeStyle::Thick => 2.2,
                    _ => 1.4,
                };
                let stroke_w = px((base_w * s).clamp(0.85, 3.0));
                let mut pb = PathBuilder::stroke(stroke_w);
                if edge.style == EdgeStyle::Dashed {
                    let dash = px((4.8 * s).clamp(2.5, 9.0));
                    let gap = px((3.8 * s).clamp(2.0, 7.0));
                    pb = pb.dash_array(&[dash, gap]);
                }
                paint_smooth_polyline(&mut pb, ox, oy, &scaled_pts, (7.0 * s).clamp(3.0, 12.0));
                if let Ok(path) = pb.build() {
                    window.paint_path(path, edge_color);
                }

                if edge.has_arrow && scaled_pts.len() >= 2 {
                    let prev = scaled_pts[scaled_pts.len() - 2];
                    let tip = scaled_pts[scaled_pts.len() - 1];
                    paint_arrowhead(ox, oy, prev, tip, s, edge_color, window);
                }
                if edge.bidirectional && scaled_pts.len() >= 2 {
                    let prev = scaled_pts[1];
                    let tip = scaled_pts[0];
                    paint_arrowhead(ox, oy, prev, tip, s, edge_color, window);
                }
            }
        },
    )
    .absolute()
    .size_full();

    let subgraphs_layer = layout.subgraphs.iter().map(|sg| {
        div()
            .absolute()
            .left(px(sg.x * s))
            .top(px(sg.y * s))
            .w(px(sg.w * s))
            .h(px(sg.h * s))
            .rounded(px((9.0 * s).clamp(4.0, 14.0)))
            .border_1()
            .border_color(colors.border.opacity(0.7))
            .bg(colors.muted.opacity(if is_dark { 0.2 } else { 0.35 }))
            .px(px((8.0 * s).clamp(3.0, 14.0)))
            .py(px((4.0 * s).clamp(2.0, 8.0)))
            .overflow_hidden()
            .child(
                div()
                    .text_size(px((11.5 * s).clamp(6.5, 22.0)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.muted_foreground)
                    .child(SharedString::from(sg.title.clone())),
            )
    });

    let nodes_layer = layout
        .nodes
        .iter()
        .map(|node| render_flow_node(node, s, node_bg, node_border, colors));

    let edge_labels_layer = layout.edges.iter().filter_map(|edge| {
        let label = edge.label.as_ref()?;
        let (cx, cy) = edge.label_pos?;
        let lw = edge.label_w.max(28.0) * s;
        let lh = (20.0 * s).max(11.0);
        let l_fs = (10.5 * s).clamp(5.5, 20.0);
        Some(
            div()
                .absolute()
                .left(px(cx * s - lw * 0.5))
                .top(px(cy * s - lh * 0.5))
                .w(px(lw))
                .h(px(lh))
                .px(px((4.0 * s).clamp(1.5, 8.0)))
                .rounded(px((4.5 * s).clamp(2.0, 8.0)))
                .bg(label_pill_bg)
                .border_1()
                .border_color(colors.border.opacity(0.5))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .text_center()
                .text_size(px(l_fs))
                .line_height(px(l_fs * 1.25))
                .text_color(colors.muted_foreground)
                .child(SharedString::from(label.clone())),
        )
    });

    div()
        .relative()
        .flex_shrink_0()
        .w(px(w))
        .h(px(h))
        .children(subgraphs_layer)
        .child(paths_canvas)
        .children(nodes_layer)
        .children(edge_labels_layer)
        .into_any_element()
}

fn render_flow_node(
    node: &FlowNodeLayout,
    s: f32,
    node_bg: Hsla,
    node_border: Hsla,
    colors: &ThemeColor,
) -> AnyElement {
    let font_sz = (12.0 * s).clamp(6.0, 26.0);
    let line_h = font_sz * 1.32;

    match node.shape {
        NodeShape::StateStart => div()
            .absolute()
            .left(px(node.x * s))
            .top(px(node.y * s))
            .w(px(node.w * s))
            .h(px(node.h * s))
            .rounded_full()
            .bg(colors.foreground)
            .into_any_element(),
        NodeShape::StateEnd => {
            let dot = (10.0 * s).max(4.0);
            div()
                .absolute()
                .left(px(node.x * s))
                .top(px(node.y * s))
                .w(px(node.w * s))
                .h(px(node.h * s))
                .rounded_full()
                .border_2()
                .border_color(colors.foreground)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(dot))
                        .h(px(dot))
                        .rounded_full()
                        .bg(colors.foreground),
                )
                .into_any_element()
        }
        NodeShape::Diamond => div()
            .absolute()
            .left(px((node.x + 10.0) * s))
            .top(px((node.y + 4.0) * s))
            .w(px(((node.w - 20.0) * s).max(12.0)))
            .h(px(((node.h - 8.0) * s).max(12.0)))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .text_center()
            .text_size(px(font_sz))
            .line_height(px(line_h))
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.foreground)
            .child(SharedString::from(node.label.clone()))
            .into_any_element(),
        _ => {
            let mut card = div()
                .absolute()
                .left(px(node.x * s))
                .top(px(node.y * s))
                .w(px(node.w * s))
                .h(px(node.h * s))
                .bg(node_bg)
                .border_1()
                .border_color(node_border)
                .overflow_hidden()
                .px(px((8.0 * s).clamp(2.0, 14.0)))
                .py(px((3.0 * s).clamp(1.0, 8.0)))
                .flex()
                .items_center()
                .justify_center()
                .text_center()
                .text_size(px(font_sz))
                .line_height(px(line_h))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.foreground);

            card = match node.shape {
                NodeShape::Rounded => card.rounded(px((10.0 * s).clamp(3.0, 16.0))),
                NodeShape::Stadium | NodeShape::Circle => card.rounded_full(),
                NodeShape::Cylinder => card.rounded(px((7.0 * s).clamp(3.0, 12.0))).border_t_2(),
                _ => card.rounded(px((5.5 * s).clamp(2.5, 10.0))),
            };

            card.child(SharedString::from(node.label.clone()))
                .into_any_element()
        }
    }
}

fn render_sequence(
    diagram: &Arc<MermaidDiagram>,
    s: f32,
    is_dark: bool,
    colors: &ThemeColor,
) -> AnyElement {
    let MermaidDiagram::Sequence(layout) = diagram.as_ref() else {
        return div().into_any_element();
    };
    let w = (layout.width * s).ceil();
    let h = (layout.height * s).ceil();
    let line_color = colors.muted_foreground.opacity(0.8);
    let lifeline_color = colors.border.opacity(0.85);
    let node_bg = if is_dark {
        Hsla::from(Rgba {
            r: 0.14,
            g: 0.17,
            b: 0.22,
            a: 0.96,
        })
    } else {
        Hsla::from(Rgba {
            r: 0.99,
            g: 0.99,
            b: 1.0,
            a: 1.0,
        })
    };
    let node_border = colors.primary.opacity(if is_dark { 0.52 } else { 0.42 });
    let note_bg = if is_dark {
        Hsla::from(Rgba {
            r: 0.26,
            g: 0.22,
            b: 0.12,
            a: 0.9,
        })
    } else {
        Hsla::from(Rgba {
            r: 0.99,
            g: 0.96,
            b: 0.84,
            a: 1.0,
        })
    };

    let diagram_for_paint = Arc::clone(diagram);
    let life_top = layout.lifeline_top * s;
    let life_bot = layout.lifeline_bottom * s;

    let bg_canvas = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let MermaidDiagram::Sequence(layout) = diagram_for_paint.as_ref() else {
                return;
            };
            let ox = bounds.origin.x;
            let oy = bounds.origin.y;
            let dash = px((4.0 * s).clamp(2.0, 8.0));

            for p in &layout.participants {
                let mut pb =
                    PathBuilder::stroke(px((1.2 * s).clamp(0.8, 2.0))).dash_array(&[dash, dash]);
                pb.move_to(point(ox + px(p.center_x * s), oy + px(life_top)));
                pb.line_to(point(ox + px(p.center_x * s), oy + px(life_bot)));
                if let Ok(path) = pb.build() {
                    window.paint_path(path, lifeline_color);
                }
            }

            for item in &layout.items {
                if let SequenceItemLayout::Message {
                    from_x,
                    to_x,
                    y,
                    dashed,
                    is_self,
                    ..
                } = item
                {
                    let mut pb = PathBuilder::stroke(px((1.4 * s).clamp(0.85, 2.4)));
                    if *dashed {
                        pb = pb.dash_array(&[px((4.8 * s).clamp(2.5, 9.0)), dash]);
                    }
                    let fx = *from_x * s;
                    let tx = *to_x * s;
                    let sy = *y * s;
                    if *is_self {
                        let loop_x = fx + 42.0 * s;
                        let loop_h = 24.0 * s;
                        let pts = [
                            (fx, sy),
                            (loop_x, sy),
                            (loop_x, sy + loop_h),
                            (fx, sy + loop_h),
                        ];
                        paint_smooth_polyline(&mut pb, ox, oy, &pts, (6.0 * s).clamp(2.5, 10.0));
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, line_color);
                        }
                        paint_arrowhead(
                            ox,
                            oy,
                            (loop_x, sy + loop_h),
                            (fx, sy + loop_h),
                            s,
                            line_color,
                            window,
                        );
                    } else {
                        pb.move_to(point(ox + px(fx), oy + px(sy)));
                        pb.line_to(point(ox + px(tx), oy + px(sy)));
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, line_color);
                        }
                        paint_arrowhead(ox, oy, (fx, sy), (tx, sy), s, line_color, window);
                    }
                }
            }
        },
    )
    .absolute()
    .size_full();

    let p_fs = (12.2 * s).clamp(6.0, 24.0);
    let participants_ui = layout.participants.iter().map(|p| {
        div()
            .absolute()
            .left(px(p.x * s))
            .top(px(p.y * s))
            .w(px(p.w * s))
            .h(px(p.h * s))
            .when(p.is_actor, |d| d.rounded_full())
            .when(!p.is_actor, |d| d.rounded(px((5.5 * s).clamp(2.5, 10.0))))
            .bg(node_bg)
            .border_1()
            .border_color(node_border)
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .text_center()
            .px(px((6.0 * s).clamp(2.0, 12.0)))
            .text_size(px(p_fs))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.foreground)
            .child(SharedString::from(p.label.clone()))
    });

    let msg_fs = (11.2 * s).clamp(5.5, 22.0);
    let items_ui = layout.items.iter().map(|item| match item {
        SequenceItemLayout::Message {
            from_x,
            to_x,
            y,
            label,
            is_self,
            ..
        } => {
            let (left_x, box_w, label_y) = if *is_self {
                ((from_x + 48.0) * s, 140.0 * s, (*y + 2.0) * s)
            } else {
                let min_x = from_x.min(*to_x) * s;
                let span = ((from_x - to_x).abs().max(90.0)) * s;
                (min_x, span, (*y - 22.0) * s)
            };
            div()
                .absolute()
                .left(px(left_x))
                .top(px(label_y))
                .w(px(box_w))
                .flex()
                .when(!*is_self, |d| d.justify_center())
                .child(
                    div()
                        .px(px((5.0 * s).clamp(2.0, 10.0)))
                        .py(px((1.5 * s).clamp(0.5, 4.0)))
                        .rounded(px((4.0 * s).clamp(2.0, 7.0)))
                        .bg(colors.background.opacity(0.92))
                        .text_size(px(msg_fs))
                        .text_color(colors.foreground)
                        .child(SharedString::from(label.clone())),
                )
                .into_any_element()
        }
        SequenceItemLayout::Note { x, y, w, h, text } => div()
            .absolute()
            .left(px(*x * s))
            .top(px(*y * s))
            .w(px(*w * s))
            .min_h(px(*h * s))
            .rounded(px((5.0 * s).clamp(2.5, 9.0)))
            .bg(note_bg)
            .border_1()
            .border_color(colors.border.opacity(0.7))
            .overflow_hidden()
            .px(px((6.0 * s).clamp(2.0, 12.0)))
            .py(px((3.0 * s).clamp(1.0, 6.0)))
            .flex()
            .items_center()
            .justify_center()
            .text_center()
            .text_size(px(msg_fs))
            .text_color(colors.foreground)
            .child(SharedString::from(text.clone()))
            .into_any_element(),
    });

    div()
        .relative()
        .flex_shrink_0()
        .w(px(w))
        .h(px(h))
        .child(bg_canvas)
        .children(participants_ui)
        .children(items_ui)
        .into_any_element()
}

fn paint_smooth_polyline(
    pb: &mut PathBuilder,
    ox: Pixels,
    oy: Pixels,
    pts: &[(f32, f32)],
    radius: f32,
) {
    if pts.len() < 2 {
        return;
    }
    pb.move_to(point(ox + px(pts[0].0), oy + px(pts[0].1)));
    if pts.len() == 2 {
        pb.line_to(point(ox + px(pts[1].0), oy + px(pts[1].1)));
        return;
    }

    for i in 1..pts.len() - 1 {
        let prev = pts[i - 1];
        let curr = pts[i];
        let next = pts[i + 1];
        let dx1 = curr.0 - prev.0;
        let dy1 = curr.1 - prev.1;
        let len1 = (dx1 * dx1 + dy1 * dy1).sqrt();
        let dx2 = next.0 - curr.0;
        let dy2 = next.1 - curr.1;
        let len2 = (dx2 * dx2 + dy2 * dy2).sqrt();
        if len1 < 1.0 || len2 < 1.0 {
            pb.line_to(point(ox + px(curr.0), oy + px(curr.1)));
            continue;
        }
        let r = radius.min(len1 * 0.4).min(len2 * 0.4);
        let p_in = (curr.0 - dx1 / len1 * r, curr.1 - dy1 / len1 * r);
        let p_out = (curr.0 + dx2 / len2 * r, curr.1 + dy2 / len2 * r);
        pb.line_to(point(ox + px(p_in.0), oy + px(p_in.1)));
        pb.curve_to(
            point(ox + px(p_out.0), oy + px(p_out.1)),
            point(ox + px(curr.0), oy + px(curr.1)),
        );
    }
    let last = pts[pts.len() - 1];
    pb.line_to(point(ox + px(last.0), oy + px(last.1)));
}

fn paint_arrowhead(
    ox: Pixels,
    oy: Pixels,
    from: (f32, f32),
    tip: (f32, f32),
    scale: f32,
    color: Hsla,
    window: &mut Window,
) {
    let dx = tip.0 - from.0;
    let dy = tip.1 - from.1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.001 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let px_perp = -uy;
    let py_perp = ux;

    let arrow_len = (7.8 * scale).clamp(4.2, 11.5);
    let arrow_half_w = (3.8 * scale).clamp(2.2, 5.6);

    let p_tip = point(ox + px(tip.0), oy + px(tip.1));
    let p_left = point(
        ox + px(tip.0 - ux * arrow_len + px_perp * arrow_half_w),
        oy + px(tip.1 - uy * arrow_len + py_perp * arrow_half_w),
    );
    let p_right = point(
        ox + px(tip.0 - ux * arrow_len - px_perp * arrow_half_w),
        oy + px(tip.1 - uy * arrow_len - py_perp * arrow_half_w),
    );

    let mut head_pb = PathBuilder::fill();
    head_pb.add_polygon(&[p_tip, p_left, p_right], true);
    if let Ok(path) = head_pb.build() {
        window.paint_path(path, color);
    }
}
