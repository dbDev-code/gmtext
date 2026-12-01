//! App shell rendering: header bar, main content, status bar and overlays.

use super::*;

impl GmtextApp {
    /// Unified 38px header bar hosting brand/tabs, view mode switcher, utility actions,
    /// drag spacers (`WindowControlArea::Drag`), and native window controls.
    pub(super) fn render_header_bar(
        &self,
        active_mode: Option<(MarkdownViewMode, bool)>,
        table_mode: Option<(bool, bool, bool)>,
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
                                .icon(LucideIcon::FilePlus)
                                .tooltip(format!("{} (Ctrl+O)", s.open_file))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_file_dialog(window, cx);
                                })),
                        )
                        .child(
                            Button::new("tb-open-folder")
                                .xsmall()
                                .ghost()
                                .icon(LucideIcon::FolderOpen)
                                .tooltip(format!("{} (Ctrl+Shift+O)", s.open_folder))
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
                                    let doc = tab_entry.session.read(cx).document();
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
                                                        .left_0()
                                                        .right_0()
                                                        .h(px(2.0))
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
                                        .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                                            cx.stop_propagation();
                                            let pos = ev.position;
                                            e_right.update(cx, |this, cx| {
                                                this.tab_context_menu = Some((ix, pos));
                                                this.viewport_context_menu = None;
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
                                        .child(
                                            Button::new(("close-tab", ix))
                                                .xsmall()
                                                .ghost()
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
                                    .icon(LucideIcon::Plus)
                                    .tooltip(format!("{} (Ctrl+O)", s.open_file))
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
                                            .with_variant(if mode == MarkdownViewMode::Source {
                                                ButtonVariant::Primary
                                            } else {
                                                ButtonVariant::Ghost
                                            })
                                            .icon(LucideIcon::Code)
                                            .tooltip(format!("{} (Ctrl+1)", s.mode_source))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_active_mode(MarkdownViewMode::Source, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("mode-preview")
                                            .xsmall()
                                            .with_variant(if mode == MarkdownViewMode::Preview {
                                                ButtonVariant::Primary
                                            } else {
                                                ButtonVariant::Ghost
                                            })
                                            .icon(LucideIcon::Eye)
                                            .tooltip(format!("{} (Ctrl+2)", s.mode_preview))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_active_mode(MarkdownViewMode::Preview, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("mode-split")
                                            .xsmall()
                                            .with_variant(if mode == MarkdownViewMode::Split {
                                                ButtonVariant::Primary
                                            } else {
                                                ButtonVariant::Ghost
                                            })
                                            .icon(LucideIcon::Columns2)
                                            .tooltip(format!("{} (Ctrl+3)", s.mode_split))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_active_mode(MarkdownViewMode::Split, cx);
                                            })),
                                    )
                                    .when(mode == MarkdownViewMode::Split, |inner| {
                                        inner.child(
                                            Button::new("toggle-sync-scroll")
                                                .xsmall()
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
                        d.child(
                            Button::new("tb-search")
                                .xsmall()
                                .ghost()
                                .icon(LucideIcon::Search)
                                .tooltip("Ctrl+F")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(tab) = this.active_session().cloned() {
                                        tab.update(cx, |sess, cx| sess.open_search(window, cx));
                                    }
                                })),
                        )
                        .child(
                            Button::new("tb-more")
                                .xsmall()
                                .with_variant(if self.header_menu_open {
                                    ButtonVariant::Secondary
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .icon(LucideIcon::Ellipsis)
                                .tooltip(s.more_actions)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.header_menu_open = !this.header_menu_open;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        Button::new("tb-settings")
                            .xsmall()
                            .with_variant(if self.settings_modal.read(cx).is_visible() {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .icon(LucideIcon::Settings)
                            .tooltip(s.open_settings)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_settings(cx);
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

impl Render for GmtextApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((_, _, ts)) = &self.toast_message
            && ts.elapsed() > Duration::from_secs(3)
        {
            self.toast_message = None;
        }

        let s = strings(self.config.locale);
        let colors = cx.theme().colors;

        let active_meta = self.active_session().map(|tab| {
            let sess = tab.read(cx);
            let doc = sess.document();
            (
                sess.view_mode(),
                sess.active_line(cx),
                doc.total_lines(),
                doc.file_size(),
                doc.encoding(),
                doc.is_indexing_complete(),
                doc.indexing_progress(),
                sess.is_wrap_capped(cx),
                sess.is_auto_reload(),
                sess.is_externally_modified(),
                doc.is_markdown(),
                sess.language_name(),
                sess.is_table(),
                sess.table_available(),
                sess.table_visible(),
            )
        });

        let desired_title = match self.active_session() {
            Some(tab) => format!("{} - {}", tab.read(cx).document().file_name(), s.app_name),
            None => s.app_name.to_string(),
        };
        if self.last_window_title != desired_title {
            self.last_window_title = desired_title.clone();
            window.set_window_title(&desired_title);
        }

        let header_bar = self.render_header_bar(
            active_meta.map(|m| (m.0, m.10)),
            active_meta.map(|m| (m.12, m.13, m.14)),
            window,
            cx,
        );

        // --- Main Content ---
        let main_content = if let Some(tab) = self.active_session() {
            tab.clone().into_any_element()
        } else {
            render_welcome(
                WelcomeProps {
                    locale: self.config.locale,
                    recent_files: &self.recent_entries,
                },
                |this, window, cx| this.open_file_dialog(window, cx),
                |this, window, cx| this.open_folder_dialog(window, cx),
                |this, _, cx| this.open_settings(cx),
                |this, path, window, cx| this.open_file_path(&path, window, cx),
                |this, path, _, cx| {
                    this.config.remove_recent_file(&path);
                    this.refresh_recent_entries();
                    this.save_config();
                    cx.notify();
                },
                |this, _, cx| {
                    this.config.clear_recent_files();
                    this.refresh_recent_entries();
                    this.save_config();
                    cx.notify();
                },
                cx,
            )
            .into_any_element()
        };

        let body_area = if self.config.sidebar_open {
            div()
                .size_full()
                .child(
                    h_resizable("main-layout")
                        .on_resize(cx.listener(|this, state: &Entity<ResizableState>, _, cx| {
                            if let Some(&w) = state.read(cx).sizes().first() {
                                let new_w = f32::from(w).clamp(160.0, 520.0);
                                if (new_w - this.config.sidebar_width).abs() >= 1.0 {
                                    this.config.sidebar_width = new_w;
                                    this.save_config();
                                }
                            }
                        }))
                        .child(
                            resizable_panel()
                                .size(px(self.config.sidebar_width))
                                .size_range(px(170.0)..px(480.0))
                                .child(self.sidebar.clone()),
                        )
                        .child(resizable_panel().child(main_content)),
                )
                .into_any_element()
        } else {
            div().size_full().child(main_content).into_any_element()
        };

        // --- StatusBar (interactive items) ---
        let mut status_bar = StatusBar::new();
        let active_encoding = active_meta.map(|m| m.4);
        let active_language = active_meta.map(|m| m.11);

        if let Some((
            mode,
            line,
            total_lines,
            file_size,
            enc,
            indexed_ok,
            progress,
            wrap_capped,
            auto_reload,
            externally_modified,
            is_md,
            lang_name,
            is_table,
            _table_available,
            table_visible,
        )) = active_meta
        {
            let pos_text = format!(
                "{} {} / {} {}",
                s.status_line_col,
                line + 1,
                total_lines,
                s.status_lines
            );
            status_bar = status_bar.left(
                Button::new("sb-goto-line")
                    .xsmall()
                    .ghost()
                    .label(pos_text)
                    .tooltip(s.status_goto_tip)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.goto_modal
                            .update(cx, |gm, cx| gm.open(total_lines, window, cx));
                    })),
            );

            if !indexed_ok {
                status_bar =
                    status_bar.left(format!("{}: {:.0}%", s.indexing_label, progress * 100.0));
            }
            if self.loading_path.is_some() {
                status_bar = status_bar.left(
                    div()
                        .px_1p5()
                        .text_color(colors.primary)
                        .child(s.status_loading_file),
                );
            }
            if externally_modified {
                status_bar = status_bar.left(
                    Button::new("sb-ext-modified")
                        .xsmall()
                        .outline()
                        .icon(LucideIcon::RefreshCw)
                        .label(s.status_file_changed)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.act_reload(&ReloadFile, window, cx);
                        })),
                );
            }

            let mode_label = if is_table && table_visible {
                s.mode_table
            } else {
                match mode {
                    MarkdownViewMode::Source => s.mode_source,
                    MarkdownViewMode::Preview => s.mode_preview,
                    MarkdownViewMode::Split => s.mode_split,
                }
            };
            status_bar = status_bar
                .right(
                    div()
                        .px_1p5()
                        .text_color(colors.muted_foreground)
                        .child(format_bytes(file_size)),
                )
                .right(
                    Button::new("sb-tail")
                        .xsmall()
                        .with_variant(if auto_reload {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .label(if auto_reload {
                            s.status_tail_on
                        } else {
                            s.status_tail_off
                        })
                        .tooltip(s.status_tail_tip)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(tab) = this.active_session().cloned() {
                                tab.update(cx, |sess, cx| sess.toggle_auto_reload(cx));
                            }
                        })),
                )
                .right(
                    Button::new("sb-language")
                        .xsmall()
                        .with_variant(if self.language_picker_open {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .label(lang_name)
                        .tooltip(s.status_language_tip)
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.language_picker_open {
                                this.language_picker_open = false;
                                cx.notify();
                            } else {
                                this.open_language_picker(window, cx);
                            }
                        })),
                )
                .right(
                    Button::new("sb-encoding")
                        .xsmall()
                        .with_variant(if self.encoding_picker_open {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .label(enc.display_name())
                        .tooltip(s.status_encoding_tip)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.language_picker_open = false;
                            this.encoding_picker_open = !this.encoding_picker_open;
                            cx.notify();
                        })),
                )
                .right(
                    Button::new("sb-wrap")
                        .xsmall()
                        .ghost()
                        .label(if wrap_capped {
                            s.status_wrap_capped
                        } else if self.config.word_wrap {
                            s.status_wrap_on
                        } else {
                            s.status_wrap_off
                        })
                        .tooltip(s.toggle_wrap)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.config.word_wrap = !this.config.word_wrap;
                            this.save_config();
                            this.apply_preferences_to_all(window, cx);
                        })),
                )
                .right(
                    Button::new("sb-font-size")
                        .xsmall()
                        .ghost()
                        .label(format!("{}px", self.config.font_size.round() as i32))
                        .tooltip(s.open_settings)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_settings(cx);
                        })),
                );
            if is_md {
                status_bar = status_bar.right(
                    div()
                        .px_1p5()
                        .text_color(colors.muted_foreground)
                        .child(mode_label),
                );
            }
        } else {
            status_bar = status_bar.left(div().px_1p5().text_color(colors.muted_foreground).child(
                if self.loading_path.is_some() {
                    s.status_loading_file
                } else {
                    s.status_ready
                },
            ));
            status_bar = status_bar.right(
                Button::new("sb-open-settings")
                    .xsmall()
                    .ghost()
                    .icon(LucideIcon::Settings)
                    .label(self.config.locale.display_name())
                    .tooltip(s.open_settings)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_settings(cx);
                    })),
            );
        }

        let show_goto = self.goto_modal.read(cx).is_visible();
        let show_settings = self.settings_modal.read(cx).is_visible();
        let show_palette = self.command_palette.read(cx).is_visible();
        let tab_ctx_menu = self.tab_context_menu.and_then(|(ix, pos)| {
            self.tabs
                .get(ix)
                .map(|t| (ix, pos, t.session.read(cx).document().path().to_path_buf()))
        });
        let viewport_ctx_menu = self.viewport_context_menu.and_then(|(pos, has_sel)| {
            self.active_session()
                .map(|t| (pos, has_sel, t.read(cx).document().path().to_path_buf()))
        });
        let filtered_languages: Vec<&'static str> = if self.language_picker_open {
            let needle = self
                .language_filter_input
                .read(cx)
                .value()
                .trim()
                .to_ascii_lowercase();
            ViewportHighlighter::available_languages()
                .iter()
                .filter(|lang| needle.is_empty() || lang.to_ascii_lowercase().contains(&needle))
                .take(80)
                .map(String::as_str)
                .collect()
        } else {
            Vec::new()
        };

        div()
            .id("gmtext-root")
            .role(gpui::Role::Application)
            .track_focus(&self.focus_handle)
            .key_context("GmtextApp")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(colors.background)
            .text_color(colors.foreground)
            .on_drop::<ExternalPaths>(cx.listener(Self::handle_drop_paths))
            .on_action(cx.listener(Self::act_open_file))
            .on_action(cx.listener(Self::act_open_folder))
            .on_action(cx.listener(Self::act_open_settings))
            .on_action(cx.listener(Self::act_open_quick_open))
            .on_action(cx.listener(Self::act_open_command_palette))
            .on_action(cx.listener(Self::act_close_tab))
            .on_action(cx.listener(Self::act_next_tab))
            .on_action(cx.listener(Self::act_prev_tab))
            .on_action(cx.listener(Self::act_toggle_search))
            .on_action(cx.listener(Self::act_close_overlay))
            .on_action(cx.listener(Self::act_next_match))
            .on_action(cx.listener(Self::act_prev_match))
            .on_action(cx.listener(Self::act_goto_line))
            .on_action(cx.listener(Self::act_toggle_sidebar))
            .on_action(cx.listener(Self::act_mode_source))
            .on_action(cx.listener(Self::act_mode_preview))
            .on_action(cx.listener(Self::act_mode_split))
            .on_action(cx.listener(Self::act_toggle_wrap))
            .on_action(cx.listener(Self::act_toggle_line_numbers))
            .on_action(cx.listener(Self::act_zoom_in))
            .on_action(cx.listener(Self::act_zoom_out))
            .on_action(cx.listener(Self::act_zoom_reset))
            .on_action(cx.listener(Self::act_copy))
            .on_action(cx.listener(Self::act_select_all))
            .on_action(cx.listener(Self::act_cycle_theme))
            .on_action(cx.listener(Self::act_cycle_locale))
            .on_action(cx.listener(Self::act_reload))
            .on_action(cx.listener(Self::act_toggle_bookmark))
            .on_action(cx.listener(Self::act_next_bookmark))
            .on_action(cx.listener(Self::act_prev_bookmark))
            .child(header_bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .child(body_area)
                    // Encoding Picker Popover (bottom-right above status bar)
                    .when(self.encoding_picker_open, |d| {
                        let current_enc = active_encoding.unwrap_or(TextEncoding::Utf8);
                        d.child(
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
                                        .rounded_lg()
                                        .border_1()
                                        .border_color(colors.border)
                                        .bg(colors.popover)
                                        .shadow_lg()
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
                                        .children(TextEncoding::all().iter().enumerate().map(
                                            |(ix, &enc)| {
                                                let active = enc == current_enc;
                                                div()
                                                    .id(("enc-opt", ix))
                                                    .px_2p5()
                                                    .py_1p5()
                                                    .rounded_sm()
                                                    .cursor_pointer()
                                                    .bg(if active {
                                                        colors.list_active
                                                    } else {
                                                        gpui::transparent_black()
                                                    })
                                                    .hover(|st| st.bg(colors.list_hover))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if let Some(tab) =
                                                            this.active_session().cloned()
                                                        {
                                                            tab.update(cx, |sess, cx| {
                                                                sess.set_encoding(enc, cx)
                                                            });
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
                                                        row.child(
                                                            Icon::new(LucideIcon::Check).xsmall(),
                                                        )
                                                    })
                                            },
                                        )),
                                ),
                        )
                    })
                    // Language Picker Popover (bottom-right above status bar)
                    .when(self.language_picker_open, |d| {
                        let current_lang = active_language.unwrap_or("Plain Text");
                        d.child(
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
                                        .rounded_lg()
                                        .border_1()
                                        .border_color(colors.border)
                                        .bg(colors.popover)
                                        .shadow_lg()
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
                                                .children(
                                                    filtered_languages.into_iter().enumerate().map(
                                                        |(ix, lang)| {
                                                            let active = lang == current_lang;
                                                            div()
                                                                .id(("lang-opt", ix))
                                                                .px_2p5()
                                                                .py_1()
                                                                .rounded_sm()
                                                                .cursor_pointer()
                                                                .bg(if active {
                                                                    colors.list_active
                                                                } else {
                                                                    gpui::transparent_black()
                                                                })
                                                                .hover(|st| st.bg(colors.list_hover))
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        if let Some(tab) = this
                                                                            .active_session()
                                                                            .cloned()
                                                                        {
                                                                            tab.update(
                                                                                cx,
                                                                                |sess, cx| {
                                                                                    sess.set_language(
                                                                                        lang, cx,
                                                                                    )
                                                                                },
                                                                            );
                                                                        }
                                                                        this.language_picker_open =
                                                                            false;
                                                                        cx.notify();
                                                                    },
                                                                ))
                                                                .flex()
                                                                .items_center()
                                                                .justify_between()
                                                                .text_size(px(12.5))
                                                                .child(lang)
                                                                .when(active, |row| {
                                                                    row.child(
                                                                        Icon::new(
                                                                            LucideIcon::Check,
                                                                        )
                                                                        .xsmall(),
                                                                    )
                                                                })
                                                        },
                                                    ),
                                                ),
                                        ),
                                ),
                        )
                    })
                    .when(show_goto, |d| d.child(self.goto_modal.clone()))
                    .when(show_settings, |d| d.child(self.settings_modal.clone()))
                    .when(show_palette, |d| d.child(self.command_palette.clone())),
            )
            .child(status_bar)
            // Floating bottom-right Toast notification
            .when_some(self.toast_message.clone(), |d, (toast, is_err, _)| {
                d.child(
                    div()
                        .id("floating-toast")
                        .absolute()
                        .bottom(px(36.0))
                        .right(px(16.0))
                        .max_w(px(420.0))
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(if is_err {
                            colors.danger.opacity(0.6)
                        } else {
                            colors.border
                        })
                        .bg(colors.popover)
                        .shadow_lg()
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
                        ),
                )
            })
            // Viewport right-click context menu
            .when_some(viewport_ctx_menu, |d, (pos, has_sel, path)| {
                let path_str = path.display().to_string();
                let parent_dir = path.parent().map(PathBuf::from);
                d.child(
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
                                .rounded_lg()
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.popover)
                                .shadow_lg()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .when(has_sel, |card| {
                                    card.child(
                                        div()
                                            .id("vctx-copy")
                                            .px_2p5()
                                            .py_1p5()
                                            .rounded_sm()
                                            .cursor_pointer()
                                            .text_size(px(12.5))
                                            .hover(|st| st.bg(colors.list_hover))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.act_copy(&CopySelection, window, cx);
                                                this.viewport_context_menu = None;
                                                cx.notify();
                                            }))
                                            .child(s.ctx_copy),
                                    )
                                })
                                .child(
                                    div()
                                        .id("vctx-select-all")
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .text_size(px(12.5))
                                        .hover(|st| st.bg(colors.list_hover))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.act_select_all(&SelectAll, window, cx);
                                            this.viewport_context_menu = None;
                                            cx.notify();
                                        }))
                                        .child(s.ctx_select_all),
                                )
                                .child(div().my_0p5().h(px(1.0)).bg(colors.border))
                                .child(
                                    div()
                                        .id("vctx-copy-path")
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .text_size(px(12.5))
                                        .hover(|st| st.bg(colors.list_hover))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                path_str.clone(),
                                            ));
                                            this.viewport_context_menu = None;
                                            this.set_toast(
                                                strings(this.config.locale).copied,
                                                false,
                                                cx,
                                            );
                                        }))
                                        .child(s.ctx_copy_path),
                                )
                                .child(
                                    div()
                                        .id("vctx-reveal")
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .text_size(px(12.5))
                                        .hover(|st| st.bg(colors.list_hover))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(dir) = &parent_dir {
                                                let _ = open::that(dir);
                                            }
                                            this.viewport_context_menu = None;
                                            cx.notify();
                                        }))
                                        .child(s.ctx_reveal),
                                )
                                .child(div().my_0p5().h(px(1.0)).bg(colors.border))
                                .child(
                                    div()
                                        .id("vctx-wrap")
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .text_size(px(12.5))
                                        .hover(|st| st.bg(colors.list_hover))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.act_toggle_wrap(&ToggleWordWrap, window, cx);
                                            this.viewport_context_menu = None;
                                            cx.notify();
                                        }))
                                        .child(s.toggle_wrap),
                                )
                                .child(
                                    div()
                                        .id("vctx-bookmark")
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .text_size(px(12.5))
                                        .hover(|st| st.bg(colors.list_hover))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.act_toggle_bookmark(
                                                &ToggleBookmark,
                                                window,
                                                cx,
                                            );
                                            this.viewport_context_menu = None;
                                            cx.notify();
                                        }))
                                        .child(s.ctx_toggle_bookmark),
                                ),
                        ),
                )
            })
            // Header overflow menu
            .when(self.header_menu_open, |d| {
                d.child(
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
                                .top(px(HEADER_HEIGHT - 4.0))
                                .right(px(8.0))
                                .w(px(220.0))
                                .p_1()
                                .rounded_lg()
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.popover)
                                .shadow_lg()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .id("header-menu-open-external")
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .text_size(px(12.5))
                                        .hover(|st| st.bg(colors.list_hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(tab) = this.active_session() {
                                                let path = tab
                                                    .read(cx)
                                                    .document()
                                                    .path()
                                                    .to_path_buf();
                                                let _ = open::that(path);
                                            }
                                            this.header_menu_open = false;
                                            cx.notify();
                                        }))
                                        .child(s.open_with_system),
                                )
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
                                .children([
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
                                        .rounded_sm()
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
                                        .child(div().w(px(14.0)).when(
                                            self.config.theme_mode == mode,
                                            |d| {
                                                d.child(
                                                    Icon::new(LucideIcon::Check).xsmall(),
                                                )
                                            },
                                        ))
                                        .child(label)
                                }))
                                .child(
                                    div()
                                        .id("header-menu-palette")
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .text_size(px(12.5))
                                        .hover(|st| st.bg(colors.list_hover))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.header_menu_open = false;
                                            this.open_palette(true, window, cx);
                                        }))
                                        .child(s.command_palette),
                                ),
                        ),
                )
            })
            // Image Lightbox overlay
            .when_some(self.lightbox.clone(), |d, (path, title, ext_url)| {
                let open_target = ext_url.unwrap_or_else(|| path.display().to_string());
                d.child(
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
                                .rounded_xl()
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.popover)
                                .shadow_xl()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .child(
                                    img(path)
                                        .id("image-lightbox-img")
                                        .max_w(relative(0.86))
                                        .max_h(relative(0.76))
                                        .object_fit(gpui::ObjectFit::Contain)
                                        .rounded_lg(),
                                ),
                        )
                        .child(
                            div()
                                .id("image-lightbox-bar")
                                .px_3()
                                .py_1p5()
                                .rounded_lg()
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
                                        .icon(LucideIcon::Close)
                                        .label(s.lightbox_close)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.lightbox = None;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
            })
            // Interactive Mermaid Zoom/Pan Lightbox overlay
            .when_some(self.mermaid_lightbox.clone(), |d, lb| {
                let is_dark = cx.theme().is_dark();
                let zoom_pct = format!("{}%", (lb.zoom * 100.0).round() as i32);
                let src_for_copy = lb.source.clone();
                let bounds_writer = Rc::clone(&lb.frame_bounds);
                let canvas_el = render_mermaid_canvas(&lb.diagram, lb.zoom, is_dark, &colors);

                d.child(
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
                                .rounded_xl()
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.background)
                                .shadow_xl()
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
                                .on_mouse_move(cx.listener(
                                    |this, ev: &MouseMoveEvent, _, cx| {
                                        if let Some(ref mut state) = this.mermaid_lightbox
                                            && state.dragging
                                        {
                                            state.pan = point(
                                                state.pan_start.x + (ev.position.x - state.drag_start.x),
                                                state.pan_start.y + (ev.position.y - state.drag_start.y),
                                            );
                                            cx.notify();
                                        }
                                    },
                                ))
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
                                    let new_pan_x =
                                        anchor_x - (anchor_x - f32::from(state.pan.x)) * ratio;
                                    let new_pan_y =
                                        anchor_y - (anchor_y - f32::from(state.pan.y)) * ratio;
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
                                .rounded_lg()
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.popover)
                                .shadow_md()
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
                                        .icon(LucideIcon::Close)
                                        .label(s.lightbox_close)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.mermaid_lightbox = None;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
            })
            .when_some(tab_ctx_menu, |d, (tab_ix, pos, path)| {
                let path_str = path.display().to_string();
                let parent_dir = path.parent().map(PathBuf::from);
                d.child(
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
                                .w(px(196.0))
                                .p_1()
                                .rounded_lg()
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.popover)
                                .shadow_lg()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .id("ctx-tab-close")
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .text_size(px(12.5))
                                        .hover(|st| st.bg(colors.list_hover))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.close_tab_at(tab_ix, cx);
                                        }))
                                        .child(s.close_tab),
                                )
                                .child(
                                    div()
                                        .id("ctx-tab-close-others")
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .text_size(px(12.5))
                                        .hover(|st| st.bg(colors.list_hover))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.close_other_tabs(tab_ix, cx);
                                        }))
                                        .child(s.tab_close_others),
                                )
                                .child(
                                    div()
                                        .id("ctx-tab-close-all")
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .text_size(px(12.5))
                                        .hover(|st| st.bg(colors.list_hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.close_all_tabs(cx);
                                        }))
                                        .child(s.tab_close_all),
                                )
                                .child(div().my_0p5().h(px(1.0)).bg(colors.border))
                                .child(
                                    div()
                                        .id("ctx-tab-copy-path")
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .text_size(px(12.5))
                                        .hover(|st| st.bg(colors.list_hover))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                path_str.clone(),
                                            ));
                                            this.tab_context_menu = None;
                                            this.set_toast(
                                                strings(this.config.locale).copied,
                                                false,
                                                cx,
                                            );
                                        }))
                                        .child(s.tab_copy_path),
                                )
                                .child(
                                    div()
                                        .id("ctx-tab-reveal")
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .text_size(px(12.5))
                                        .hover(|st| st.bg(colors.list_hover))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(dir) = &parent_dir {
                                                let _ = open::that(dir);
                                            }
                                            this.tab_context_menu = None;
                                            cx.notify();
                                        }))
                                        .child(s.tab_reveal_in_explorer),
                                ),
                        ),
                )
            })
            .into_any_element()
    }
}
