//! Unified 38px header bar: brand, tab strip, mode switcher, and window controls.

use super::status_bar::ActiveTabMeta;
use super::*;

const MOD_KEY: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Ctrl"
};

const HEADER_BTN_SIZE: f32 = 28.0;
const HEADER_UTIL_ICON_SIZE: f32 = 15.0;
const HEADER_WIN_ICON_SIZE: f32 = 14.0;
const CHROME_TAB_HEIGHT: f32 = 33.0;
const CHROME_TAB_TOP_RADIUS: f32 = 10.0;
const CHROME_TAB_FLARE: f32 = 9.0;

#[derive(Clone)]
struct DraggedTab {
    entity_id: gpui::EntityId,
    title: SharedString,
    icon: LucideIcon,
    icon_color: gpui::Hsla,
}

struct DraggedTabGhost {
    title: SharedString,
    icon: LucideIcon,
    icon_color: gpui::Hsla,
}

impl gpui::Render for DraggedTabGhost {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let spec = active_style_spec(cx);
        div()
            .h(px(30.0))
            .max_w(px(200.0))
            .px_3()
            .rounded(px(CHROME_TAB_TOP_RADIUS))
            .bg(colors.popover)
            .border_1()
            .border_color(colors.border)
            .when(spec.enable_shadow, |d| d.shadow(popover_shadows(&spec)))
            .flex()
            .items_center()
            .gap_1p5()
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(self.icon_color)
                    .child(Icon::new(self.icon).xsmall()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(colors.foreground)
                    .truncate()
                    .child(self.title.clone()),
            )
    }
}

/// Paints a Chrome-style tab silhouette with rounded top corners and smooth outward
/// concave bottom skirts that fuse seamlessly with the document canvas below.
fn paint_chrome_tab_shape(
    bounds: Bounds<Pixels>,
    fill_color: gpui::Hsla,
    top_r: f32,
    flare_r: f32,
    window: &mut Window,
) {
    const K: f32 = 0.552_284_8;
    let x0 = f32::from(bounds.origin.x);
    let y0 = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    if w <= 8.0 || h <= 8.0 {
        return;
    }

    let x1 = x0 + w;
    let y1 = y0 + h;
    let fr = flare_r.min((w / 4.0).max(1.0)).min((h / 2.2).max(1.0));
    let tr = top_r
        .min(((w - 2.0 * fr) / 2.0).max(1.0))
        .min((h - fr).max(1.0));
    let lx = x0 + fr;
    let rx = x1 - fr;
    let y1_fill = y1 + 1.0;

    let mut fill = gpui::PathBuilder::fill();
    fill.move_to(point(px(x0), px(y1_fill)));
    fill.line_to(point(px(x0), px(y1)));
    fill.cubic_bezier_to(
        point(px(lx), px(y1 - fr)),
        point(px(x0 + fr * K), px(y1)),
        point(px(lx), px(y1 - fr + fr * K)),
    );
    fill.line_to(point(px(lx), px(y0 + tr)));
    fill.cubic_bezier_to(
        point(px(lx + tr), px(y0)),
        point(px(lx), px(y0 + tr - tr * K)),
        point(px(lx + tr - tr * K), px(y0)),
    );
    fill.line_to(point(px(rx - tr), px(y0)));
    fill.cubic_bezier_to(
        point(px(rx), px(y0 + tr)),
        point(px(rx - tr + tr * K), px(y0)),
        point(px(rx), px(y0 + tr - tr * K)),
    );
    fill.line_to(point(px(rx), px(y1 - fr)));
    fill.cubic_bezier_to(
        point(px(x1), px(y1)),
        point(px(rx), px(y1 - fr + fr * K)),
        point(px(x1 - fr * K), px(y1)),
    );
    fill.line_to(point(px(x1), px(y1_fill)));
    fill.line_to(point(px(x0), px(y1_fill)));
    if let Ok(path) = fill.build() {
        window.paint_path(path, fill_color);
    }
}

impl GmtextApp {
    /// Unified 38px header bar hosting brand/tabs, view mode switcher, utility actions,
    /// drag spacers (`WindowControlArea::Drag`), and native window controls.
    pub(super) fn render_header_bar(
        &self,
        active_meta: Option<&ActiveTabMeta>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let s = strings(self.config.locale);
        let colors = cx.theme().colors;
        let is_dark = cx.theme().is_dark();
        let style = active_style_spec(cx);
        let header_btn_radius = style.control_radius.clamp(4.0, 8.0);
        let active_drag_id = self.dragging_tab.filter(|_| cx.has_active_drag());
        let mode_track_radius = if style.pill_sidebar_tabs {
            9999.0
        } else {
            style.control_radius
        };
        let mode_btn_radius = if style.pill_sidebar_tabs {
            9999.0
        } else {
            (style.control_radius - 1.0).max(2.0)
        };
        let mode_button = |id: &'static str, active: bool, is_split_sync: bool| {
            Button::new(id)
                .xsmall()
                .rounded(px(mode_btn_radius))
                .cursor_pointer()
                .with_variant(if !active {
                    ButtonVariant::Ghost
                } else if style.restrained_chrome_accent || is_split_sync {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Primary
                })
                .when(active && style.restrained_chrome_accent, |b| {
                    b.bg(colors.popover).border_1().border_color(colors.border)
                })
        };
        let is_windows = cfg!(target_os = "windows");
        let is_maximized = window.is_maximized();
        let has_tabs = !self.tabs.is_empty();
        let app_entity = cx.entity().clone();
        let active_ix = self.active_tab;
        let strip_hover = colors.foreground.opacity(if is_dark { 0.11 } else { 0.08 });
        let strip_active = colors.foreground.opacity(if is_dark { 0.16 } else { 0.13 });
        let divider_color = colors.foreground.opacity(if is_dark { 0.16 } else { 0.14 });

        let active_mode = active_meta.map(|m| (m.mode, m.is_md));
        let table_mode = active_meta.map(|m| (m.is_table, m.table_available, m.table_visible));
        let json_mode = active_meta
            .filter(|m| m.is_json && m.json_pretty_available)
            .map(|m| m.json_pretty_visible);
        let svg_mode = active_meta
            .filter(|m| m.is_svg)
            .map(|m| m.image_preview_visible);
        let hide_search = active_meta.is_some_and(|m| m.image_preview_visible);

        let drag_spacer = |id: &'static str| {
            let d = div()
                .id(id)
                .flex_1()
                .min_w(px(28.0))
                .h_full()
                .when(!cfg!(target_family = "wasm"), |d| {
                    d.window_control_area(WindowControlArea::Drag)
                });
            #[cfg(target_os = "macos")]
            let d = d.on_mouse_down(MouseButton::Left, |ev, window, _| {
                if ev.click_count >= 2 {
                    window.titlebar_double_click();
                }
            });
            #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
            let d = d.on_mouse_down(MouseButton::Left, |ev, window, _| {
                if ev.click_count >= 2 {
                    window.zoom_window();
                }
            });
            d
        };

        let tab_count = self.tabs.len();
        let last_tab_active = has_tabs && active_ix == Some(tab_count - 1);

        div()
            .id("gmtext-header-bar")
            .relative()
            .h(px(HEADER_HEIGHT))
            .w_full()
            .flex_shrink_0()
            .pl_2p5()
            .bg(if has_tabs {
                colors.secondary
            } else {
                colors.title_bar
            })
            .on_drop::<DraggedTab>(cx.listener(|this, _: &DraggedTab, _, cx| {
                this.dragging_tab = None;
                this.persist_session_tabs(cx);
                cx.notify();
            }))
            .flex()
            .items_center()
            .gap_1p5()
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(1.0))
                    .bg(colors.title_bar_border.opacity(0.6)),
            )
            // 1. Left Controls (outside Drag area)
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(!has_tabs, |d| {
                        d.child(
                            div()
                                .pr_1()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    img("brand/gmtext.png")
                                        .w(px(18.0))
                                        .h(px(18.0))
                                        .object_fit(gpui::ObjectFit::Contain)
                                        .rounded(px((style.control_radius - 2.0).max(2.0))),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(colors.foreground)
                                        .child(s.app_name),
                                ),
                        )
                    })
                    .when(has_tabs, |d| {
                        d.child(render_header_icon_btn(
                            "tb-home",
                            LucideIcon::House,
                            s.back_to_home,
                            active_ix.is_none(),
                            header_btn_radius,
                            strip_hover,
                            strip_active,
                            &colors,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_home_view(cx);
                            }),
                        ))
                    })
                    .child(render_header_icon_btn(
                        "tb-sidebar",
                        LucideIcon::PanelLeft,
                        s.toggle_sidebar,
                        self.config.sidebar_open,
                        header_btn_radius,
                        strip_hover,
                        strip_active,
                        &colors,
                        cx.listener(|this, _, _, cx| {
                            this.config.sidebar_open = !this.config.sidebar_open;
                            this.save_config();
                            cx.notify();
                        }),
                    ))
                    .when(has_tabs, |d| {
                        d.child(render_header_icon_btn(
                            "tb-open-file",
                            LucideIcon::FilePlus,
                            format!("{} ({MOD_KEY}+O)", s.open_file),
                            false,
                            header_btn_radius,
                            strip_hover,
                            strip_active,
                            &colors,
                            cx.listener(|this, _, window, cx| {
                                this.open_file_dialog(window, cx);
                            }),
                        ))
                        .child(render_header_icon_btn(
                            "tb-open-folder",
                            LucideIcon::FolderOpen,
                            format!("{} ({MOD_KEY}+Shift+O)", s.open_folder),
                            false,
                            header_btn_radius,
                            strip_hover,
                            strip_active,
                            &colors,
                            cx.listener(|this, _, window, cx| {
                                this.open_folder_dialog(window, cx);
                            }),
                        ))
                        .child(div().mx_0p5().w(px(1.0)).h(px(14.0)).bg(divider_color))
                    }),
            )
            // 2. Integrated Tab Strip + Drag Spacer
            .when(has_tabs, |d| {
                d.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .items_end()
                        .gap_1()
                        .child(
                            div()
                                .id("header-tab-strip")
                                .min_w_0()
                                .h_full()
                                .px_0p5()
                                .overflow_x_scroll()
                                .flex()
                                .items_end()
                                .gap_0()
                                .children(self.tabs.iter().enumerate().map(|(ix, tab_entry)| {
                                    let is_active = active_ix == Some(ix);
                                    let tab_entity_id = tab_entry.entity_id();
                                    let is_dragged = active_drag_id == Some(tab_entity_id);
                                    let show_right_divider = !is_active
                                        && ix + 1 < tab_count
                                        && active_ix != Some(ix + 1);
                                    let sess = tab_entry.session().map(|session| session.read(cx));
                                    let ext_mod =
                                        sess.is_some_and(|sess| sess.is_externally_modified());
                                    let dirty = tab_entry.is_dirty(cx);
                                    let is_preview_diff = tab_entry
                                        .diff_view()
                                        .is_some_and(|v| v.read(cx).is_preview());
                                    let name: SharedString = tab_entry.title(cx).into();
                                    let full_path_tip: SharedString = sess
                                        .map(|sess| sess.document().path().display().to_string())
                                        .unwrap_or_else(|| name.to_string())
                                        .into();
                                    let (ic, ic_color) = match sess {
                                        Some(sess) => {
                                            file_icon_and_color(sess.document().path(), is_dark)
                                        }
                                        None => (LucideIcon::FileDiff, colors.primary),
                                    };
                                    let e_close = app_entity.clone();
                                    let e_mid = app_entity.clone();
                                    let e_right = app_entity.clone();
                                    let drag_payload = DraggedTab {
                                        entity_id: tab_entity_id,
                                        title: name.clone(),
                                        icon: ic,
                                        icon_color: ic_color,
                                    };

                                    let tab_content = div()
                                        .relative()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .when(is_active, |d| {
                                            d.h_full()
                                                .mx(px(CHROME_TAB_FLARE))
                                                .pl(px(10.0))
                                                .pr(px(6.0))
                                        })
                                        .when(!is_active, |d| {
                                            d.h(px(28.0))
                                                .mb(px(2.5))
                                                .mx(px(4.0))
                                                .pl(px(10.0))
                                                .pr(px(6.0))
                                                .rounded(px(8.0))
                                                .hover(move |st| st.bg(strip_hover))
                                        })
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_color(ic_color)
                                                .child(Icon::new(ic).xsmall()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(px(12.0))
                                                .when(is_preview_diff, |d| d.italic())
                                                .font_weight(if is_active {
                                                    gpui::FontWeight::MEDIUM
                                                } else {
                                                    gpui::FontWeight::NORMAL
                                                })
                                                .text_color(if is_active {
                                                    colors.tab_active_foreground
                                                } else {
                                                    colors.tab_foreground
                                                })
                                                .truncate()
                                                .child(name),
                                        )
                                        .when(dirty, |tab_d| {
                                            tab_d.child(
                                                div()
                                                    .w(px(7.0))
                                                    .h(px(7.0))
                                                    .flex_shrink_0()
                                                    .rounded_full()
                                                    .bg(colors.primary),
                                            )
                                        })
                                        .when(ext_mod, |tab_d| {
                                            tab_d.child(
                                                div()
                                                    .w(px(6.0))
                                                    .h(px(6.0))
                                                    .flex_shrink_0()
                                                    .rounded_full()
                                                    .bg(colors.warning),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id(("close-tab", tab_entity_id.as_u64()))
                                                .w(px(18.0))
                                                .h(px(18.0))
                                                .flex_shrink_0()
                                                .rounded_full()
                                                .cursor_pointer()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_color(if is_active {
                                                    colors.foreground.opacity(0.75)
                                                } else {
                                                    colors.muted_foreground
                                                })
                                                .hover(move |st| {
                                                    st.bg(strip_hover).text_color(colors.foreground)
                                                })
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation();
                                                })
                                                .on_click(move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    e_close.update(cx, |this, cx| {
                                                        this.close_tab_at(ix, cx);
                                                    });
                                                })
                                                .child(Icon::new(LucideIcon::Close).size(px(11.0))),
                                        );

                                    div()
                                        .id(("hdr-tab", tab_entity_id.as_u64()))
                                        .relative()
                                        .h(px(CHROME_TAB_HEIGHT))
                                        .min_w(px(128.0))
                                        .max_w(px(220.0))
                                        .flex_shrink_0()
                                        .cursor_pointer()
                                        .flex()
                                        .items_end()
                                        .when(is_dragged, |d| d.opacity(0.42))
                                        .when(is_active, |tab_d| {
                                            let fill = colors.background;
                                            tab_d.child(
                                                gpui::canvas(
                                                    |_, _, _| {},
                                                    move |bounds, _, window, _| {
                                                        paint_chrome_tab_shape(
                                                            bounds,
                                                            fill,
                                                            CHROME_TAB_TOP_RADIUS,
                                                            CHROME_TAB_FLARE,
                                                            window,
                                                        );
                                                    },
                                                )
                                                .absolute()
                                                .inset_0(),
                                            )
                                        })
                                        .tooltip(move |window, cx| {
                                            Tooltip::new(full_path_tip.clone()).build(window, cx)
                                        })
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(
                                                move |this, ev: &MouseDownEvent, window, cx| {
                                                    if ev.click_count >= 2
                                                        && let Some(diff) = this
                                                            .tabs
                                                            .get(ix)
                                                            .and_then(|t| t.diff_view())
                                                            .cloned()
                                                    {
                                                        diff.update(cx, |v, cx| v.pin(cx));
                                                    }
                                                    this.active_tab = Some(ix);
                                                    this.encoding_picker_open = false;
                                                    this.language_picker_open = false;
                                                    this.tab_context_menu = None;
                                                    this.viewport_context_menu = None;
                                                    this.focus_active_tab(window, cx);
                                                    this.sync_sidebar_toc(cx);
                                                    cx.notify();
                                                },
                                            ),
                                        )
                                        .on_mouse_down(MouseButton::Middle, move |_, _, cx| {
                                            cx.stop_propagation();
                                            e_mid.update(cx, |this, cx| {
                                                this.close_tab_at(ix, cx);
                                            });
                                        })
                                        .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                                            cx.stop_propagation();
                                            let pos = ev.position;
                                            e_right.update(cx, |this, cx| {
                                                this.tab_context_menu = Some((ix, pos));
                                                this.viewport_context_menu = None;
                                                this.focus_handle.focus(window, cx);
                                                cx.notify();
                                            });
                                        })
                                        .on_drag(drag_payload, |drag, _, _, cx| {
                                            cx.new(|_| DraggedTabGhost {
                                                title: drag.title.clone(),
                                                icon: drag.icon,
                                                icon_color: drag.icon_color,
                                            })
                                        })
                                        .on_drag_move::<DraggedTab>(cx.listener(
                                            move |this,
                                                  ev: &gpui::DragMoveEvent<DraggedTab>,
                                                  _,
                                                  cx| {
                                                let dragged = ev.drag(cx);
                                                let dragged_id = dragged.entity_id;
                                                let cursor = ev.event.position;
                                                let b = ev.bounds;
                                                if cursor.x < b.origin.x
                                                    || cursor.x > b.origin.x + b.size.width
                                                    || cursor.y
                                                        > b.origin.y + b.size.height + px(48.0)
                                                {
                                                    return;
                                                }
                                                if this.dragging_tab != Some(dragged_id) {
                                                    this.dragging_tab = Some(dragged_id);
                                                }
                                                let Some(from_ix) = this
                                                    .tabs
                                                    .iter()
                                                    .position(|t| t.entity_id() == dragged_id)
                                                else {
                                                    return;
                                                };
                                                if super::tabs::should_reorder_tab(
                                                    from_ix,
                                                    ix,
                                                    f32::from(cursor.x),
                                                    f32::from(b.origin.x),
                                                    f32::from(b.size.width),
                                                ) {
                                                    this.move_tab(from_ix, ix, cx);
                                                }
                                            },
                                        ))
                                        .child(tab_content)
                                        .when(show_right_divider, |d| {
                                            d.child(
                                                div()
                                                    .absolute()
                                                    .right_0()
                                                    .top(px(8.0))
                                                    .w(px(1.0))
                                                    .h(px(16.0))
                                                    .bg(divider_color),
                                            )
                                        })
                                })),
                        )
                        .child(
                            div()
                                .h_full()
                                .flex()
                                .items_center()
                                .when(!last_tab_active, |d| {
                                    d.child(div().mr_1p5().w(px(1.0)).h(px(16.0)).bg(divider_color))
                                })
                                .when(last_tab_active, |d| d.pl_1())
                                .child(render_header_icon_btn(
                                    "tabbar-new-tab",
                                    LucideIcon::Plus,
                                    s.editor_new_tab,
                                    false,
                                    header_btn_radius,
                                    strip_hover,
                                    strip_active,
                                    &colors,
                                    cx.listener(|this, _, window, cx| {
                                        this.new_untitled_tab(window, cx);
                                    }),
                                )),
                        )
                        .child(drag_spacer("header-drag-tabs")),
                )
            })
            .when(!has_tabs, |d| d.child(drag_spacer("header-drag-main")))
            // 3. Right Controls: Mode Switcher + Utilities + Divider + Window Controls (Min / Max / Close)
            .child(
                div()
                    .h_full()
                    .flex_shrink_0()
                    .pr_1p5()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when_some(
                        table_mode.filter(|(is_table, available, _)| *is_table && *available),
                        |d, (_, _, visible)| {
                            d.child(
                                div()
                                    .mr_1()
                                    .h(px(HEADER_BTN_SIZE))
                                    .flex()
                                    .items_center()
                                    .gap_0p5()
                                    .p_0p5()
                                    .rounded(px(mode_track_radius))
                                    .bg(colors.muted)
                                    .border_1()
                                    .border_color(colors.border)
                                    .child(
                                        mode_button("table-mode-source", !visible, false)
                                            .icon(LucideIcon::Code)
                                            .tooltip(s.mode_source)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_active_table_mode(false, cx);
                                            })),
                                    )
                                    .child(
                                        mode_button("table-mode-table", visible, false)
                                            .icon(LucideIcon::Table)
                                            .tooltip(s.mode_table)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_active_table_mode(true, cx);
                                            })),
                                    ),
                            )
                        },
                    )
                    .when_some(json_mode, |d, pretty| {
                        d.child(
                            div()
                                .mr_1()
                                .h(px(HEADER_BTN_SIZE))
                                .flex()
                                .items_center()
                                .gap_0p5()
                                .p_0p5()
                                .rounded(px(mode_track_radius))
                                .bg(colors.muted)
                                .border_1()
                                .border_color(colors.border)
                                .child(
                                    mode_button("json-mode-raw", !pretty, false)
                                        .icon(LucideIcon::Code)
                                        .tooltip(s.mode_json_raw)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_active_json_pretty(false, cx);
                                        })),
                                )
                                .child(
                                    mode_button("json-mode-pretty", pretty, false)
                                        .icon(LucideIcon::FileBraces)
                                        .tooltip(s.mode_json_pretty)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_active_json_pretty(true, cx);
                                        })),
                                ),
                        )
                    })
                    .when_some(svg_mode, |d, preview| {
                        d.child(
                            div()
                                .mr_1()
                                .h(px(HEADER_BTN_SIZE))
                                .flex()
                                .items_center()
                                .gap_0p5()
                                .p_0p5()
                                .rounded(px(mode_track_radius))
                                .bg(colors.muted)
                                .border_1()
                                .border_color(colors.border)
                                .child(
                                    mode_button("svg-mode-source", !preview, false)
                                        .icon(LucideIcon::Code)
                                        .tooltip(s.mode_source)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_active_image_preview(false, cx);
                                        })),
                                )
                                .child(
                                    mode_button("svg-mode-preview", preview, false)
                                        .icon(LucideIcon::Eye)
                                        .tooltip(s.mode_image)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_active_image_preview(true, cx);
                                        })),
                                ),
                        )
                    })
                    .when_some(
                        active_mode.filter(|(m, is_md)| *is_md || *m != MarkdownViewMode::Source),
                        |d, (mode, _)| {
                            d.child(
                                div()
                                    .mr_1()
                                    .h(px(HEADER_BTN_SIZE))
                                    .flex()
                                    .items_center()
                                    .gap_0p5()
                                    .p_0p5()
                                    .rounded(px(mode_track_radius))
                                    .bg(colors.muted)
                                    .border_1()
                                    .border_color(colors.border)
                                    .child(
                                        mode_button(
                                            "mode-source",
                                            mode == MarkdownViewMode::Source,
                                            false,
                                        )
                                        .icon(LucideIcon::Code)
                                        .tooltip(format!("{} ({MOD_KEY}+1)", s.mode_source))
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.set_active_mode(MarkdownViewMode::Source, cx);
                                            }),
                                        ),
                                    )
                                    .child(
                                        mode_button(
                                            "mode-preview",
                                            mode == MarkdownViewMode::Preview,
                                            false,
                                        )
                                        .icon(LucideIcon::Eye)
                                        .tooltip(format!("{} ({MOD_KEY}+2)", s.mode_preview))
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.set_active_mode(MarkdownViewMode::Preview, cx);
                                            }),
                                        ),
                                    )
                                    .child(
                                        mode_button(
                                            "mode-split",
                                            mode == MarkdownViewMode::Split,
                                            false,
                                        )
                                        .icon(LucideIcon::Columns2)
                                        .tooltip(format!("{} ({MOD_KEY}+3)", s.mode_split))
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.set_active_mode(MarkdownViewMode::Split, cx);
                                            }),
                                        ),
                                    )
                                    .when(mode == MarkdownViewMode::Split, |inner| {
                                        inner.child(
                                            mode_button(
                                                "toggle-sync-scroll",
                                                self.config.sync_scroll,
                                                true,
                                            )
                                            .icon(LucideIcon::RefreshCw)
                                            .tooltip(if self.config.sync_scroll {
                                                s.sync_scroll_on
                                            } else {
                                                s.sync_scroll_off
                                            })
                                            .on_click(
                                                cx.listener(|this, _, window, cx| {
                                                    this.config.sync_scroll =
                                                        !this.config.sync_scroll;
                                                    this.save_config();
                                                    this.apply_preferences_to_all(window, cx);
                                                }),
                                            ),
                                        )
                                    }),
                            )
                        },
                    )
                    .when_some(active_meta.filter(|m| m.is_editable && m.dirty), |d, _| {
                        d.child(render_header_icon_btn(
                            "tb-save",
                            LucideIcon::Save,
                            s.editor_save_tooltip,
                            true,
                            header_btn_radius,
                            strip_hover,
                            strip_active,
                            &colors,
                            cx.listener(|this, _, window, cx| {
                                this.act_save(&SaveFile, window, cx);
                            }),
                        ))
                    })
                    .when_some(
                        active_meta.filter(|m| {
                            m.is_editable && !m.is_untitled && (m.dirty || m.changed_since_open)
                        }),
                        |d, _| {
                            d.child(render_header_icon_btn(
                                "tb-compare-saved",
                                LucideIcon::FileDiff,
                                s.editor_compare_saved_tooltip,
                                false,
                                header_btn_radius,
                                strip_hover,
                                strip_active,
                                &colors,
                                cx.listener(|this, _, window, cx| {
                                    this.act_compare_with_saved(&CompareWithSaved, window, cx);
                                }),
                            ))
                        },
                    )
                    .when(active_meta.is_some() && !hide_search, |d| {
                        d.child(render_header_icon_btn(
                            "tb-search",
                            LucideIcon::Search,
                            format!("{MOD_KEY}+F"),
                            false,
                            header_btn_radius,
                            strip_hover,
                            strip_active,
                            &colors,
                            cx.listener(|this, _, window, cx| {
                                if let Some(tab) = this.active_session().cloned() {
                                    tab.update(cx, |sess, cx| sess.open_search(window, cx));
                                }
                            }),
                        ))
                    })
                    .child(render_header_icon_btn(
                        "tb-more",
                        LucideIcon::Ellipsis,
                        s.more_actions,
                        self.header_menu_open,
                        header_btn_radius,
                        strip_hover,
                        strip_active,
                        &colors,
                        cx.listener(|this, _, window, cx| {
                            this.header_menu_open = !this.header_menu_open;
                            if this.header_menu_open {
                                this.focus_handle.focus(window, cx);
                            }
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .relative()
                            .child(render_header_icon_btn(
                                "tb-settings",
                                LucideIcon::Settings,
                                s.open_settings,
                                self.settings_modal.read(cx).is_visible(),
                                header_btn_radius,
                                strip_hover,
                                strip_active,
                                &colors,
                                cx.listener(|this, _, window, cx| {
                                    if this.has_available_update() {
                                        this.open_settings_section(
                                            SettingsSection::About,
                                            window,
                                            cx,
                                        );
                                    } else {
                                        this.open_settings(window, cx);
                                    }
                                }),
                            ))
                            .when(self.has_available_update(), |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top(px(3.0))
                                        .right(px(3.0))
                                        .w(px(6.0))
                                        .h(px(6.0))
                                        .rounded_full()
                                        .bg(colors.primary),
                                )
                            }),
                    )
                    .child(
                        div()
                            .mx_1()
                            .w(px(1.0))
                            .h(px(14.0))
                            .flex_shrink_0()
                            .bg(divider_color),
                    )
                    .child(render_win_ctrl(
                        "win-min",
                        ComponentIcon::WindowMinimize,
                        WindowControlArea::Min,
                        false,
                        is_windows,
                        header_btn_radius,
                        strip_hover,
                        strip_active,
                        &colors,
                        |_, window, _| window.minimize_window(),
                    ))
                    .child(render_win_ctrl(
                        "win-max",
                        if is_maximized {
                            ComponentIcon::WindowRestore
                        } else {
                            ComponentIcon::WindowMaximize
                        },
                        WindowControlArea::Max,
                        false,
                        is_windows,
                        header_btn_radius,
                        strip_hover,
                        strip_active,
                        &colors,
                        |_, window, _| window.zoom_window(),
                    ))
                    .child(render_win_ctrl(
                        "win-close",
                        ComponentIcon::WindowClose,
                        WindowControlArea::Close,
                        true,
                        is_windows,
                        header_btn_radius,
                        strip_hover,
                        strip_active,
                        &colors,
                        |_, window, _| window.remove_window(),
                    )),
            )
            .into_any_element()
    }
}

#[allow(clippy::too_many_arguments)]
fn render_header_icon_btn(
    id: &'static str,
    icon: LucideIcon,
    tooltip: impl Into<SharedString>,
    active: bool,
    radius: f32,
    hover_bg: gpui::Hsla,
    active_bg: gpui::Hsla,
    colors: &gpui_component::ThemeColor,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let tip: SharedString = tooltip.into();
    let fg = colors.foreground;

    div()
        .id(id)
        .w(px(HEADER_BTN_SIZE))
        .h(px(HEADER_BTN_SIZE))
        .flex_shrink_0()
        .rounded(px(radius))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .when(active, |d| {
            d.bg(colors.background)
                .border_1()
                .border_color(colors.border)
                .text_color(colors.foreground)
        })
        .when(!active, |d| d.text_color(colors.muted_foreground))
        .hover(move |st| st.bg(hover_bg).text_color(fg))
        .active(move |st| st.bg(active_bg).text_color(fg))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .on_click(on_click)
        .child(Icon::new(icon).size(px(HEADER_UTIL_ICON_SIZE)))
}

#[allow(clippy::too_many_arguments)]
fn render_win_ctrl(
    id: &'static str,
    icon: ComponentIcon,
    area: WindowControlArea,
    is_close: bool,
    is_windows: bool,
    radius: f32,
    neutral_hover: gpui::Hsla,
    neutral_active: gpui::Hsla,
    colors: &gpui_component::ThemeColor,
    on_click_non_win: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let hover_bg = if is_close {
        colors.danger
    } else {
        neutral_hover
    };
    let active_bg = if is_close {
        colors.danger_active
    } else {
        neutral_active
    };
    let hover_fg = if is_close {
        colors.danger_foreground
    } else {
        colors.foreground
    };

    div()
        .id(id)
        .w(px(HEADER_BTN_SIZE))
        .h(px(HEADER_BTN_SIZE))
        .flex_shrink_0()
        .rounded(px(radius))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_color(colors.muted_foreground)
        .hover(move |st| st.bg(hover_bg).text_color(hover_fg))
        .active(move |st| st.bg(active_bg).text_color(hover_fg))
        .when(is_windows, |d| d.window_control_area(area))
        .when(!is_windows, |d| d.on_click(on_click_non_win))
        .child(Icon::new(icon).size(px(HEADER_WIN_ICON_SIZE)))
}
