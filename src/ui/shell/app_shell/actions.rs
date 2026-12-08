//! Keyboard action handlers.

use super::*;

impl GmtextApp {
    // --- Action handlers ---

    pub(super) fn act_open_file(
        &mut self,
        _: &OpenFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_file_dialog(window, cx);
    }

    pub(super) fn act_open_folder(
        &mut self,
        _: &OpenFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_folder_dialog(window, cx);
    }

    pub(super) fn act_new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        self.new_untitled_tab(window, cx);
    }

    pub(super) fn act_save(&mut self, _: &SaveFile, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_session().cloned() else {
            return;
        };
        let untitled = tab.read(cx).is_untitled();
        if untitled {
            self.open_save_as_dialog(tab, window, cx);
        } else {
            tab.update(cx, |session, cx| {
                session.save(window, cx);
            });
        }
    }

    pub(super) fn act_save_as(
        &mut self,
        _: &SaveFileAs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.active_session().cloned() {
            self.open_save_as_dialog(tab, window, cx);
        }
    }

    pub(super) fn act_toggle_replace(
        &mut self,
        _: &ToggleReplace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_modal.read(cx).is_visible() || self.has_blocking_search_overlay(cx) {
            return;
        }
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |session, cx| session.open_replace(window, cx));
        }
    }

    pub(super) fn act_compare_with_saved(
        &mut self,
        _: &CompareWithSaved,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.active_session().cloned() {
            self.open_compare_with_saved(tab, window, cx);
        }
    }

    pub(super) fn act_new_diff_tab(
        &mut self,
        _: &NewDiffTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_scratch_diff_tab(window, cx);
    }

    pub(super) fn act_open_settings(
        &mut self,
        _: &OpenSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(window, cx);
    }

    pub(super) fn act_open_quick_open(
        &mut self,
        _: &OpenQuickOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_palette(false, window, cx);
    }

    pub(super) fn act_open_command_palette(
        &mut self,
        _: &OpenCommandPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_palette(true, window, cx);
    }

    pub(super) fn act_close_tab(&mut self, _: &CloseTab, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.active_tab {
            self.close_tab_at(ix, cx);
        }
    }

    pub(super) fn act_next_tab(
        &mut self,
        _: &NextTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.is_empty() {
            return;
        }
        let next = match self.active_tab {
            Some(ix) if self.tabs.len() > 1 => (ix + 1) % self.tabs.len(),
            Some(_) => return,
            None => 0,
        };
        self.active_tab = Some(next);
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.tab_context_menu = None;
        self.viewport_context_menu = None;
        self.focus_active_tab(window, cx);
        self.sync_sidebar_toc(cx);
        cx.notify();
    }

    pub(super) fn act_prev_tab(
        &mut self,
        _: &PrevTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.is_empty() {
            return;
        }
        let prev = match self.active_tab {
            Some(ix) if self.tabs.len() > 1 => {
                if ix == 0 {
                    self.tabs.len() - 1
                } else {
                    ix - 1
                }
            }
            Some(_) => return,
            None => self.tabs.len() - 1,
        };
        self.active_tab = Some(prev);
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.tab_context_menu = None;
        self.viewport_context_menu = None;
        self.focus_active_tab(window, cx);
        self.sync_sidebar_toc(cx);
        cx.notify();
    }

    pub(super) fn act_toggle_search(
        &mut self,
        _: &ToggleSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_modal.read(cx).is_visible() {
            self.settings_modal
                .update(cx, |sm, cx| sm.focus_search(window, cx));
            return;
        }
        if self.has_blocking_search_overlay(cx) {
            return;
        }
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.open_search(window, cx));
        }
    }

    pub(super) fn act_input_search(
        &mut self,
        _: &gpui_component::input::Search,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.act_toggle_search(&ToggleSearch, window, cx);
    }

    fn has_blocking_search_overlay(&self, cx: &App) -> bool {
        self.command_palette.read(cx).is_visible()
            || self.goto_modal.read(cx).is_visible()
            || self.lightbox.is_some()
            || self.mermaid_lightbox.is_some()
    }

    pub(super) fn act_input_escape(
        &mut self,
        _: &gpui_component::input::Escape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.act_close_overlay(&CloseOverlay, window, cx);
    }

    pub(super) fn act_close_overlay(
        &mut self,
        _: &CloseOverlay,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending_close.is_some() {
            self.confirm_close_cancel(cx);
            self.focus_handle.focus(window, cx);
            return;
        }
        if self.mermaid_lightbox.take().is_some() {
            self.focus_handle.focus(window, cx);
            cx.notify();
            return;
        }
        if self.lightbox.take().is_some() {
            self.focus_handle.focus(window, cx);
            cx.notify();
            return;
        }
        if self.viewport_context_menu.take().is_some() {
            self.focus_handle.focus(window, cx);
            cx.notify();
            return;
        }
        if self.header_menu_open {
            self.header_menu_open = false;
            self.focus_handle.focus(window, cx);
            cx.notify();
            return;
        }
        if self.tab_context_menu.take().is_some() {
            self.focus_handle.focus(window, cx);
            cx.notify();
            return;
        }
        if self.command_palette.read(cx).is_visible() {
            self.command_palette.update(cx, |cp, cx| cp.close(cx));
            self.focus_handle.focus(window, cx);
            return;
        }
        if self.settings_modal.read(cx).is_visible() {
            self.settings_modal.update(cx, |sm, cx| sm.close(cx));
            self.focus_handle.focus(window, cx);
            return;
        }
        if self.language_picker_open {
            self.language_picker_open = false;
            self.focus_handle.focus(window, cx);
            cx.notify();
            return;
        }
        if self.encoding_picker_open {
            self.encoding_picker_open = false;
            self.focus_handle.focus(window, cx);
            cx.notify();
            return;
        }
        if self.goto_modal.read(cx).is_visible() {
            self.goto_modal.update(cx, |gm, cx| gm.close(cx));
            self.focus_handle.focus(window, cx);
            return;
        }
        if let Some(tab) = self.active_session().cloned() {
            let editor_search = tab.read(cx).editor_search_visible(cx);
            if tab.update(cx, |sess, cx| sess.close_search(window, cx)) && !editor_search {
                self.focus_handle.focus(window, cx);
            }
        }
    }

    pub(super) fn act_next_match(&mut self, _: &NextMatch, _: &mut Window, cx: &mut Context<Self>) {
        if self.settings_modal.read(cx).is_visible() || self.has_blocking_search_overlay(cx) {
            return;
        }
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.next_match(cx));
        }
    }

    pub(super) fn act_prev_match(&mut self, _: &PrevMatch, _: &mut Window, cx: &mut Context<Self>) {
        if self.settings_modal.read(cx).is_visible() || self.has_blocking_search_overlay(cx) {
            return;
        }
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.prev_match(cx));
        }
    }

    pub(super) fn act_goto_line(
        &mut self,
        _: &OpenGotoLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.active_session() {
            let sess = tab.read(cx);
            if sess.image_preview_visible() || (sess.is_table() && sess.table_visible()) {
                return;
            }
            let total = sess.displayed_total_lines(cx);
            self.goto_modal
                .update(cx, |gm, cx| gm.open(total, window, cx));
        }
    }

    pub(super) fn act_toggle_sidebar(
        &mut self,
        _: &ToggleSidebar,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.sidebar_open = !self.config.sidebar_open;
        self.save_config();
        cx.notify();
    }

    pub(super) fn set_active_mode(&mut self, mode: MarkdownViewMode, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.set_view_mode(mode, cx));
        }
    }

    pub(super) fn set_active_table_mode(&mut self, table: bool, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.set_table_visible(table, cx));
        }
        cx.notify();
    }

    pub(super) fn set_active_json_pretty(&mut self, pretty: bool, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.set_json_pretty(pretty, cx));
        }
        cx.notify();
    }

    pub(super) fn set_active_image_preview(&mut self, visible: bool, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.set_image_preview_visible(visible, cx));
        }
        cx.notify();
    }

    pub(super) fn act_toggle_bookmark(
        &mut self,
        _: &ToggleBookmark,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.toggle_bookmark(cx));
        }
        cx.notify();
    }

    pub(super) fn act_next_bookmark(
        &mut self,
        _: &NextBookmark,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.next_bookmark(window, cx));
        }
    }

    pub(super) fn act_prev_bookmark(
        &mut self,
        _: &PrevBookmark,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.prev_bookmark(window, cx));
        }
    }

    pub(super) fn act_mode_source(
        &mut self,
        _: &ModeSource,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_active_mode(MarkdownViewMode::Source, cx);
    }

    pub(super) fn act_mode_preview(
        &mut self,
        _: &ModePreview,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_active_mode(MarkdownViewMode::Preview, cx);
    }

    pub(super) fn act_mode_split(&mut self, _: &ModeSplit, _: &mut Window, cx: &mut Context<Self>) {
        self.set_active_mode(MarkdownViewMode::Split, cx);
    }

    pub(super) fn act_toggle_wrap(
        &mut self,
        _: &ToggleWordWrap,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.word_wrap = !self.config.word_wrap;
        self.save_config();
        self.apply_preferences_to_all(window, cx);
    }

    pub(super) fn act_toggle_line_numbers(
        &mut self,
        _: &ToggleLineNumbers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.show_line_numbers = !self.config.show_line_numbers;
        self.save_config();
        self.apply_preferences_to_all(window, cx);
    }

    pub(super) fn act_zoom_in(&mut self, _: &ZoomIn, window: &mut Window, cx: &mut Context<Self>) {
        self.config.font_size = (self.config.font_size + 1.0).min(MAX_FONT_SIZE);
        self.save_config();
        self.apply_preferences_to_all(window, cx);
    }

    pub(super) fn act_zoom_out(
        &mut self,
        _: &ZoomOut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.font_size = (self.config.font_size - 1.0).max(MIN_FONT_SIZE);
        self.save_config();
        self.apply_preferences_to_all(window, cx);
    }

    pub(super) fn act_zoom_reset(
        &mut self,
        _: &ZoomReset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.font_size = DEFAULT_FONT_SIZE;
        self.save_config();
        self.apply_preferences_to_all(window, cx);
    }

    pub(super) fn act_copy(
        &mut self,
        _: &CopySelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.copy_selection(window, cx));
        }
    }

    pub(super) fn act_select_all(
        &mut self,
        _: &SelectAll,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.select_all(window, cx));
        }
    }

    pub(super) fn set_theme_mode(
        &mut self,
        mode: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.config.theme_mode == mode {
            return;
        }
        self.config.theme_mode = mode;
        apply_style(
            mode,
            self.config.ui_style,
            self.config.mono_font_family.as_deref(),
            self.config.ui_font_family.as_deref(),
            Some(window),
            cx,
        );
        self.save_config();
        self.refresh_git_gutters_for_theme(cx);
        self.settings_modal
            .update(cx, |sm, cx| sm.sync_config(self.config.clone(), window, cx));
        cx.notify();
    }

    pub(super) fn set_ui_style(
        &mut self,
        style: UiStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.config.ui_style == style {
            return;
        }
        self.config.ui_style = style;
        apply_style(
            self.config.theme_mode,
            style,
            self.config.mono_font_family.as_deref(),
            self.config.ui_font_family.as_deref(),
            Some(window),
            cx,
        );
        self.save_config();
        self.refresh_git_gutters_for_theme(cx);
        self.settings_modal
            .update(cx, |sm, cx| sm.sync_config(self.config.clone(), window, cx));
        cx.notify();
    }

    pub(super) fn act_cycle_theme(
        &mut self,
        _: &CycleTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.theme_mode = self.config.theme_mode.next();
        apply_style(
            self.config.theme_mode,
            self.config.ui_style,
            self.config.mono_font_family.as_deref(),
            self.config.ui_font_family.as_deref(),
            Some(window),
            cx,
        );
        self.save_config();
        self.refresh_git_gutters_for_theme(cx);
        self.settings_modal
            .update(cx, |sm, cx| sm.sync_config(self.config.clone(), window, cx));
        cx.notify();
    }

    pub(super) fn act_cycle_locale(
        &mut self,
        _: &CycleLocale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.locale = self.config.locale.next();
        self.save_config();
        self.apply_preferences_to_all(window, cx);
    }

    pub(super) fn act_reload(
        &mut self,
        _: &ReloadFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.active_session().cloned() {
            let editable = tab.read(cx).is_editable();
            if editable {
                tab.update(cx, |sess, cx| sess.discard_and_reload(window, cx));
                return;
            }
            let res = tab.update(cx, |sess, cx| sess.reload_from_disk(cx));
            if let Err(err) = res {
                let prefix = strings(self.config.locale).err_open_failed;
                self.set_toast(format!("{prefix}: {err}"), true, cx);
            }
        }
    }
}
