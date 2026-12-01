//! Unified 38px header bar: brand, tab strip, mode switcher, and window controls.

use super::status_bar::ActiveTabMeta;
use super::*;
use crate::ui::styles::TabIndicatorKind;

const MOD_KEY: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Ctrl"
};

const HEADER_BTN_SIZE: f32 = 28.0;
const HEADER_UTIL_ICON_SIZE: f32 = 15.0;
const HEADER_WIN_ICON_SIZE: f32 = 14.0;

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
        let tab_radius = match style.tab_indicator {
            TabIndicatorKind::Bar => style.control_radius,
            TabIndicatorKind::Hairline
            | TabIndicatorKind::BottomUnderline
            | TabIndicatorKind::Minimal => 0.0,
        };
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
        let active_ix = self.active_tab.unwrap_or(0);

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

        div()
            .id("gmtext-header-bar")
            .h(px(HEADER_HEIGHT))
            .w_full()
            .flex_shrink_0()
            .pl_2p5()
            .bg(colors.title_bar)
            .border_b_1()
            .border_color(colors.title_bar_border)
            .flex()
            .items_center()
            .gap_1p5()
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
                    .child(render_header_icon_btn(
                        "tb-sidebar",
                        LucideIcon::PanelLeft,
                        s.toggle_sidebar,
                        self.config.sidebar_open,
                        header_btn_radius,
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
                            &colors,
                            cx.listener(|this, _, window, cx| {
                                this.open_folder_dialog(window, cx);
                            }),
                        ))
                        .child(div().mx_0p5().w(px(1.0)).h(px(14.0)).bg(colors.border))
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
                                .overflow_x_scroll()
                                .flex()
                                .items_end()
                                .gap_0p5()
                                .children(self.tabs.iter().enumerate().map(|(ix, tab_entry)| {
                                    let is_active = ix == active_ix;
                                    let sess = tab_entry.session.read(cx);
                                    let ext_mod = sess.is_externally_modified();
                                    let doc = sess.document();
                                    let name: SharedString = doc.file_name().to_string().into();
                                    let full_path_tip: SharedString =
                                        doc.path().display().to_string().into();
                                    let (ic, ic_color) = file_icon_and_color(doc.path(), is_dark);
                                    let e_close = app_entity.clone();
                                    let e_mid = app_entity.clone();
                                    let e_right = app_entity.clone();

                                    div()
                                        .id(("hdr-tab", ix))
                                        .relative()
                                        .overflow_hidden()
                                        .h(px(32.0))
                                        .min_w(px(88.0))
                                        .max_w(px(200.0))
                                        .px_2p5()
                                        .rounded_t(px(tab_radius))
                                        .cursor_pointer()
                                        .bg(if is_active {
                                            colors.background
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .when(is_active, |tab_d| {
                                            let tab_d = match style.tab_indicator {
                                                TabIndicatorKind::Bar => tab_d
                                                    .border_t_1()
                                                    .border_x_1()
                                                    .border_color(colors.border),
                                                TabIndicatorKind::Hairline => {
                                                    tab_d.border_t_1().border_color(colors.border)
                                                }
                                                TabIndicatorKind::BottomUnderline => tab_d,
                                                TabIndicatorKind::Minimal => {
                                                    tab_d.border_t_1().border_color(colors.border)
                                                }
                                            };
                                            let indicator = match style.tab_indicator {
                                                TabIndicatorKind::Bar => div()
                                                    .absolute()
                                                    .top_0()
                                                    .left(px(6.0))
                                                    .right(px(6.0))
                                                    .h(px(2.0))
                                                    .rounded_b_full()
                                                    .bg(colors.primary),
                                                TabIndicatorKind::Hairline => div()
                                                    .absolute()
                                                    .top_0()
                                                    .left_0()
                                                    .right_0()
                                                    .h(px(1.0))
                                                    .bg(colors.primary),
                                                TabIndicatorKind::BottomUnderline => div()
                                                    .absolute()
                                                    .bottom_0()
                                                    .left(px(6.0))
                                                    .right(px(6.0))
                                                    .h(px(2.0))
                                                    .rounded_t_full()
                                                    .bg(colors.foreground),
                                                TabIndicatorKind::Minimal => div()
                                                    .absolute()
                                                    .top_0()
                                                    .left_0()
                                                    .right_0()
                                                    .h(px(1.0))
                                                    .bg(colors.foreground),
                                            };
                                            tab_d.child(indicator)
                                        })
                                        .when(!is_active, |tab_d| {
                                            tab_d.hover(|st| st.bg(colors.tab_active.opacity(0.55)))
                                        })
                                        .tooltip(move |window, cx| {
                                            Tooltip::new(full_path_tip.clone()).build(window, cx)
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.active_tab = Some(ix);
                                            this.encoding_picker_open = false;
                                            this.language_picker_open = false;
                                            this.tab_context_menu = None;
                                            this.viewport_context_menu = None;
                                            this.sync_sidebar_toc(cx);
                                            cx.notify();
                                        }))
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
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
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
                                                .font_weight(if is_active {
                                                    if style.tab_indicator
                                                        == TabIndicatorKind::BottomUnderline
                                                    {
                                                        gpui::FontWeight::SEMIBOLD
                                                    } else {
                                                        gpui::FontWeight::MEDIUM
                                                    }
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
                                            Button::new(("close-tab", ix))
                                                .xsmall()
                                                .ghost()
                                                .rounded(px((style.control_radius - 2.0).max(2.0)))
                                                .cursor_pointer()
                                                .icon(LucideIcon::Close)
                                                .on_click(move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    e_close.update(cx, |this, cx| {
                                                        this.close_tab_at(ix, cx);
                                                    });
                                                }),
                                        )
                                })),
                        )
                        .child(
                            div()
                                .h_full()
                                .flex()
                                .items_center()
                                .child(render_header_icon_btn(
                                    "tabbar-new-open",
                                    LucideIcon::Plus,
                                    format!("{} ({MOD_KEY}+O)", s.open_file),
                                    false,
                                    header_btn_radius,
                                    &colors,
                                    cx.listener(|this, _, window, cx| {
                                        this.open_file_dialog(window, cx);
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
                    .when(has_tabs && !hide_search, |d| {
                        d.child(render_header_icon_btn(
                            "tb-search",
                            LucideIcon::Search,
                            format!("{MOD_KEY}+F"),
                            false,
                            header_btn_radius,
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
                        &colors,
                        cx.listener(|this, _, window, cx| {
                            this.header_menu_open = !this.header_menu_open;
                            if this.header_menu_open {
                                this.focus_handle.focus(window, cx);
                            }
                            cx.notify();
                        }),
                    ))
                    .child(render_header_icon_btn(
                        "tb-settings",
                        LucideIcon::Settings,
                        s.open_settings,
                        self.settings_modal.read(cx).is_visible(),
                        header_btn_radius,
                        &colors,
                        cx.listener(|this, _, window, cx| {
                            this.open_settings(window, cx);
                        }),
                    ))
                    .child(
                        div()
                            .mx_1()
                            .w(px(1.0))
                            .h(px(14.0))
                            .flex_shrink_0()
                            .bg(colors.border),
                    )
                    .child(render_win_ctrl(
                        "win-min",
                        ComponentIcon::WindowMinimize,
                        WindowControlArea::Min,
                        false,
                        is_windows,
                        header_btn_radius,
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
    colors: &gpui_component::ThemeColor,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let tip: SharedString = tooltip.into();
    let hover_bg = colors.list_hover;
    let active_bg = colors.secondary_active;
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
            d.bg(colors.list_hover)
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
    colors: &gpui_component::ThemeColor,
    on_click_non_win: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let hover_bg = if is_close {
        colors.danger
    } else {
        colors.list_hover
    };
    let active_bg = if is_close {
        colors.danger_active
    } else {
        colors.secondary_active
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
