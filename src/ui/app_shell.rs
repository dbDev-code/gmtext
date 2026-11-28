//! Main application shell (`GmtextApp`) combining a click-safe custom HeaderBar,
//! TabBar, collapsible Sidebar, active TabSession, GotoLine / Settings modals,
//! Encoding Picker popover, interactive StatusBar, async native file dialogs,
//! drag-and-drop file loading, and preference persistence.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use gpui::{
    App, AppContext as _, Context, Entity, ExternalPaths, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement, PathPromptOptions, Pixels,
    Point, Render, SharedString, StatefulInteractiveElement as _, Styled, Window, WindowBounds,
    WindowControlArea, div, prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_component::resizable::{ResizableState, h_resizable, resizable_panel};
use gpui_component::status_bar::StatusBar;
use gpui_component::tab::{Tab, TabBar};
use gpui_component::tooltip::Tooltip;
use gpui_component::{Icon, IconName as ComponentIcon};
use gpui_kit_assets::IconName as LucideIcon;

use crate::actions::*;
use crate::config::{
    AppConfig, ConfigStore, DEFAULT_FONT_SIZE, MAX_FONT_SIZE, MIN_FONT_SIZE, WindowGeometry,
};
use crate::engine::{Document, TextEncoding};
use crate::i18n::strings;
use crate::markdown::MarkdownViewMode;
use crate::ui::goto_line::{GotoLineEvent, GotoLineModal};
use crate::ui::settings_modal::{SettingsEvent, SettingsModal};
use crate::ui::sidebar::{Sidebar, SidebarEvent};
use crate::ui::tab_session::{TabSession, TabSessionEvent, ViewerPrefs};
use crate::ui::theme_palette::apply_theme;
use crate::ui::welcome::{WelcomeProps, render_welcome};

const HEADER_HEIGHT: f32 = 38.0;

struct TabEntry {
    session: Entity<TabSession>,
    _sub: gpui::Subscription,
}

/// Root application view inside `gpui_component::Root`.
pub struct GmtextApp {
    config_store: ConfigStore,
    config: AppConfig,
    tabs: Vec<TabEntry>,
    active_tab: Option<usize>,
    sidebar: Entity<Sidebar>,
    goto_modal: Entity<GotoLineModal>,
    settings_modal: Entity<SettingsModal>,
    encoding_picker_open: bool,
    loading_path: Option<PathBuf>,
    tab_context_menu: Option<(usize, Point<Pixels>)>,
    last_window_title: String,
    focus_handle: FocusHandle,
    toast_message: Option<(String, bool, Instant)>,
    _subs: Vec<gpui::Subscription>,
}

impl Focusable for GmtextApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl GmtextApp {
    pub fn new(
        config_store: ConfigStore,
        mut config: AppConfig,
        initial_paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_folder = initial_paths
            .iter()
            .find(|p| p.is_dir())
            .cloned()
            .or_else(|| config.recent_folder.clone());
        let has_initial_files = initial_paths.iter().any(|p| p.is_file());

        // Keep Welcome screen spacious & centered when no folder or files are active yet.
        if initial_folder.is_none() && !has_initial_files {
            config.sidebar_open = false;
        }

        let locale = config.locale;
        let sidebar = cx.new(|cx| Sidebar::new(locale, initial_folder, cx));
        let goto_modal = cx.new(|cx| GotoLineModal::new(locale, window, cx));
        let settings_modal =
            cx.new(|cx| SettingsModal::new(config.clone(), config_store.path().to_path_buf(), cx));

        let sub_sidebar = cx.subscribe_in(&sidebar, window, Self::on_sidebar_event);
        let sub_goto = cx.subscribe_in(&goto_modal, window, Self::on_goto_event);
        let sub_settings = cx.subscribe_in(&settings_modal, window, Self::on_settings_event);

        let mut app = Self {
            config_store,
            config,
            tabs: Vec::new(),
            active_tab: None,
            sidebar,
            goto_modal,
            settings_modal,
            encoding_picker_open: false,
            loading_path: None,
            tab_context_menu: None,
            last_window_title: String::new(),
            focus_handle: cx.focus_handle(),
            toast_message: None,
            _subs: vec![sub_sidebar, sub_goto, sub_settings],
        };

        // Ensure global shortcuts (`Ctrl+O`, `Ctrl+,`, ...) work immediately on launch.
        app.focus_handle.focus(window, cx);

        // Save window geometry cleanly when the window is closed.
        let app_entity = cx.entity().clone();
        window.on_window_should_close(cx, move |window, cx| {
            let bounds = match window.window_bounds() {
                WindowBounds::Windowed(b)
                | WindowBounds::Maximized(b)
                | WindowBounds::Fullscreen(b) => b,
            };
            let geom = WindowGeometry {
                x: f32::from(bounds.origin.x),
                y: f32::from(bounds.origin.y),
                width: f32::from(bounds.size.width),
                height: f32::from(bounds.size.height),
                maximized: window.is_maximized(),
            };
            app_entity.update(cx, |this, _| {
                this.config.window_state = Some(geom);
                this.save_config();
            });
            true
        });

        app.start_external_file_watcher(cx);

        for p in initial_paths {
            if p.is_file() {
                app.open_file_path(&p, window, cx);
            } else if p.is_dir() {
                app.open_folder_path(p, cx);
            }
        }

        app
    }

    fn start_external_file_watcher(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(1500))
                    .await;
                let probe = this
                    .read_with(cx, |app, cx| {
                        app.active_session().map(|sess| {
                            let s = sess.read(cx);
                            (
                                sess.clone(),
                                s.document().path().to_path_buf(),
                                s.file_stamp(),
                            )
                        })
                    })
                    .ok()
                    .flatten();

                let Some((tab_entity, path, (old_mtime, old_len))) = probe else {
                    if this.read_with(cx, |_, _| ()).is_err() {
                        break;
                    }
                    continue;
                };

                let meta: Option<(Option<SystemTime>, u64)> = cx
                    .background_executor()
                    .spawn(async move {
                        fs::metadata(&path)
                            .ok()
                            .map(|m| (m.modified().ok(), m.len()))
                    })
                    .await;

                if let Some((new_mtime, new_len)) = meta
                    && (new_mtime != old_mtime || new_len != old_len)
                {
                    let _ = this.update(cx, |app, cx| {
                        if app.active_session() == Some(&tab_entity) {
                            let _ = tab_entity.update(cx, |sess, cx| {
                                sess.on_external_metadata(new_mtime, new_len, cx)
                            });
                        }
                    });
                }
            }
        })
        .detach();
    }

    fn save_config(&self) {
        if let Err(err) = self.config_store.save(&self.config) {
            tracing::warn!("Failed to persist config: {}", err);
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>, is_error: bool, cx: &mut Context<Self>) {
        self.toast_message = Some((msg.into(), is_error, Instant::now()));
        cx.notify();
    }

    fn active_session(&self) -> Option<&Entity<TabSession>> {
        self.active_tab
            .and_then(|ix| self.tabs.get(ix))
            .map(|entry| &entry.session)
    }

    fn current_viewer_prefs(&self) -> ViewerPrefs {
        ViewerPrefs {
            font_size: self.config.font_size,
            line_height: self.config.line_height,
            word_wrap: self.config.word_wrap,
            show_line_numbers: self.config.show_line_numbers,
            sync_scroll_enabled: self.config.sync_scroll,
            default_md_mode: self.config.default_md_mode,
            md_huge_threshold_mb: self.config.md_huge_threshold_mb,
            md_max_width: self.config.md_max_width,
            locale: self.config.locale,
        }
    }

    fn sync_sidebar_toc(&self, cx: &mut Context<Self>) {
        if let Some(session) = self.active_session() {
            let sess = session.read(cx);
            let is_md = sess.document().is_markdown();
            let toc = sess.toc_items();
            self.sidebar.update(cx, |sb, cx| {
                sb.set_toc(is_md, toc, cx);
            });
        } else {
            self.sidebar.update(cx, |sb, cx| {
                sb.set_toc(false, Vec::new(), cx);
            });
        }
    }

    pub fn open_file_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.open_file_path_at(path, None, window, cx);
    }

    pub fn open_file_path_at(
        &mut self,
        path: &Path,
        fragment: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = gmtext::pathnorm::normalize_user_path(path);
        if let Some(existing_ix) = self
            .tabs
            .iter()
            .position(|t| t.session.read(cx).document().path() == path)
        {
            self.active_tab = Some(existing_ix);
            self.encoding_picker_open = false;
            self.tab_context_menu = None;
            if let Some(fragment) = fragment.clone() {
                self.tabs[existing_ix]
                    .session
                    .update(cx, |sess, cx| sess.reveal_anchor(&fragment, cx));
            }
            self.sync_sidebar_toc(cx);
            cx.notify();
            return;
        }

        let target = path;
        self.loading_path = Some(target.clone());
        cx.notify();

        let target_bg = target.clone();
        let fragment_bg = fragment.clone();
        cx.spawn_in(window, async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { Document::open(&target_bg) })
                .await;

            let _ = this.update_in(cx, |this, window, cx| {
                if this.loading_path.as_ref() == Some(&target) {
                    this.loading_path = None;
                }
                if let Some(existing_ix) = this
                    .tabs
                    .iter()
                    .position(|t| t.session.read(cx).document().path() == target)
                {
                    this.active_tab = Some(existing_ix);
                    this.encoding_picker_open = false;
                    this.tab_context_menu = None;
                    if let Some(fragment) = fragment_bg.clone() {
                        this.tabs[existing_ix].session.update(cx, |sess, cx| {
                            sess.reveal_anchor(&fragment, cx);
                        });
                    }
                    this.sync_sidebar_toc(cx);
                    cx.notify();
                    return;
                }

                match res {
                    Ok(doc) => {
                        let prefs = this.current_viewer_prefs();
                        let session = cx.new(|cx| TabSession::new(doc, prefs, window, cx));
                        if let Some(fragment) = fragment_bg.clone() {
                            session.update(cx, |sess, cx| sess.reveal_anchor(&fragment, cx));
                        }
                        let sub = cx.subscribe_in(&session, window, Self::on_tab_event);
                        this.tabs.push(TabEntry { session, _sub: sub });
                        this.active_tab = Some(this.tabs.len() - 1);
                        this.encoding_picker_open = false;
                        this.tab_context_menu = None;

                        this.config.push_recent_file(target);
                        this.save_config();
                        this.sync_sidebar_toc(cx);
                        cx.notify();
                    }
                    Err(err) => {
                        let prefix = strings(this.config.locale).err_open_failed;
                        this.set_toast(format!("{prefix}: {err}"), true, cx);
                    }
                }
            });
        })
        .detach();
    }

    pub fn open_folder_path(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.config.recent_folder = Some(folder.clone());
        self.config.sidebar_open = true;
        self.save_config();
        self.sidebar.update(cx, |sb, cx| {
            sb.set_folder(folder, cx);
        });
        cx.notify();
    }

    fn close_tab_at(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.tabs.len() {
            return;
        }
        // Dropping `TabEntry` automatically drops its subscription (`_sub`), preventing leaks.
        self.tabs.remove(idx);
        self.encoding_picker_open = false;
        self.tab_context_menu = None;
        if self.tabs.is_empty() {
            self.active_tab = None;
        } else if let Some(active) = self.active_tab {
            if active >= self.tabs.len() {
                self.active_tab = Some(self.tabs.len() - 1);
            } else if idx < active {
                self.active_tab = Some(active - 1);
            }
        }
        self.sync_sidebar_toc(cx);
        cx.notify();
    }

    fn close_other_tabs(&mut self, keep_idx: usize, cx: &mut Context<Self>) {
        if keep_idx >= self.tabs.len() {
            return;
        }
        let kept = self.tabs.swap_remove(keep_idx);
        self.tabs.clear();
        self.tabs.push(kept);
        self.active_tab = Some(0);
        self.encoding_picker_open = false;
        self.tab_context_menu = None;
        self.sync_sidebar_toc(cx);
        cx.notify();
    }

    fn close_all_tabs(&mut self, cx: &mut Context<Self>) {
        self.tabs.clear();
        self.active_tab = None;
        self.encoding_picker_open = false;
        self.tab_context_menu = None;
        self.sync_sidebar_toc(cx);
        cx.notify();
    }

    fn apply_preferences_to_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prefs = self.current_viewer_prefs();

        for tab in &self.tabs {
            tab.session.update(cx, |sess, cx| {
                sess.apply_preferences(prefs, window, cx);
            });
        }
        self.sidebar
            .update(cx, |sb, cx| sb.set_locale(prefs.locale, cx));
        self.goto_modal
            .update(cx, |gm, cx| gm.set_locale(prefs.locale, window, cx));
        self.settings_modal
            .update(cx, |sm, cx| sm.sync_config(self.config.clone(), cx));
        cx.notify();
    }

    /// Non-blocking native file picker using GPUI's platform prompt.
    fn open_file_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(strings(self.config.locale).open_file.into()),
        });

        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    for p in paths {
                        if p.is_file() {
                            this.open_file_path(&p, window, cx);
                        }
                    }
                });
            }
        })
        .detach();
    }

    /// Non-blocking native folder picker using GPUI's platform prompt.
    fn open_folder_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(strings(self.config.locale).open_folder.into()),
        });

        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update_in(cx, |this, _window, cx| {
                    if let Some(folder) = paths.into_iter().next()
                        && folder.is_dir()
                    {
                        this.open_folder_path(folder, cx);
                    }
                });
            }
        })
        .detach();
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.encoding_picker_open = false;
        self.settings_modal
            .update(cx, |sm, cx| sm.open(self.config.clone(), cx));
        cx.notify();
    }

    fn on_sidebar_event(
        &mut self,
        _sidebar: &Entity<Sidebar>,
        ev: &SidebarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            SidebarEvent::OpenFile(path) => self.open_file_path(path, window, cx),
            SidebarEvent::OpenFolderRequested => self.open_folder_dialog(window, cx),
            SidebarEvent::JumpToToc(item) => {
                if let Some(tab) = self.active_session().cloned() {
                    tab.update(cx, |sess, cx| sess.jump_to_toc(item, window, cx));
                }
            }
        }
    }

    fn on_goto_event(
        &mut self,
        _modal: &Entity<GotoLineModal>,
        ev: &GotoLineEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let GotoLineEvent::JumpToLine(line) = ev
            && let Some(tab) = self.active_session().cloned()
        {
            tab.update(cx, |sess, cx| sess.jump_to_line(*line, window, cx));
        }
    }

    fn on_settings_event(
        &mut self,
        _modal: &Entity<SettingsModal>,
        ev: &SettingsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            SettingsEvent::ConfigChanged(new_cfg) => {
                let theme_changed = self.config.theme_mode != new_cfg.theme_mode
                    || self.config.color_scheme != new_cfg.color_scheme
                    || self.config.mono_font_family != new_cfg.mono_font_family
                    || self.config.ui_font_family != new_cfg.ui_font_family;
                self.config = new_cfg.clone();
                self.save_config();
                if theme_changed {
                    apply_theme(
                        self.config.theme_mode,
                        self.config.color_scheme,
                        self.config.mono_font_family.as_deref(),
                        self.config.ui_font_family.as_deref(),
                        Some(window),
                        cx,
                    );
                }
                self.apply_preferences_to_all(window, cx);
            }
            SettingsEvent::ClearRecentFiles => {
                self.config.clear_recent_files();
                self.save_config();
                cx.notify();
            }
            SettingsEvent::ResetDefaults => {
                self.config.reset_defaults();
                self.save_config();
                apply_theme(
                    self.config.theme_mode,
                    self.config.color_scheme,
                    self.config.mono_font_family.as_deref(),
                    self.config.ui_font_family.as_deref(),
                    Some(window),
                    cx,
                );
                self.apply_preferences_to_all(window, cx);
            }
            SettingsEvent::Closed => {
                cx.notify();
            }
        }
    }

    fn on_tab_event(
        &mut self,
        tab: &Entity<TabSession>,
        ev: &TabSessionEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            TabSessionEvent::TitleOrStatusChanged => {
                if self.active_session() == Some(tab) {
                    self.sync_sidebar_toc(cx);
                }
                cx.notify();
            }
            TabSessionEvent::CopyFeedback { chars, capped } => {
                let s = strings(self.config.locale);
                let msg = if *capped {
                    s.status_copy_capped.to_string()
                } else {
                    format!("{} ({chars})", s.status_copied_chars)
                };
                self.set_toast(msg, *capped, cx);
            }
            TabSessionEvent::OpenLocalFile { path, fragment } => {
                self.open_file_path_at(path, fragment.clone(), window, cx);
            }
            TabSessionEvent::OpenLocalDirectory(path) => {
                self.open_folder_path(path.clone(), cx);
            }
            TabSessionEvent::LocalLinkMissing(path) => {
                let prefix = strings(self.config.locale).err_link_missing;
                self.set_toast(format!("{prefix}: {}", path.display()), true, cx);
            }
        }
    }

    fn handle_drop_paths(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for p in paths.paths() {
            if p.is_dir() {
                self.open_folder_path(p.clone(), cx);
            } else if p.is_file() {
                self.open_file_path(p, window, cx);
            }
        }
    }

    // --- Action handlers ---

    fn act_open_file(&mut self, _: &OpenFile, window: &mut Window, cx: &mut Context<Self>) {
        self.open_file_dialog(window, cx);
    }

    fn act_open_folder(&mut self, _: &OpenFolder, window: &mut Window, cx: &mut Context<Self>) {
        self.open_folder_dialog(window, cx);
    }

    fn act_open_settings(&mut self, _: &OpenSettings, _: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(cx);
    }

    fn act_close_tab(&mut self, _: &CloseTab, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.active_tab {
            self.close_tab_at(ix, cx);
        }
    }

    fn act_next_tab(&mut self, _: &NextTab, _: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() > 1
            && let Some(ix) = self.active_tab
        {
            self.active_tab = Some((ix + 1) % self.tabs.len());
            self.encoding_picker_open = false;
            self.sync_sidebar_toc(cx);
            cx.notify();
        }
    }

    fn act_prev_tab(&mut self, _: &PrevTab, _: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() > 1
            && let Some(ix) = self.active_tab
        {
            self.active_tab = Some(if ix == 0 { self.tabs.len() - 1 } else { ix - 1 });
            self.encoding_picker_open = false;
            self.sync_sidebar_toc(cx);
            cx.notify();
        }
    }

    fn act_toggle_search(&mut self, _: &ToggleSearch, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.open_search(window, cx));
        }
    }

    fn act_close_overlay(&mut self, _: &CloseOverlay, _: &mut Window, cx: &mut Context<Self>) {
        if self.tab_context_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.settings_modal.read(cx).is_visible() {
            self.settings_modal.update(cx, |sm, cx| sm.close(cx));
            return;
        }
        if self.encoding_picker_open {
            self.encoding_picker_open = false;
            cx.notify();
            return;
        }
        if self.goto_modal.read(cx).is_visible() {
            self.goto_modal.update(cx, |gm, cx| gm.close(cx));
            return;
        }
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| {
                sess.close_search(cx);
            });
        }
    }

    fn act_next_match(&mut self, _: &NextMatch, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.next_match(cx));
        }
    }

    fn act_prev_match(&mut self, _: &PrevMatch, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.prev_match(cx));
        }
    }

    fn act_goto_line(&mut self, _: &OpenGotoLine, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session() {
            let total = tab.read(cx).document().total_lines();
            self.goto_modal
                .update(cx, |gm, cx| gm.open(total, window, cx));
        }
    }

    fn act_toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.config.sidebar_open = !self.config.sidebar_open;
        self.save_config();
        cx.notify();
    }

    fn set_active_mode(&mut self, mode: MarkdownViewMode, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.set_view_mode(mode, cx));
        }
    }

    fn act_mode_source(&mut self, _: &ModeSource, _: &mut Window, cx: &mut Context<Self>) {
        self.set_active_mode(MarkdownViewMode::Source, cx);
    }

    fn act_mode_preview(&mut self, _: &ModePreview, _: &mut Window, cx: &mut Context<Self>) {
        self.set_active_mode(MarkdownViewMode::Preview, cx);
    }

    fn act_mode_split(&mut self, _: &ModeSplit, _: &mut Window, cx: &mut Context<Self>) {
        self.set_active_mode(MarkdownViewMode::Split, cx);
    }

    fn act_toggle_wrap(&mut self, _: &ToggleWordWrap, window: &mut Window, cx: &mut Context<Self>) {
        self.config.word_wrap = !self.config.word_wrap;
        self.save_config();
        self.apply_preferences_to_all(window, cx);
    }

    fn act_toggle_line_numbers(
        &mut self,
        _: &ToggleLineNumbers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.show_line_numbers = !self.config.show_line_numbers;
        self.save_config();
        self.apply_preferences_to_all(window, cx);
    }

    fn act_zoom_in(&mut self, _: &ZoomIn, window: &mut Window, cx: &mut Context<Self>) {
        self.config.font_size = (self.config.font_size + 1.0).min(MAX_FONT_SIZE);
        self.save_config();
        self.apply_preferences_to_all(window, cx);
    }

    fn act_zoom_out(&mut self, _: &ZoomOut, window: &mut Window, cx: &mut Context<Self>) {
        self.config.font_size = (self.config.font_size - 1.0).max(MIN_FONT_SIZE);
        self.save_config();
        self.apply_preferences_to_all(window, cx);
    }

    fn act_zoom_reset(&mut self, _: &ZoomReset, window: &mut Window, cx: &mut Context<Self>) {
        self.config.font_size = DEFAULT_FONT_SIZE;
        self.save_config();
        self.apply_preferences_to_all(window, cx);
    }

    fn act_copy(&mut self, _: &CopySelection, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.copy_selection(window, cx));
        }
    }

    fn act_select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.select_all(cx));
        }
    }

    fn act_cycle_theme(&mut self, _: &CycleTheme, window: &mut Window, cx: &mut Context<Self>) {
        self.config.theme_mode = self.config.theme_mode.next();
        apply_theme(
            self.config.theme_mode,
            self.config.color_scheme,
            self.config.mono_font_family.as_deref(),
            self.config.ui_font_family.as_deref(),
            Some(window),
            cx,
        );
        self.save_config();
        self.settings_modal
            .update(cx, |sm, cx| sm.sync_config(self.config.clone(), cx));
        cx.notify();
    }

    fn act_cycle_locale(&mut self, _: &CycleLocale, window: &mut Window, cx: &mut Context<Self>) {
        self.config.locale = self.config.locale.next();
        self.save_config();
        self.apply_preferences_to_all(window, cx);
    }

    fn act_reload(&mut self, _: &ReloadFile, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session().cloned() {
            let res = tab.update(cx, |sess, cx| sess.reload_from_disk(cx));
            if let Err(err) = res {
                let prefix = strings(self.config.locale).err_open_failed;
                self.set_toast(format!("{prefix}: {err}"), true, cx);
            }
        }
    }

    /// Custom header bar where interactive buttons sit OUTSIDE `WindowControlArea::Drag`
    /// so Windows `WM_NCHITTEST` never swallows button clicks.
    fn render_header_bar(
        &self,
        active_mode: Option<MarkdownViewMode>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let s = strings(self.config.locale);
        let colors = cx.theme().colors;
        let is_windows = cfg!(target_os = "windows");
        let is_maximized = window.is_maximized();

        let drag_spacer = |id: &'static str| {
            let d = div()
                .id(id)
                .flex_1()
                .h_full()
                .when(!cfg!(target_family = "wasm"), |d| {
                    d.window_control_area(WindowControlArea::Drag)
                });
            // On Windows, `WindowControlArea::Drag` (`HTCAPTION`) lets DefWindowProc
            // toggle Maximize <-> Restore natively on `WM_NCLBUTTONDBLCLK`. Calling
            // `window.zoom_window()` here on Windows would force `SW_MAXIMIZE` even when
            // already maximized. Only handle double-click manually on macOS / Linux.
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
            .pl_3()
            .bg(colors.title_bar)
            .border_b_1()
            .border_color(colors.title_bar_border)
            .flex()
            .items_center()
            // 1. Left Interactive Controls (outside Drag area)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(colors.primary.opacity(0.15))
                            .text_color(colors.primary)
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(s.app_name),
                    )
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
                    .child(
                        Button::new("tb-open-file")
                            .xsmall()
                            .ghost()
                            .icon(LucideIcon::FileText)
                            .label(s.open_file)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_file_dialog(window, cx);
                            })),
                    )
                    .child(
                        Button::new("tb-open-folder")
                            .xsmall()
                            .ghost()
                            .icon(LucideIcon::FolderOpen)
                            .label(s.open_folder)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_folder_dialog(window, cx);
                            })),
                    ),
            )
            // 2. Drag Spacer Left
            .child(drag_spacer("header-drag-left"))
            // 3. Center Markdown 3-Mode Switcher (when a document is open)
            .when_some(active_mode, |d, mode| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_0p5()
                        .p_0p5()
                        .rounded_md()
                        .bg(colors.muted.opacity(0.75))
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
                                .label(s.mode_source)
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
                                .label(s.mode_preview)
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
                                .label(s.mode_split)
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
                                        this.config.sync_scroll = !this.config.sync_scroll;
                                        this.save_config();
                                        this.apply_preferences_to_all(window, cx);
                                    })),
                            )
                        }),
                )
            })
            // 4. Drag Spacer Right
            .child(drag_spacer("header-drag-right"))
            // 5. Right Utility Controls (Search + Settings Gear)
            .child(
                div()
                    .pr_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(self.active_tab.is_some(), |d| {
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
            // 6. Native Windows / Desktop Window Controls (Min / Max / Close)
            .child(
                div()
                    .h_full()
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

        let header_bar = self.render_header_bar(active_meta.map(|m| m.0), window, cx);

        // --- TabBar ---
        let tab_bar = if self.tabs.is_empty() {
            None
        } else {
            let active_ix = self.active_tab.unwrap_or(0);
            let app_entity = cx.entity().clone();
            let mut bar = TabBar::new("doc-tabs")
                .small()
                .menu(true)
                .max_width(px(220.0))
                .selected_index(active_ix)
                .on_click(cx.listener(|this, ix, _, cx| {
                    this.active_tab = Some(*ix);
                    this.encoding_picker_open = false;
                    this.tab_context_menu = None;
                    this.sync_sidebar_toc(cx);
                    cx.notify();
                }))
                .suffix(
                    div().pr_2().flex().items_center().child(
                        Button::new("tabbar-new-open")
                            .xsmall()
                            .ghost()
                            .icon(LucideIcon::Plus)
                            .tooltip(s.open_file)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_file_dialog(window, cx);
                            })),
                    ),
                );

            for (ix, tab_entry) in self.tabs.iter().enumerate() {
                let doc = tab_entry.session.read(cx).document();
                let name: SharedString = doc.file_name().to_string().into();
                let full_path_tip: SharedString = doc.path().display().to_string().into();
                let is_md = doc.is_markdown();
                let e_close = app_entity.clone();
                let e_mid = app_entity.clone();
                let e_right = app_entity.clone();
                bar = bar.child(
                    Tab::new()
                        .tooltip(move |window, cx| {
                            Tooltip::new(full_path_tip.clone()).build(window, cx)
                        })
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
                                cx.notify();
                            });
                        })
                        .prefix(
                            div()
                                .pl_2()
                                .flex()
                                .items_center()
                                .text_color(colors.muted_foreground)
                                .child(
                                    Icon::new(if is_md {
                                        LucideIcon::BookOpen
                                    } else {
                                        LucideIcon::FileText
                                    })
                                    .xsmall(),
                                ),
                        )
                        .label(name)
                        .suffix(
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
                        ),
                );
            }
            Some(bar)
        };

        // --- Main Content ---
        let main_content = if let Some(tab) = self.active_session() {
            tab.clone().into_any_element()
        } else {
            render_welcome(
                WelcomeProps {
                    locale: self.config.locale,
                    recent_files: &self.config.recent_files,
                },
                |this, window, cx| this.open_file_dialog(window, cx),
                |this, window, cx| this.open_folder_dialog(window, cx),
                |this, _, cx| this.open_settings(cx),
                |this, path, window, cx| this.open_file_path(&path, window, cx),
                |this, _, cx| {
                    this.config.clear_recent_files();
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
            if let Some((toast, is_err, _)) = &self.toast_message {
                status_bar = status_bar.left(
                    div()
                        .text_color(if *is_err {
                            colors.danger
                        } else {
                            colors.primary
                        })
                        .child(toast.clone()),
                );
            }

            let mode_label = match mode {
                MarkdownViewMode::Source => s.mode_source,
                MarkdownViewMode::Preview => s.mode_preview,
                MarkdownViewMode::Split => s.mode_split,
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
                )
                .right(
                    div()
                        .px_1p5()
                        .text_color(colors.muted_foreground)
                        .child(mode_label),
                );
        } else {
            status_bar = status_bar.left(div().px_1p5().text_color(colors.muted_foreground).child(
                if self.loading_path.is_some() {
                    s.status_loading_file
                } else {
                    s.status_ready
                },
            ));
            if let Some((toast, is_err, _)) = &self.toast_message {
                status_bar = status_bar.left(
                    div()
                        .text_color(if *is_err {
                            colors.danger
                        } else {
                            colors.primary
                        })
                        .child(toast.clone()),
                );
            }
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
        let tab_ctx_menu = self.tab_context_menu.and_then(|(ix, pos)| {
            self.tabs
                .get(ix)
                .map(|t| (ix, pos, t.session.read(cx).document().path().to_path_buf()))
        });

        div()
            .id("gmtext-root")
            .role(gpui::Role::Application)
            .track_focus(&self.focus_handle)
            .key_context("GmtextApp")
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.background)
            .text_color(colors.foreground)
            .on_drop::<ExternalPaths>(cx.listener(Self::handle_drop_paths))
            .on_action(cx.listener(Self::act_open_file))
            .on_action(cx.listener(Self::act_open_folder))
            .on_action(cx.listener(Self::act_open_settings))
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
            .child(header_bar)
            .when_some(tab_bar, |d, bar| {
                d.child(
                    div()
                        .w_full()
                        .border_b_1()
                        .border_color(colors.border)
                        .bg(colors.tab_bar)
                        .child(bar),
                )
            })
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
                    .when(show_goto, |d| d.child(self.goto_modal.clone()))
                    .when(show_settings, |d| d.child(self.settings_modal.clone())),
            )
            .child(status_bar)
            .when_some(tab_ctx_menu, |d, (tab_ix, pos, path)| {
                let path_str = path.display().to_string();
                let parent_dir = path.parent().map(PathBuf::from);
                d.child(
                    div()
                        .id("tab-context-backdrop")
                        .absolute()
                        .inset_0()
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

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}
