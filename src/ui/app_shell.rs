//! Main application shell (`GmtextApp`) combining TitleBar, TabBar,
//! collapsible Sidebar, active TabSession, GotoLine overlay, StatusBar,
//! drag-and-drop file loading, and preference persistence.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{
    App, AppContext as _, Context, Entity, ExternalPaths, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement, Render, SharedString, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::TitleBar;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::resizable::{h_resizable, resizable_panel};
use gpui_component::status_bar::StatusBar;
use gpui_component::tab::{Tab, TabBar};
use gpui_component::{Theme, ThemeMode};
use gpui_kit_assets::IconName as LucideIcon;

use crate::actions::*;
use crate::config::{
    AppConfig, ConfigStore, DEFAULT_FONT_SIZE, MAX_FONT_SIZE, MIN_FONT_SIZE, ThemePreference,
};
use crate::engine::Document;
use crate::i18n::strings;
use crate::markdown::MarkdownViewMode;
use crate::ui::goto_line::{GotoLineEvent, GotoLineModal};
use crate::ui::sidebar::{Sidebar, SidebarEvent};
use crate::ui::tab_session::{TabSession, TabSessionEvent, ViewerPrefs};
use crate::ui::welcome::{WelcomeProps, render_welcome};

/// Root application view inside `gpui_component::Root`.
pub struct GmtextApp {
    config_store: ConfigStore,
    config: AppConfig,
    tabs: Vec<Entity<TabSession>>,
    active_tab: Option<usize>,
    sidebar: Entity<Sidebar>,
    goto_modal: Entity<GotoLineModal>,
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
        config: AppConfig,
        initial_paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_folder = initial_paths
            .iter()
            .find(|p| p.is_dir())
            .cloned()
            .or_else(|| config.recent_folder.clone());
        let locale = config.locale;

        let sidebar = cx.new(|cx| Sidebar::new(locale, initial_folder, cx));
        let goto_modal = cx.new(|cx| GotoLineModal::new(locale, window, cx));

        let sub_sidebar = cx.subscribe_in(&sidebar, window, Self::on_sidebar_event);
        let sub_goto = cx.subscribe_in(&goto_modal, window, Self::on_goto_event);

        let mut app = Self {
            config_store,
            config,
            tabs: Vec::new(),
            active_tab: None,
            sidebar,
            goto_modal,
            focus_handle: cx.focus_handle(),
            toast_message: None,
            _subs: vec![sub_sidebar, sub_goto],
        };

        for p in initial_paths {
            if p.is_file() {
                app.open_file_path(&p, window, cx);
            } else if p.is_dir() {
                app.open_folder_path(p, cx);
            }
        }

        app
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
        self.active_tab.and_then(|ix| self.tabs.get(ix))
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
        // Focus existing tab if already open
        if let Some(existing_ix) = self
            .tabs
            .iter()
            .position(|t| t.read(cx).document().path() == path)
        {
            self.active_tab = Some(existing_ix);
            self.sync_sidebar_toc(cx);
            cx.notify();
            return;
        }

        match Document::open(path) {
            Ok(doc) => {
                let prefs = ViewerPrefs {
                    font_size: self.config.font_size,
                    word_wrap: self.config.word_wrap,
                    show_line_numbers: self.config.show_line_numbers,
                    sync_scroll_enabled: self.config.sync_scroll,
                    locale: self.config.locale,
                };

                let session = cx.new(|cx| TabSession::new(doc, prefs, window, cx));
                let sub = cx.subscribe(&session, Self::on_tab_event);
                self._subs.push(sub);
                self.tabs.push(session);
                self.active_tab = Some(self.tabs.len() - 1);

                self.config.push_recent_file(path.to_path_buf());
                self.save_config();
                self.sync_sidebar_toc(cx);
                cx.notify();
            }
            Err(err) => {
                let prefix = strings(self.config.locale).err_open_failed;
                self.set_toast(format!("{prefix}: {err}"), true, cx);
            }
        }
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
        self.tabs.remove(idx);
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

    fn apply_preferences_to_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prefs = ViewerPrefs {
            font_size: self.config.font_size,
            word_wrap: self.config.word_wrap,
            show_line_numbers: self.config.show_line_numbers,
            sync_scroll_enabled: self.config.sync_scroll,
            locale: self.config.locale,
        };

        for tab in &self.tabs {
            tab.update(cx, |sess, cx| {
                sess.apply_preferences(prefs, window, cx);
            });
        }
        self.sidebar
            .update(cx, |sb, cx| sb.set_locale(prefs.locale, cx));
        self.goto_modal
            .update(cx, |gm, cx| gm.set_locale(prefs.locale, window, cx));
        cx.notify();
    }

    fn open_file_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = rfd::FileDialog::new().pick_files();
        if let Some(files) = picked {
            for f in files {
                self.open_file_path(&f, window, cx);
            }
        }
    }

    fn open_folder_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            self.open_folder_path(folder, cx);
        }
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
            SidebarEvent::OpenFolderRequested => self.open_folder_dialog(cx),
            SidebarEvent::JumpToToc(item) => {
                if let Some(tab) = self.active_session().cloned() {
                    tab.update(cx, |sess, cx| sess.jump_to_toc(item, cx));
                }
            }
        }
    }

    fn on_goto_event(
        &mut self,
        _modal: &Entity<GotoLineModal>,
        ev: &GotoLineEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let GotoLineEvent::JumpToLine(line) = ev
            && let Some(tab) = self.active_session().cloned()
        {
            tab.update(cx, |sess, cx| sess.jump_to_line(*line, cx));
        }
    }

    fn on_tab_event(
        &mut self,
        tab: Entity<TabSession>,
        ev: &TabSessionEvent,
        cx: &mut Context<Self>,
    ) {
        match ev {
            TabSessionEvent::TitleOrStatusChanged => {
                if self.active_session() == Some(&tab) {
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

    fn act_open_folder(&mut self, _: &OpenFolder, _: &mut Window, cx: &mut Context<Self>) {
        self.open_folder_dialog(cx);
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
            self.sync_sidebar_toc(cx);
            cx.notify();
        }
    }

    fn act_prev_tab(&mut self, _: &PrevTab, _: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() > 1
            && let Some(ix) = self.active_tab
        {
            self.active_tab = Some(if ix == 0 { self.tabs.len() - 1 } else { ix - 1 });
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
        self.cycle_theme(window, cx);
    }

    fn act_cycle_locale(&mut self, _: &CycleLocale, window: &mut Window, cx: &mut Context<Self>) {
        self.cycle_locale(window, cx);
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

    fn cycle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.theme_mode = self.config.theme_mode.next();
        apply_theme_preference(self.config.theme_mode, Some(window), cx);
        self.save_config();
        cx.notify();
    }

    fn cycle_locale(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.locale = self.config.locale.next();
        self.save_config();
        self.apply_preferences_to_all(window, cx);
    }
}

/// Applies [`ThemePreference`] to `gpui_component::Theme`.
pub fn apply_theme_preference(pref: ThemePreference, window: Option<&mut Window>, cx: &mut App) {
    match pref {
        ThemePreference::Dark => Theme::change(ThemeMode::Dark, window, cx),
        ThemePreference::Light => Theme::change(ThemeMode::Light, window, cx),
        ThemePreference::System => Theme::sync_system_appearance(window, cx),
    }
}

impl Render for GmtextApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((_, _, ts)) = &self.toast_message
            && ts.elapsed() > Duration::from_secs(3)
        {
            self.toast_message = None;
        }

        let s = strings(self.config.locale);
        let colors = cx.theme().colors;
        let is_dark = cx.theme().is_dark();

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
                doc.is_markdown(),
            )
        });

        let theme_label = match self.config.theme_mode {
            ThemePreference::Dark => s.theme_dark,
            ThemePreference::Light => s.theme_light,
            ThemePreference::System => s.theme_system,
        };

        // --- TitleBar ---
        let title_bar = TitleBar::new().child(
            div()
                .w_full()
                .px_2()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                // Left: Brand + Sidebar + Open File/Folder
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
                                .bg(colors.primary.opacity(0.14))
                                .text_color(colors.primary)
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(s.app_name),
                        )
                        .child(
                            Button::new("tb-sidebar")
                                .xsmall()
                                .with_variant(if self.config.sidebar_open {
                                    gpui_component::button::ButtonVariant::Secondary
                                } else {
                                    gpui_component::button::ButtonVariant::Ghost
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
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_folder_dialog(cx);
                                })),
                        ),
                )
                // Center: Markdown 3-mode switcher (when a document is open)
                .when_some(active_meta, |d, (mode, _, _, _, _, _, _, _)| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_0p5()
                            .p_0p5()
                            .rounded_md()
                            .bg(colors.muted.opacity(0.6))
                            .border_1()
                            .border_color(colors.border.opacity(0.6))
                            .child(
                                Button::new("mode-source")
                                    .xsmall()
                                    .with_variant(if mode == MarkdownViewMode::Source {
                                        gpui_component::button::ButtonVariant::Primary
                                    } else {
                                        gpui_component::button::ButtonVariant::Ghost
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
                                        gpui_component::button::ButtonVariant::Primary
                                    } else {
                                        gpui_component::button::ButtonVariant::Ghost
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
                                        gpui_component::button::ButtonVariant::Primary
                                    } else {
                                        gpui_component::button::ButtonVariant::Ghost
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
                                            gpui_component::button::ButtonVariant::Secondary
                                        } else {
                                            gpui_component::button::ButtonVariant::Ghost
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
                // Right: Search, Wrap, LineNumbers, Zoom, Theme, Language
                .child(
                    div()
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
                            .child(
                                Button::new("tb-wrap")
                                    .xsmall()
                                    .with_variant(if self.config.word_wrap {
                                        gpui_component::button::ButtonVariant::Secondary
                                    } else {
                                        gpui_component::button::ButtonVariant::Ghost
                                    })
                                    .icon(LucideIcon::TextWrap)
                                    .tooltip(s.toggle_wrap)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.config.word_wrap = !this.config.word_wrap;
                                        this.save_config();
                                        this.apply_preferences_to_all(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("tb-linenums")
                                    .xsmall()
                                    .with_variant(if self.config.show_line_numbers {
                                        gpui_component::button::ButtonVariant::Secondary
                                    } else {
                                        gpui_component::button::ButtonVariant::Ghost
                                    })
                                    .icon(LucideIcon::Hash)
                                    .tooltip(s.toggle_line_numbers)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.config.show_line_numbers =
                                            !this.config.show_line_numbers;
                                        this.save_config();
                                        this.apply_preferences_to_all(window, cx);
                                    })),
                            )
                        })
                        .child(
                            Button::new("tb-zoom-out")
                                .xsmall()
                                .ghost()
                                .label("A-")
                                .tooltip(s.zoom_out)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.config.font_size =
                                        (this.config.font_size - 1.0).max(MIN_FONT_SIZE);
                                    this.save_config();
                                    this.apply_preferences_to_all(window, cx);
                                })),
                        )
                        .child(
                            Button::new("tb-zoom-reset")
                                .xsmall()
                                .ghost()
                                .label(format!("{}px", self.config.font_size.round() as i32))
                                .tooltip(s.zoom_reset)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.config.font_size = DEFAULT_FONT_SIZE;
                                    this.save_config();
                                    this.apply_preferences_to_all(window, cx);
                                })),
                        )
                        .child(
                            Button::new("tb-zoom-in")
                                .xsmall()
                                .ghost()
                                .label("A+")
                                .tooltip(s.zoom_in)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.config.font_size =
                                        (this.config.font_size + 1.0).min(MAX_FONT_SIZE);
                                    this.save_config();
                                    this.apply_preferences_to_all(window, cx);
                                })),
                        )
                        .child(
                            Button::new("tb-theme")
                                .xsmall()
                                .ghost()
                                .icon(if is_dark {
                                    LucideIcon::Moon
                                } else {
                                    LucideIcon::Sun
                                })
                                .label(theme_label)
                                .tooltip(s.switch_theme)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.cycle_theme(window, cx);
                                })),
                        )
                        .child(
                            Button::new("tb-locale")
                                .xsmall()
                                .ghost()
                                .icon(LucideIcon::Languages)
                                .label(self.config.locale.short_label())
                                .tooltip(s.switch_language)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.cycle_locale(window, cx);
                                })),
                        ),
                ),
        );

        // --- TabBar ---
        let tab_bar = if self.tabs.is_empty() {
            None
        } else {
            let active_ix = self.active_tab.unwrap_or(0);
            let app_entity = cx.entity().clone();
            let mut bar = TabBar::new("doc-tabs")
                .small()
                .selected_index(active_ix)
                .on_click(cx.listener(|this, ix, _, cx| {
                    this.active_tab = Some(*ix);
                    this.sync_sidebar_toc(cx);
                    cx.notify();
                }));

            for (ix, tab_entity) in self.tabs.iter().enumerate() {
                let name: SharedString = tab_entity
                    .read(cx)
                    .document()
                    .file_name()
                    .to_string()
                    .into();
                let is_md = tab_entity.read(cx).document().is_markdown();
                let e_close = app_entity.clone();
                bar = bar.child(
                    Tab::new()
                        .label(name)
                        .icon(if is_md {
                            LucideIcon::BookOpen
                        } else {
                            LucideIcon::FileText
                        })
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
                |this, _, cx| this.open_folder_dialog(cx),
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

        // --- StatusBar ---
        let mut status_bar = StatusBar::new();
        if let Some((mode, line, total_lines, file_size, enc, indexed_ok, progress, _is_md)) =
            active_meta
        {
            let pos_text = format!(
                "{} {} / {} {}",
                s.status_line_col,
                line + 1,
                total_lines,
                s.status_lines
            );
            status_bar = status_bar.left(pos_text);

            if !indexed_ok {
                status_bar =
                    status_bar.left(format!("{}: {:.0}%", s.indexing_label, progress * 100.0));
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
                .right(format_bytes(file_size))
                .right(
                    Button::new("sb-encoding")
                        .xsmall()
                        .ghost()
                        .label(enc.display_name())
                        .tooltip(s.status_encoding_tip)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(tab) = this.active_session().cloned() {
                                tab.update(cx, |sess, cx| sess.cycle_encoding(cx));
                            }
                        })),
                )
                .right(if self.config.word_wrap {
                    s.status_wrap_on
                } else {
                    s.status_wrap_off
                })
                .right(mode_label)
                .right(self.config.locale.short_label());
        } else {
            status_bar = status_bar.left(s.status_ready);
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
            status_bar = status_bar
                .right(theme_label)
                .right(self.config.locale.display_name());
        }

        div()
            .id("gmtext-root")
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
            .child(title_bar)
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
                    .child(self.goto_modal.clone()),
            )
            .child(status_bar)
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
