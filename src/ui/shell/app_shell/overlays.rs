//! Floating overlays: encoding/language pickers, context/overflow menus, and toasts.

use super::*;

impl GmtextApp {
    pub(super) fn render_encoding_picker(
        &self,
        current_enc: TextEncoding,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let s = strings(self.config.locale);
        let colors = cx.theme().colors;
        let spec = active_style_spec(cx);

        div()
            .id("encoding-picker-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.encoding_picker_open = false;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("encoding-picker-card")
                    .absolute()
                    .bottom_3()
                    .right_6()
                    .w(px(210.0))
                    .p_2()
                    .rounded(px(spec.panel_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .when(spec.enable_shadow, |d| d.shadow(popover_shadows(&spec)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .text_size(px(11.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors.muted_foreground)
                            .child(s.encoding_picker_title),
                    )
                    .children(TextEncoding::all().iter().enumerate().map(|(ix, &enc)| {
                        let active = enc == current_enc;
                        div()
                            .id(("enc-opt", ix))
                            .px_2p5()
                            .py_1p5()
                            .rounded(px((spec.control_radius - 2.0).max(2.0)))
                            .cursor_pointer()
                            .bg(if active {
                                colors.list_active
                            } else {
                                gpui::transparent_black()
                            })
                            .hover(|st| st.bg(colors.list_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(tab) = this.active_session().cloned() {
                                    tab.update(cx, |sess, cx| sess.set_encoding(enc, cx));
                                }
                                this.encoding_picker_open = false;
                                cx.notify();
                            }))
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(12.5))
                            .child(enc.display_name())
                            .when(active, |row| {
                                row.child(Icon::new(LucideIcon::Check).xsmall())
                            })
                    })),
            )
            .into_any_element()
    }

    pub(super) fn render_language_picker(
        &self,
        current_lang: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let s = strings(self.config.locale);
        let colors = cx.theme().colors;
        let spec = active_style_spec(cx);
        let needle = self
            .language_filter_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        let filtered_languages: Vec<&'static str> = ViewportHighlighter::available_languages()
            .iter()
            .filter(|lang| needle.is_empty() || lang.to_ascii_lowercase().contains(&needle))
            .take(80)
            .map(String::as_str)
            .collect();

        div()
            .id("language-picker-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.language_picker_open = false;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("language-picker-card")
                    .absolute()
                    .bottom_3()
                    .right_16()
                    .w(px(260.0))
                    .p_2()
                    .rounded(px(spec.panel_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .when(spec.enable_shadow, |d| d.shadow(popover_shadows(&spec)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(
                        div()
                            .px_2()
                            .py_0p5()
                            .text_size(px(11.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors.muted_foreground)
                            .child(s.language_picker_title),
                    )
                    .child(Input::new(&self.language_filter_input).small())
                    .child(
                        div()
                            .id("language-picker-list")
                            .max_h(px(260.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .children(filtered_languages.into_iter().enumerate().map(
                                |(ix, lang)| {
                                    let active = lang == current_lang;
                                    div()
                                        .id(("lang-opt", ix))
                                        .px_2p5()
                                        .py_1()
                                        .rounded(px((spec.control_radius - 2.0).max(2.0)))
                                        .cursor_pointer()
                                        .bg(if active {
                                            colors.list_active
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .hover(|st| st.bg(colors.list_hover))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(tab) = this.active_session().cloned() {
                                                tab.update(cx, |sess, cx| {
                                                    sess.set_language(lang, cx)
                                                });
                                            }
                                            this.language_picker_open = false;
                                            cx.notify();
                                        }))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .text_size(px(12.5))
                                        .child(lang)
                                        .when(active, |row| {
                                            row.child(Icon::new(LucideIcon::Check).xsmall())
                                        })
                                },
                            )),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_close_confirm(
        &self,
        pending: PendingClose,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let s = strings(self.config.locale);
        let colors = cx.theme().colors;
        let spec = active_style_spec(cx);
        let dirty_titles: Vec<String> = pending
            .tab_ids
            .iter()
            .filter_map(|id| {
                self.tab_by_id(cx, id).and_then(|session| {
                    let sess = session.read(cx);
                    sess.is_dirty()
                        .then(|| sess.document().file_name().to_owned())
                })
            })
            .collect();
        let file_summary = match dirty_titles.len() {
            0 => None,
            1 => Some(dirty_titles[0].clone()),
            n => {
                let preview: String = dirty_titles
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ");
                let suffix = if n > 3 { "…" } else { "" };
                Some(format!(
                    "{} ({n}): {preview}{suffix}",
                    s.editor_close_confirm_files
                ))
            }
        };

        div()
            .id("close-confirm-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .bg(gpui::rgba(0x00000059))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(460.0))
                    .p_5()
                    .rounded(px(spec.panel_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .when(spec.enable_shadow, |d| d.shadow(modal_shadows(&spec)))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_size(px(15.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors.foreground)
                            .child(s.editor_close_confirm_title),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(colors.muted_foreground)
                            .child(s.editor_close_confirm_body),
                    )
                    .when_some(file_summary, |d, summary| {
                        d.child(
                            div()
                                .px_3()
                                .py_2()
                                .rounded(px(spec.control_radius))
                                .bg(colors.muted.opacity(0.55))
                                .border_1()
                                .border_color(colors.border)
                                .text_size(px(12.5))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(colors.foreground)
                                .truncate()
                                .child(summary),
                        )
                    })
                    .child(
                        div()
                            .pt_1()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("close-confirm-cancel")
                                    .small()
                                    .ghost()
                                    .rounded(px(spec.control_radius))
                                    .cursor_pointer()
                                    .label(s.editor_close_cancel)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.confirm_close_cancel(cx);
                                    })),
                            )
                            .child(
                                Button::new("close-confirm-discard")
                                    .small()
                                    .outline()
                                    .rounded(px(spec.control_radius))
                                    .border_color(colors.danger.opacity(0.75))
                                    .text_color(colors.danger)
                                    .cursor_pointer()
                                    .label(s.editor_close_discard)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.confirm_close_discard(cx);
                                    })),
                            )
                            .child(
                                Button::new("close-confirm-save")
                                    .small()
                                    .when(spec.cta_outlined, |b| {
                                        b.outline()
                                            .bg(gpui::transparent_black())
                                            .border_color(colors.foreground)
                                            .text_color(colors.foreground)
                                    })
                                    .when(!spec.cta_outlined, |b| b.primary())
                                    .rounded(px(spec.cta_radius))
                                    .cursor_pointer()
                                    .label(s.editor_close_save)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.confirm_close_save(window, cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_toast(
        &self,
        toast: String,
        is_err: bool,
        opens_updates: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let colors = cx.theme().colors;
        let spec = active_style_spec(cx);
        div()
            .id("floating-toast")
            .absolute()
            .bottom(px(36.0))
            .right(px(16.0))
            .max_w(px(420.0))
            .px_3()
            .py_2()
            .rounded(px(spec.panel_radius))
            .border_1()
            .border_color(if is_err {
                colors.danger.opacity(0.6)
            } else {
                colors.border
            })
            .bg(colors.popover)
            .when(spec.enable_shadow, |d| d.shadow(popover_shadows(&spec)))
            .when(opens_updates && !is_err, |d| {
                d.cursor_pointer()
                    .hover(|st| st.border_color(colors.primary.opacity(0.6)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toast_message = None;
                        this.toast_opens_updates = false;
                        this.open_settings_section(SettingsSection::About, window, cx);
                    }))
            })
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(if is_err {
                        colors.danger
                    } else {
                        colors.primary
                    })
                    .child(
                        Icon::new(if is_err {
                            LucideIcon::TriangleAlert
                        } else {
                            LucideIcon::Check
                        })
                        .small(),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(colors.foreground)
                    .truncate()
                    .child(toast),
            )
            .into_any_element()
    }

    pub(super) fn render_viewport_context_menu(
        &self,
        pos: Point<Pixels>,
        has_sel: bool,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let s = strings(self.config.locale);
        let colors = cx.theme().colors;
        let spec = active_style_spec(cx);
        let path_str = path.display().to_string();
        let parent_dir = path.parent().map(PathBuf::from);

        div()
            .id("viewport-context-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.viewport_context_menu = None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.viewport_context_menu = None;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("viewport-context-card")
                    .absolute()
                    .left(pos.x)
                    .top(pos.y)
                    .w(px(200.0))
                    .p_1()
                    .rounded(px(spec.panel_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .when(spec.enable_shadow, |d| d.shadow(popover_shadows(&spec)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .when(has_sel, |card| {
                        card.child(menu_row(
                            "vctx-copy",
                            s.ctx_copy,
                            (spec.control_radius - 2.0).max(2.0),
                            &colors,
                            cx.listener(|this, _, window, cx| {
                                this.act_copy(&CopySelection, window, cx);
                                this.viewport_context_menu = None;
                                cx.notify();
                            }),
                        ))
                    })
                    .child(menu_row(
                        "vctx-select-all",
                        s.ctx_select_all,
                        (spec.control_radius - 2.0).max(2.0),
                        &colors,
                        cx.listener(|this, _, window, cx| {
                            this.act_select_all(&SelectAll, window, cx);
                            this.viewport_context_menu = None;
                            cx.notify();
                        }),
                    ))
                    .child(div().my_0p5().h(px(1.0)).bg(colors.border))
                    .child(menu_row(
                        "vctx-copy-path",
                        s.ctx_copy_path,
                        (spec.control_radius - 2.0).max(2.0),
                        &colors,
                        cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                path_str.clone(),
                            ));
                            this.viewport_context_menu = None;
                            this.set_toast(strings(this.config.locale).copied, false, cx);
                        }),
                    ))
                    .child(menu_row(
                        "vctx-reveal",
                        s.ctx_reveal,
                        (spec.control_radius - 2.0).max(2.0),
                        &colors,
                        cx.listener(move |this, _, _, cx| {
                            if let Some(dir) = &parent_dir {
                                let _ = open::that(dir);
                            }
                            this.viewport_context_menu = None;
                            cx.notify();
                        }),
                    ))
                    .child(div().my_0p5().h(px(1.0)).bg(colors.border))
                    .child(menu_row(
                        "vctx-wrap",
                        s.toggle_wrap,
                        (spec.control_radius - 2.0).max(2.0),
                        &colors,
                        cx.listener(|this, _, window, cx| {
                            this.act_toggle_wrap(&ToggleWordWrap, window, cx);
                            this.viewport_context_menu = None;
                            cx.notify();
                        }),
                    ))
                    .child(menu_row(
                        "vctx-bookmark",
                        s.ctx_toggle_bookmark,
                        (spec.control_radius - 2.0).max(2.0),
                        &colors,
                        cx.listener(|this, _, window, cx| {
                            this.act_toggle_bookmark(&ToggleBookmark, window, cx);
                            this.viewport_context_menu = None;
                            cx.notify();
                        }),
                    )),
            )
            .into_any_element()
    }

    pub(super) fn render_header_menu(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let s = strings(self.config.locale);
        let colors = cx.theme().colors;
        let spec = active_style_spec(cx);
        let row_radius = (spec.control_radius - 2.0).max(2.0);

        div()
            .id("header-menu-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.header_menu_open = false;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("header-menu-card")
                    .absolute()
                    .top(px(HEADER_HEIGHT + 2.0))
                    .right(px(116.0))
                    .w(px(220.0))
                    .p_1()
                    .rounded(px(spec.panel_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .when(spec.enable_shadow, |d| d.shadow(popover_shadows(&spec)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .flex()
                    .flex_col()
                    .when(self.active_session().is_some(), |card| {
                        card.child(menu_row(
                            "header-menu-open-external",
                            s.open_with_system,
                            row_radius,
                            &colors,
                            cx.listener(|this, _, _, cx| {
                                if let Some(tab) = this.active_session() {
                                    let path = tab.read(cx).document().path().to_path_buf();
                                    let _ = open::that(path);
                                }
                                this.header_menu_open = false;
                                cx.notify();
                            }),
                        ))
                    })
                    .child(
                        div()
                            .id("header-menu-theme")
                            .px_2p5()
                            .pt_1()
                            .pb_0p5()
                            .text_size(px(11.5))
                            .text_color(colors.muted_foreground)
                            .child(s.switch_theme),
                    )
                    .children(
                        [
                            (ThemePreference::Dark, s.theme_dark, "header-theme-dark"),
                            (ThemePreference::Light, s.theme_light, "header-theme-light"),
                            (
                                ThemePreference::System,
                                s.theme_system,
                                "header-theme-system",
                            ),
                        ]
                        .into_iter()
                        .map(|(mode, label, id)| {
                            div()
                                .id(id)
                                .px_2p5()
                                .py_1p5()
                                .rounded(px(row_radius))
                                .cursor_pointer()
                                .text_size(px(12.5))
                                .flex()
                                .items_center()
                                .gap_2()
                                .hover(|st| st.bg(colors.list_hover))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.set_theme_mode(mode, window, cx);
                                    this.header_menu_open = false;
                                    cx.notify();
                                }))
                                .child(
                                    div().w(px(14.0)).when(self.config.theme_mode == mode, |d| {
                                        d.child(Icon::new(LucideIcon::Check).xsmall())
                                    }),
                                )
                                .child(label)
                        }),
                    )
                    .child(div().my_0p5().h(px(1.0)).bg(colors.border))
                    .child(
                        div()
                            .id("header-menu-style")
                            .px_2p5()
                            .pt_1()
                            .pb_0p5()
                            .text_size(px(11.5))
                            .text_color(colors.muted_foreground)
                            .child(s.settings_ui_style),
                    )
                    .children(
                        UiStyle::all()
                            .iter()
                            .copied()
                            .enumerate()
                            .map(|(ix, ui_style)| {
                                div()
                                    .id(("header-ui-style", ix))
                                    .px_2p5()
                                    .py_1p5()
                                    .rounded(px(row_radius))
                                    .cursor_pointer()
                                    .text_size(px(12.5))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .hover(|st| st.bg(colors.list_hover))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.set_ui_style(ui_style, window, cx);
                                        this.header_menu_open = false;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .w(px(14.0))
                                            .when(self.config.ui_style == ui_style, |d| {
                                                d.child(Icon::new(LucideIcon::Check).xsmall())
                                            }),
                                    )
                                    .child(ui_style.label())
                            }),
                    )
                    .child(div().my_0p5().h(px(1.0)).bg(colors.border))
                    .child(menu_row(
                        "header-menu-palette",
                        s.command_palette,
                        row_radius,
                        &colors,
                        cx.listener(|this, _, window, cx| {
                            this.header_menu_open = false;
                            this.open_palette(true, window, cx);
                        }),
                    )),
            )
            .into_any_element()
    }

    pub(super) fn render_tab_context_menu(
        &self,
        tab_ix: usize,
        pos: Point<Pixels>,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let s = strings(self.config.locale);
        let colors = cx.theme().colors;
        let spec = active_style_spec(cx);
        let path_str = path.display().to_string();
        let parent_dir = path.parent().map(PathBuf::from);
        let tab_session = self
            .tabs
            .get(tab_ix)
            .and_then(|entry| entry.session())
            .cloned();
        let has_disk_path = tab_session.as_ref().is_some_and(|session| {
            let sess = session.read(cx);
            !sess.is_untitled() && !sess.document().path().as_os_str().is_empty()
        });
        let compare_pair = tab_session.as_ref().and_then(|left| {
            self.active_session()
                .filter(|right| right.entity_id() != left.entity_id())
                .cloned()
                .map(|right| (left.clone(), right))
        });

        div()
            .id("tab-context-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.tab_context_menu = None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.tab_context_menu = None;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("tab-context-card")
                    .absolute()
                    .left(pos.x)
                    .top(pos.y)
                    .w(px(230.0))
                    .p_1()
                    .rounded(px(spec.panel_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .when(spec.enable_shadow, |d| d.shadow(popover_shadows(&spec)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(menu_row(
                        "ctx-tab-close",
                        s.close_tab,
                        (spec.control_radius - 2.0).max(2.0),
                        &colors,
                        cx.listener(move |this, _, _, cx| {
                            this.close_tab_at(tab_ix, cx);
                        }),
                    ))
                    .child(menu_row(
                        "ctx-tab-close-others",
                        s.tab_close_others,
                        (spec.control_radius - 2.0).max(2.0),
                        &colors,
                        cx.listener(move |this, _, _, cx| {
                            this.close_other_tabs(tab_ix, cx);
                        }),
                    ))
                    .child(menu_row(
                        "ctx-tab-close-all",
                        s.tab_close_all,
                        (spec.control_radius - 2.0).max(2.0),
                        &colors,
                        cx.listener(|this, _, _, cx| {
                            this.close_all_tabs(cx);
                        }),
                    ))
                    .when_some(compare_pair, |card, (left, right)| {
                        card.child(menu_row(
                            "ctx-tab-compare-tab",
                            s.editor_diff_compare_tab,
                            (spec.control_radius - 2.0).max(2.0),
                            &colors,
                            cx.listener(move |this, _, window, cx| {
                                this.tab_context_menu = None;
                                this.open_compare_two_tabs(left.clone(), right.clone(), window, cx);
                            }),
                        ))
                    })
                    .when_some(tab_session.filter(|_| has_disk_path), |card, session| {
                        card.child(menu_row(
                            "ctx-tab-compare-saved",
                            s.editor_compare_saved,
                            (spec.control_radius - 2.0).max(2.0),
                            &colors,
                            cx.listener(move |this, _, window, cx| {
                                this.tab_context_menu = None;
                                this.open_compare_with_saved(session.clone(), window, cx);
                            }),
                        ))
                    })
                    .child(menu_row(
                        "ctx-tab-new-diff",
                        s.editor_diff_new_tab,
                        (spec.control_radius - 2.0).max(2.0),
                        &colors,
                        cx.listener(|this, _, window, cx| {
                            this.tab_context_menu = None;
                            this.open_scratch_diff_tab(window, cx);
                        }),
                    ))
                    .when(has_disk_path, |card| {
                        card.child(div().my_0p5().h(px(1.0)).bg(colors.border))
                            .child(menu_row(
                                "ctx-tab-copy-path",
                                s.tab_copy_path,
                                (spec.control_radius - 2.0).max(2.0),
                                &colors,
                                cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        path_str.clone(),
                                    ));
                                    this.tab_context_menu = None;
                                    this.set_toast(strings(this.config.locale).copied, false, cx);
                                }),
                            ))
                            .child(menu_row(
                                "ctx-tab-reveal",
                                s.tab_reveal_in_explorer,
                                (spec.control_radius - 2.0).max(2.0),
                                &colors,
                                cx.listener(move |this, _, _, cx| {
                                    if let Some(dir) = &parent_dir {
                                        let _ = open::that(dir);
                                    }
                                    this.tab_context_menu = None;
                                    cx.notify();
                                }),
                            ))
                    }),
            )
            .into_any_element()
    }
}

fn menu_row(
    id: &'static str,
    label: &'static str,
    radius: f32,
    colors: &gpui_component::ThemeColor,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let hover_bg = colors.list_hover;
    div()
        .id(id)
        .px_2p5()
        .py_1p5()
        .rounded(px(radius))
        .cursor_pointer()
        .text_size(px(12.5))
        .hover(move |st| st.bg(hover_bg))
        .on_click(on_click)
        .child(label)
}

pub(super) fn clamp_popup_origin(
    pos: Point<Pixels>,
    menu_w: f32,
    menu_h: f32,
    viewport: gpui::Size<Pixels>,
) -> Point<Pixels> {
    let margin = 8.0;
    let vp_w = f32::from(viewport.width);
    let vp_h = f32::from(viewport.height);
    let max_x = (vp_w - menu_w - margin).max(margin);
    let max_y = (vp_h - menu_h - margin).max(margin);
    point(
        px(f32::from(pos.x).clamp(margin, max_x)),
        px(f32::from(pos.y).clamp(margin, max_y)),
    )
}

#[cfg(test)]
mod tests {
    use super::clamp_popup_origin;
    use gpui::{point, px, size};

    #[test]
    fn clamp_popup_origin_keeps_menus_inside_viewport() {
        let vp = size(px(800.0), px(600.0));
        assert_eq!(
            clamp_popup_origin(point(px(120.0), px(140.0)), 200.0, 190.0, vp),
            point(px(120.0), px(140.0))
        );
        assert_eq!(
            clamp_popup_origin(point(px(780.0), px(580.0)), 200.0, 190.0, vp),
            point(px(592.0), px(402.0))
        );
        assert_eq!(
            clamp_popup_origin(point(px(2.0), px(1.0)), 200.0, 190.0, vp),
            point(px(8.0), px(8.0))
        );
        let tiny = size(px(150.0), px(120.0));
        assert_eq!(
            clamp_popup_origin(point(px(100.0), px(100.0)), 200.0, 190.0, tiny),
            point(px(8.0), px(8.0))
        );
    }
}
