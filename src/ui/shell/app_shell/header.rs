//! Unified 38px header bar: brand, tab strip, mode switcher, and window controls.

use super::status_bar::ActiveTabMeta;
use super::*;

const MOD_KEY: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Ctrl"
};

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
                                        .rounded_xs(),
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
                    .child(
                        Button::new("tb-sidebar")
                            .xsmall()
                            .cursor_pointer()
                            .with_variant(if self.config.sidebar_open {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .icon(LucideIcon::PanelLeft)
                            .tooltip(s.toggle_sidebar)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.sidebar_open = !this.config.sidebar_open;
                                this.save_config();
                                cx.notify();
                            })),
                    )
                    .when(has_tabs, |d| {
                        d.child(
                            Button::new("tb-open-file")
                                .xsmall()
                                .ghost()
                                .cursor_pointer()
                                .icon(LucideIcon::FilePlus)
                                .tooltip(format!("{} ({MOD_KEY}+O)", s.open_file))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_file_dialog(window, cx);
                                })),
                        )
                        .child(
                            Button::new("tb-open-folder")
                                .xsmall()
                                .ghost()
                                .cursor_pointer()
                                .icon(LucideIcon::FolderOpen)
                                .tooltip(format!("{} ({MOD_KEY}+Shift+O)", s.open_folder))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_folder_dialog(window, cx);
                                })),
                        )
                        .child(div().mx_0p5().w(px(1.0)).h(px(16.0)).bg(colors.border))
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
                                        .rounded_t_md()
                                        .cursor_pointer()
                                        .bg(if is_active {
                                            colors.background
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .when(is_active, |tab_d| {
                                            tab_d
                                                .border_t_1()
                                                .border_x_1()
                                                .border_color(colors.border)
                                                .child(
                                                    div()
                                                        .absolute()
                                                        .top_0()
                                                        .left(px(6.0))
                                                        .right(px(6.0))
                                                        .h(px(2.0))
                                                        .rounded_b_full()
                                                        .bg(colors.primary),
                                                )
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
                            div().h_full().flex().items_center().child(
                                Button::new("tabbar-new-open")
                                    .xsmall()
                                    .ghost()
                                    .cursor_pointer()
                                    .icon(LucideIcon::Plus)
                                    .tooltip(format!("{} ({MOD_KEY}+O)", s.open_file))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_file_dialog(window, cx);
                                    })),
                            ),
                        )
                        .child(drag_spacer("header-drag-tabs")),
                )
            })
            .when(!has_tabs, |d| d.child(drag_spacer("header-drag-main")))
            // 3. Right Controls: Compact Markdown Mode Switcher + Utilities
            .child(
                div()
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
                                    .flex()
                                    .items_center()
                                    .gap_0p5()
                                    .p_0p5()
                                    .rounded_md()
                                    .bg(colors.muted.opacity(0.65))
                                    .border_1()
                                    .border_color(colors.border)
                                    .child(
                                        Button::new("table-mode-source")
                                            .xsmall()
                                            .cursor_pointer()
                                            .with_variant(if visible {
                                                ButtonVariant::Ghost
                                            } else {
                                                ButtonVariant::Primary
                                            })
                                            .icon(LucideIcon::Code)
                                            .tooltip(s.mode_source)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_active_table_mode(false, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("table-mode-table")
                                            .xsmall()
                                            .cursor_pointer()
                                            .with_variant(if visible {
                                                ButtonVariant::Primary
                                            } else {
                                                ButtonVariant::Ghost
                                            })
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
                                .flex()
                                .items_center()
                                .gap_0p5()
                                .p_0p5()
                                .rounded_md()
                                .bg(colors.muted.opacity(0.65))
                                .border_1()
                                .border_color(colors.border)
                                .child(
                                    Button::new("json-mode-raw")
                                        .xsmall()
                                        .cursor_pointer()
                                        .with_variant(if pretty {
                                            ButtonVariant::Ghost
                                        } else {
                                            ButtonVariant::Primary
                                        })
                                        .icon(LucideIcon::Code)
                                        .tooltip(s.mode_json_raw)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_active_json_pretty(false, cx);
                                        })),
                                )
                                .child(
                                    Button::new("json-mode-pretty")
                                        .xsmall()
                                        .cursor_pointer()
                                        .with_variant(if pretty {
                                            ButtonVariant::Primary
                                        } else {
                                            ButtonVariant::Ghost
                                        })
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
                                .flex()
                                .items_center()
                                .gap_0p5()
                                .p_0p5()
                                .rounded_md()
                                .bg(colors.muted.opacity(0.65))
                                .border_1()
                                .border_color(colors.border)
                                .child(
                                    Button::new("svg-mode-source")
                                        .xsmall()
                                        .cursor_pointer()
                                        .with_variant(if preview {
                                            ButtonVariant::Ghost
                                        } else {
                                            ButtonVariant::Primary
                                        })
                                        .icon(LucideIcon::Code)
                                        .tooltip(s.mode_source)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_active_image_preview(false, cx);
                                        })),
                                )
                                .child(
                                    Button::new("svg-mode-preview")
                                        .xsmall()
                                        .cursor_pointer()
                                        .with_variant(if preview {
                                            ButtonVariant::Primary
                                        } else {
                                            ButtonVariant::Ghost
                                        })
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
                                    .flex()
                                    .items_center()
                                    .gap_0p5()
                                    .p_0p5()
                                    .rounded_md()
                                    .bg(colors.muted.opacity(0.65))
                                    .border_1()
                                    .border_color(colors.border)
                                    .child(
                                        Button::new("mode-source")
                                            .xsmall()
                                            .cursor_pointer()
                                            .with_variant(if mode == MarkdownViewMode::Source {
                                                ButtonVariant::Primary
                                            } else {
                                                ButtonVariant::Ghost
                                            })
                                            .icon(LucideIcon::Code)
                                            .tooltip(format!("{} ({MOD_KEY}+1)", s.mode_source))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_active_mode(MarkdownViewMode::Source, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("mode-preview")
                                            .xsmall()
                                            .cursor_pointer()
                                            .with_variant(if mode == MarkdownViewMode::Preview {
                                                ButtonVariant::Primary
                                            } else {
                                                ButtonVariant::Ghost
                                            })
                                            .icon(LucideIcon::Eye)
                                            .tooltip(format!("{} ({MOD_KEY}+2)", s.mode_preview))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_active_mode(MarkdownViewMode::Preview, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("mode-split")
                                            .xsmall()
                                            .cursor_pointer()
                                            .with_variant(if mode == MarkdownViewMode::Split {
                                                ButtonVariant::Primary
                                            } else {
                                                ButtonVariant::Ghost
                                            })
                                            .icon(LucideIcon::Columns2)
                                            .tooltip(format!("{} ({MOD_KEY}+3)", s.mode_split))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_active_mode(MarkdownViewMode::Split, cx);
                                            })),
                                    )
                                    .when(mode == MarkdownViewMode::Split, |inner| {
                                        inner.child(
                                            Button::new("toggle-sync-scroll")
                                                .xsmall()
                                                .cursor_pointer()
                                                .with_variant(if self.config.sync_scroll {
                                                    ButtonVariant::Secondary
                                                } else {
                                                    ButtonVariant::Ghost
                                                })
                                                .icon(LucideIcon::RefreshCw)
                                                .tooltip(if self.config.sync_scroll {
                                                    s.sync_scroll_on
                                                } else {
                                                    s.sync_scroll_off
                                                })
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.config.sync_scroll =
                                                        !this.config.sync_scroll;
                                                    this.save_config();
                                                    this.apply_preferences_to_all(window, cx);
                                                })),
                                        )
                                    }),
                            )
                        },
                    )
                    .when(has_tabs, |d| {
                        d.when(!hide_search, |d| {
                            d.child(
                                Button::new("tb-search")
                                    .xsmall()
                                    .ghost()
                                    .cursor_pointer()
                                    .icon(LucideIcon::Search)
                                    .tooltip(format!("{MOD_KEY}+F"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if let Some(tab) = this.active_session().cloned() {
                                            tab.update(cx, |sess, cx| sess.open_search(window, cx));
                                        }
                                    })),
                            )
                        })
                        .child(
                            Button::new("tb-more")
                                .xsmall()
                                .cursor_pointer()
                                .with_variant(if self.header_menu_open {
                                    ButtonVariant::Secondary
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .icon(LucideIcon::Ellipsis)
                                .tooltip(s.more_actions)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.header_menu_open = !this.header_menu_open;
                                    if this.header_menu_open {
                                        this.focus_handle.focus(window, cx);
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        Button::new("tb-settings")
                            .xsmall()
                            .cursor_pointer()
                            .with_variant(if self.settings_modal.read(cx).is_visible() {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .icon(LucideIcon::Settings)
                            .tooltip(s.open_settings)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_settings(window, cx);
                            })),
                    ),
            )
            // 4. Native Windows / Desktop Window Controls (Min / Max / Close)
            .child(
                div()
                    .h_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .child(render_win_ctrl(
                        "win-min",
                        ComponentIcon::WindowMinimize,
                        WindowControlArea::Min,
                        false,
                        is_windows,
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
                        &colors,
                        |_, window, _| window.zoom_window(),
                    ))
                    .child(render_win_ctrl(
                        "win-close",
                        ComponentIcon::WindowClose,
                        WindowControlArea::Close,
                        true,
                        is_windows,
                        &colors,
                        |_, window, _| window.remove_window(),
                    )),
            )
            .into_any_element()
    }
}

#[allow(clippy::too_many_arguments)]
fn render_win_ctrl(
    id: &'static str,
    icon: ComponentIcon,
    area: WindowControlArea,
    is_close: bool,
    is_windows: bool,
    colors: &gpui_component::ThemeColor,
    on_click_non_win: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let hover_bg = if is_close {
        colors.danger
    } else {
        colors.secondary_hover
    };
    let hover_fg = if is_close {
        colors.danger_foreground
    } else {
        colors.foreground
    };

    div()
        .id(id)
        .w(px(40.0))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(colors.muted_foreground)
        .hover(move |st| st.bg(hover_bg).text_color(hover_fg))
        .when(is_windows, |d| d.window_control_area(area))
        .when(!is_windows, |d| d.on_click(on_click_non_win))
        .child(Icon::new(icon).small())
}
