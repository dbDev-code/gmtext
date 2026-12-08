//! Root application shell rendering composing header, sidebar/content, status bar, and overlays.

use super::overlays::clamp_popup_origin;
use super::*;

impl Render for GmtextApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((_, _, ts)) = &self.toast_message
            && ts.elapsed() > Duration::from_secs(3)
        {
            self.toast_message = None;
        }

        let s = strings(self.config.locale);
        let colors = cx.theme().colors;
        let active_meta = self.active_tab_meta(cx);

        let desired_title = match self
            .active_tab
            .and_then(|index| self.tabs.get(index))
            .map(|entry| entry.title(cx))
        {
            Some(title) => format!("{title} - {}", s.app_name),
            None => s.app_name.to_string(),
        };
        if self.last_window_title != desired_title {
            self.last_window_title = desired_title.clone();
            window.set_window_title(&desired_title);
        }

        let header_bar = self.render_header_bar(active_meta.as_ref(), window, cx);
        let status_bar = self.render_status_bar(active_meta.as_ref(), cx);

        let main_content = if let Some(content) = self.active_content() {
            content
        } else {
            render_welcome(
                WelcomeProps {
                    locale: self.config.locale,
                    recent_files: &self.recent_entries,
                },
                WelcomeHandlers::<Self> {
                    on_open_file: Box::new(|this, window, cx| this.open_file_dialog(window, cx)),
                    on_open_folder: Box::new(|this, window, cx| {
                        this.open_folder_dialog(window, cx)
                    }),
                    on_new_tab: Box::new(|this, window, cx| this.new_untitled_tab(window, cx)),
                    on_new_diff: Box::new(|this, window, cx| {
                        this.open_scratch_diff_tab(window, cx)
                    }),
                    on_open_recent: Rc::new(|this, path, window, cx| {
                        this.open_file_path(&path, window, cx)
                    }),
                    on_remove_recent: Rc::new(|this, path, _, cx| {
                        this.config.remove_recent_file(&path);
                        this.refresh_recent_entries(cx);
                        this.save_config();
                        cx.notify();
                    }),
                    on_clear_recent: Box::new(|this, _, cx| {
                        this.config.clear_recent_files();
                        this.refresh_recent_entries(cx);
                        this.save_config();
                        cx.notify();
                    }),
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

        let show_goto = self.goto_modal.read(cx).is_visible();
        let show_settings = self.settings_modal.read(cx).is_visible();
        let show_palette = self.command_palette.read(cx).is_visible();
        let active_encoding = active_meta.map(|m| m.enc).unwrap_or(TextEncoding::Utf8);
        let active_language = active_meta.map(|m| m.lang_name).unwrap_or("Plain Text");
        let viewport_size = window.viewport_size();
        let tab_ctx_menu = self.tab_context_menu.and_then(|(ix, pos)| {
            self.tabs.get(ix).map(|t| {
                let path = t
                    .session()
                    .map(|session| session.read(cx).document().path().to_path_buf())
                    .unwrap_or_default();
                (
                    ix,
                    clamp_popup_origin(pos, 230.0, 290.0, viewport_size),
                    path,
                )
            })
        });
        let viewport_ctx_menu = self.viewport_context_menu.and_then(|(pos, has_sel)| {
            self.active_session().map(|t| {
                let menu_h = if has_sel { 224.0 } else { 190.0 };
                (
                    clamp_popup_origin(pos, 200.0, menu_h, viewport_size),
                    has_sel,
                    t.read(cx).document().path().to_path_buf(),
                )
            })
        });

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
            .on_action(cx.listener(Self::act_input_search))
            .on_action(cx.listener(Self::act_close_overlay))
            .on_action(cx.listener(Self::act_input_escape))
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
            .on_action(cx.listener(Self::act_new_tab))
            .on_action(cx.listener(Self::act_save))
            .on_action(cx.listener(Self::act_save_as))
            .on_action(cx.listener(Self::act_toggle_replace))
            .on_action(cx.listener(Self::act_compare_with_saved))
            .on_action(cx.listener(Self::act_new_diff_tab))
            .child(header_bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .child(body_area)
                    .when(self.encoding_picker_open, |d| {
                        d.child(self.render_encoding_picker(active_encoding, cx))
                    })
                    .when(self.language_picker_open, |d| {
                        d.child(self.render_language_picker(active_language, cx))
                    })
                    .when(show_goto, |d| d.child(self.goto_modal.clone()))
                    .when(show_settings, |d| d.child(self.settings_modal.clone()))
                    .when(show_palette, |d| d.child(self.command_palette.clone()))
                    .when_some(self.pending_close.clone(), |d, pending| {
                        d.child(self.render_close_confirm(pending, cx))
                    }),
            )
            .child(status_bar)
            .when_some(self.toast_message.clone(), |d, (toast, is_err, _)| {
                d.child(self.render_toast(toast, is_err, self.toast_opens_updates, cx))
            })
            .when_some(viewport_ctx_menu, |d, (pos, has_sel, path)| {
                d.child(self.render_viewport_context_menu(pos, has_sel, path, cx))
            })
            .when(self.header_menu_open, |d| {
                d.child(self.render_header_menu(cx))
            })
            .when_some(self.lightbox.clone(), |d, (path, title, ext_url)| {
                d.child(self.render_image_lightbox(path, title, ext_url, cx))
            })
            .when_some(self.mermaid_lightbox.clone(), |d, lb| {
                d.child(self.render_mermaid_lightbox(lb, cx))
            })
            .when_some(tab_ctx_menu, |d, (tab_ix, pos, path)| {
                d.child(self.render_tab_context_menu(tab_ix, pos, path, cx))
            })
            .into_any_element()
    }
}
