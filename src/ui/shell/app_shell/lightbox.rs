//! Image and interactive Mermaid zoom/pan lightbox overlays.

use super::*;

impl GmtextApp {
    pub(super) fn render_image_lightbox(
        &self,
        path: PathBuf,
        title: String,
        ext_url: Option<String>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let s = strings(self.config.locale);
        let colors = cx.theme().colors;
        let spec = active_style_spec(cx);
        let open_target = ext_url.unwrap_or_else(|| path.display().to_string());

        div()
            .id("image-lightbox-backdrop")
            .absolute()
            .inset_0()
            .bg(gpui::black().opacity(0.78))
            .occlude()
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .p_6()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.lightbox = None;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("image-lightbox-frame")
                    .max_w(relative(0.90))
                    .max_h(relative(0.84))
                    .p_2()
                    .rounded(px(spec.panel_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .when(spec.enable_shadow, |d| d.shadow(modal_shadows(&spec)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        img(path)
                            .id("image-lightbox-img")
                            .max_w(relative(0.86))
                            .max_h(relative(0.76))
                            .object_fit(gpui::ObjectFit::Contain)
                            .rounded(px((spec.panel_radius - 2.0).max(0.0))),
                    ),
            )
            .child(
                div()
                    .id("image-lightbox-bar")
                    .px_3()
                    .py_1p5()
                    .rounded(px(spec.control_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .flex()
                    .items_center()
                    .gap_3()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .max_w(px(420.0))
                            .text_size(px(12.5))
                            .text_color(colors.foreground)
                            .truncate()
                            .child(title),
                    )
                    .child(
                        Button::new("lightbox-open-ext")
                            .xsmall()
                            .outline()
                            .rounded(px(spec.control_radius))
                            .cursor_pointer()
                            .icon(LucideIcon::ExternalLink)
                            .label(s.lightbox_open_external)
                            .on_click(move |_, _, _| {
                                let _ = open::that(&open_target);
                            }),
                    )
                    .child(
                        Button::new("lightbox-close-btn")
                            .xsmall()
                            .primary()
                            .rounded(px(spec.control_radius))
                            .cursor_pointer()
                            .icon(LucideIcon::Close)
                            .label(s.lightbox_close)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.lightbox = None;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_mermaid_lightbox(
        &self,
        lb: MermaidLightboxState,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let s = strings(self.config.locale);
        let colors = cx.theme().colors;
        let is_dark = cx.theme().is_dark();
        let spec = active_style_spec(cx);
        let zoom_pct = format!("{}%", (lb.zoom * 100.0).round() as i32);
        let src_for_copy = lb.source.clone();
        let bounds_writer = Rc::clone(&lb.frame_bounds);
        let canvas_el = render_mermaid_canvas(&lb.diagram, lb.zoom, is_dark, &colors);

        div()
            .id("mermaid-lightbox-backdrop")
            .absolute()
            .inset_0()
            .bg(gpui::black().opacity(0.76))
            .occlude()
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .p_5()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.mermaid_lightbox = None;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("mermaid-lightbox-frame")
                    .w(relative(0.92))
                    .h(relative(0.82))
                    .rounded(px(spec.panel_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.background)
                    .when(spec.enable_shadow, |d| d.shadow(modal_shadows(&spec)))
                    .overflow_hidden()
                    .relative()
                    .cursor(if lb.dragging {
                        CursorStyle::ClosedHand
                    } else {
                        CursorStyle::OpenHand
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if let Some(ref mut state) = this.mermaid_lightbox {
                                state.dragging = true;
                                state.drag_start = ev.position;
                                state.pan_start = state.pan;
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                        if let Some(ref mut state) = this.mermaid_lightbox
                            && state.dragging
                        {
                            state.pan = point(
                                state.pan_start.x + (ev.position.x - state.drag_start.x),
                                state.pan_start.y + (ev.position.y - state.drag_start.y),
                            );
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, cx| {
                            if let Some(ref mut state) = this.mermaid_lightbox
                                && state.dragging
                            {
                                state.dragging = false;
                                cx.notify();
                            }
                        }),
                    )
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                        cx.stop_propagation();
                        let Some(ref mut state) = this.mermaid_lightbox else {
                            return;
                        };
                        let delta = ev.delta.pixel_delta(px(24.0));
                        if delta.y == px(0.0) {
                            return;
                        }
                        let factor = if delta.y > px(0.0) {
                            1.15f32
                        } else {
                            1.0 / 1.15f32
                        };
                        let old_zoom = state.zoom;
                        let new_zoom = (old_zoom * factor).clamp(0.25, 3.0);
                        if (new_zoom - old_zoom).abs() <= 0.001 {
                            return;
                        }
                        let ratio = new_zoom / old_zoom;
                        let (anchor_x, anchor_y) = match state.frame_bounds.get() {
                            Some(b) => (
                                f32::from(ev.position.x - b.origin.x),
                                f32::from(ev.position.y - b.origin.y),
                            ),
                            None => (400.0, 260.0),
                        };
                        let new_pan_x = anchor_x - (anchor_x - f32::from(state.pan.x)) * ratio;
                        let new_pan_y = anchor_y - (anchor_y - f32::from(state.pan.y)) * ratio;
                        state.zoom = new_zoom;
                        state.pan = point(px(new_pan_x), px(new_pan_y));
                        cx.notify();
                    }))
                    .child(
                        gpui::canvas(
                            move |bounds, _, _| bounds_writer.set(Some(bounds)),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(lb.pan.x)
                            .top(lb.pan.y)
                            .child(canvas_el),
                    ),
            )
            .child(
                div()
                    .id("mermaid-lightbox-bar")
                    .px_3()
                    .py_1p5()
                    .rounded(px(spec.control_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .when(spec.enable_shadow, |d| d.shadow(popover_shadows(&spec)))
                    .flex()
                    .items_center()
                    .gap_2()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .pr_2()
                            .text_size(px(12.0))
                            .text_color(colors.muted_foreground)
                            .child(s.mermaid_lightbox_hint),
                    )
                    .child(
                        Button::new("mermaid-lb-zoom-out")
                            .xsmall()
                            .ghost()
                            .rounded(px(spec.control_radius))
                            .cursor_pointer()
                            .icon(LucideIcon::ZoomOut)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(ref mut state) = this.mermaid_lightbox {
                                    zoom_lightbox_around_center(
                                        state,
                                        (state.zoom / 1.2).clamp(0.25, 3.0),
                                    );
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("mermaid-lb-zoom-reset")
                            .xsmall()
                            .outline()
                            .rounded(px(spec.control_radius))
                            .cursor_pointer()
                            .label(zoom_pct)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(ref mut state) = this.mermaid_lightbox {
                                    center_lightbox_at_zoom(state, 1.0, window);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("mermaid-lb-zoom-in")
                            .xsmall()
                            .ghost()
                            .rounded(px(spec.control_radius))
                            .cursor_pointer()
                            .icon(LucideIcon::ZoomIn)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(ref mut state) = this.mermaid_lightbox {
                                    zoom_lightbox_around_center(
                                        state,
                                        (state.zoom * 1.2).clamp(0.25, 3.0),
                                    );
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("mermaid-lb-fit")
                            .xsmall()
                            .outline()
                            .rounded(px(spec.control_radius))
                            .cursor_pointer()
                            .icon(LucideIcon::Maximize2)
                            .label(s.mermaid_lightbox_fit)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(ref mut state) = this.mermaid_lightbox {
                                    let (bw, bh) = lightbox_frame_dims(state, window);
                                    let (dw, dh) = state.diagram.size();
                                    let fit = ((bw - 48.0) / dw.max(1.0))
                                        .min((bh - 48.0) / dh.max(1.0))
                                        .clamp(0.25, 2.0);
                                    center_lightbox_at_zoom(state, fit, window);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("mermaid-lb-copy")
                            .xsmall()
                            .outline()
                            .rounded(px(spec.control_radius))
                            .cursor_pointer()
                            .icon(LucideIcon::Copy)
                            .label(s.copy_code)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    src_for_copy.clone(),
                                ));
                                this.set_toast(
                                    strings(this.config.locale).copied.to_string(),
                                    false,
                                    cx,
                                );
                            })),
                    )
                    .child(
                        Button::new("mermaid-lb-close")
                            .xsmall()
                            .primary()
                            .rounded(px(spec.control_radius))
                            .cursor_pointer()
                            .icon(LucideIcon::Close)
                            .label(s.lightbox_close)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mermaid_lightbox = None;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }
}

pub(super) fn lightbox_frame_dims(state: &MermaidLightboxState, window: &Window) -> (f32, f32) {
    match state.frame_bounds.get() {
        Some(b) if f32::from(b.size.width) > 100.0 && f32::from(b.size.height) > 100.0 => {
            (f32::from(b.size.width), f32::from(b.size.height))
        }
        _ => {
            let vp = window.viewport_size();
            (
                (f32::from(vp.width) * 0.90).max(400.0),
                (f32::from(vp.height) * 0.78).max(300.0),
            )
        }
    }
}

fn zoom_lightbox_around_center(state: &mut MermaidLightboxState, new_zoom: f32) {
    let old_zoom = state.zoom;
    if (new_zoom - old_zoom).abs() <= 0.001 {
        return;
    }
    let ratio = new_zoom / old_zoom;
    let (cx, cy) = match state.frame_bounds.get() {
        Some(b) => (
            f32::from(b.size.width) * 0.5,
            f32::from(b.size.height) * 0.5,
        ),
        None => (450.0, 280.0),
    };
    let nx = cx - (cx - f32::from(state.pan.x)) * ratio;
    let ny = cy - (cy - f32::from(state.pan.y)) * ratio;
    state.zoom = new_zoom;
    state.pan = point(px(nx), px(ny));
}

pub(super) fn center_lightbox_at_zoom(
    state: &mut MermaidLightboxState,
    zoom: f32,
    window: &Window,
) {
    let (bw, bh) = lightbox_frame_dims(state, window);
    let (dw, dh) = state.diagram.size();
    state.zoom = zoom;
    state.pan = point(px((bw - dw * zoom) * 0.5), px((bh - dh * zoom) * 0.5));
}
