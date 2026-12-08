//! Main application shell (`GmtextApp`) combining a click-safe custom HeaderBar,
//! TabBar, collapsible Sidebar, active TabSession, GotoLine / Settings modals,
//! Encoding Picker popover, interactive StatusBar, async native file dialogs,
//! drag-and-drop file loading, and preference persistence.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, App, AppContext as _, Bounds, ClipboardItem, Context, CursorStyle, Entity,
    ExternalPaths, FocusHandle, Focusable, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathPromptOptions, Pixels, Point,
    Render, ScrollEvent, SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _,
    Task, Window, WindowBounds, WindowControlArea, div, img, point, prelude::FluentBuilder as _,
    px, relative,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::resizable::{ResizableState, h_resizable, resizable_panel};
use gpui_component::status_bar::StatusBar;
use gpui_component::tooltip::Tooltip;
use gpui_component::{Icon, IconName as ComponentIcon};
use gpui_kit_assets::IconName as LucideIcon;

use crate::actions::*;
use crate::bookmarks::{BookmarkStore, SharedBookmarks};
use crate::config::{
    AppConfig, ConfigStore, DEFAULT_FONT_SIZE, DefaultMdMode, MAX_FONT_SIZE, MIN_FONT_SIZE,
    SessionTabState, ThemePreference, UiStyle, WindowGeometry,
};
use crate::engine::{Document, LineEnding, TextEncoding, TextStats, ViewportHighlighter};
use crate::i18n::strings;
use crate::markdown::{MarkdownViewMode, MermaidDiagram};
use crate::session::{
    DiskConflictStatus, PersistedTab, PersistedTabKind, SessionManifest, SessionStore,
};
use crate::ui::common::file_icons::file_icon_and_color;
use crate::ui::document::diff_view::{
    CompareBaseline, DiffPrefs, DiffView, DiffViewEvent, GitDiffTarget,
};
use crate::ui::document::mermaid_view::render_mermaid_canvas;
use crate::ui::document::tab_session::{TabSession, TabSessionEvent, ViewerPrefs};
use crate::ui::settings_modal::{SettingsEvent, SettingsModal, SettingsSection};
use crate::ui::shell::command_palette::{CommandPaletteModal, PaletteCommand, PaletteEvent};
use crate::ui::shell::goto_line::{GotoLineEvent, GotoLineModal};
use crate::ui::shell::sidebar::{Sidebar, SidebarBookmarkItem, SidebarEvent, SidebarTab};
use crate::ui::shell::tray::{TrayCommand, TrayController, hide_window, show_and_focus_window};
use crate::ui::shell::welcome::{
    RecentFileEntry, WelcomeHandlers, WelcomeProps, format_file_size, render_welcome,
};
use crate::ui::styles::{active_style_spec, apply_style, modal_shadows, popover_shadows};
use gmtext::git::GitRepoStatus;
use gmtext::single_instance::SingleInstanceServer;
use gmtext::updater::{UpdateUiState, cleanup_old_binary};

const HEADER_HEIGHT: f32 = 38.0;

enum TabContent {
    Document(Entity<TabSession>),
    Diff(Entity<DiffView>),
}

struct TabEntry {
    content: TabContent,
    _sub: Option<gpui::Subscription>,
}

impl TabEntry {
    fn document(session: Entity<TabSession>, sub: gpui::Subscription) -> Self {
        Self {
            content: TabContent::Document(session),
            _sub: Some(sub),
        }
    }

    fn diff(view: Entity<DiffView>) -> Self {
        Self {
            content: TabContent::Diff(view),
            _sub: None,
        }
    }

    fn diff_with_sub(view: Entity<DiffView>, sub: gpui::Subscription) -> Self {
        Self {
            content: TabContent::Diff(view),
            _sub: Some(sub),
        }
    }

    fn session(&self) -> Option<&Entity<TabSession>> {
        match &self.content {
            TabContent::Document(session) => Some(session),
            TabContent::Diff(_) => None,
        }
    }

    fn diff_view(&self) -> Option<&Entity<DiffView>> {
        match &self.content {
            TabContent::Document(_) => None,
            TabContent::Diff(view) => Some(view),
        }
    }

    fn entity_id(&self) -> gpui::EntityId {
        match &self.content {
            TabContent::Document(session) => session.entity_id(),
            TabContent::Diff(view) => view.entity_id(),
        }
    }

    fn tab_id(&self, cx: &App) -> String {
        match &self.content {
            TabContent::Document(session) => session.read(cx).tab_id().to_owned(),
            TabContent::Diff(view) => view.read(cx).tab_id().to_owned(),
        }
    }

    fn title(&self, cx: &App) -> String {
        match &self.content {
            TabContent::Document(session) => session.read(cx).document().file_name().to_owned(),
            TabContent::Diff(view) => view.read(cx).title().to_owned(),
        }
    }

    fn is_dirty(&self, cx: &App) -> bool {
        match &self.content {
            TabContent::Document(session) => session.read(cx).is_dirty(),
            TabContent::Diff(_) => false,
        }
    }
}

#[derive(Debug, Clone)]
struct PendingClose {
    tab_ids: Vec<String>,
    quit_after: bool,
    saving_id: Option<String>,
}

enum RestoredTab {
    Document {
        doc: Arc<Document>,
        highlighter: Arc<ViewportHighlighter>,
        stamp: (Option<SystemTime>, u64),
        persisted: PersistedTab,
        draft: Option<String>,
        conflict: Option<DiskConflictStatus>,
    },
    Diff {
        persisted: PersistedTab,
        left_label: String,
        right_label: String,
        left_text: String,
        right_text: String,
    },
}

#[derive(Clone)]
struct MermaidLightboxState {
    diagram: Arc<MermaidDiagram>,
    source: String,
    zoom: f32,
    pan: Point<Pixels>,
    dragging: bool,
    drag_start: Point<Pixels>,
    pan_start: Point<Pixels>,
    frame_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// Root application view inside `gpui_component::Root`.
pub struct GmtextApp {
    config_store: ConfigStore,
    config: AppConfig,
    tabs: Vec<TabEntry>,
    active_tab: Option<usize>,
    last_active_tab: Option<usize>,
    sidebar: Entity<Sidebar>,
    goto_modal: Entity<GotoLineModal>,
    settings_modal: Entity<SettingsModal>,
    command_palette: Entity<CommandPaletteModal>,
    encoding_picker_open: bool,
    language_picker_open: bool,
    language_filter_input: Entity<InputState>,
    loading_path: Option<PathBuf>,
    next_untitled_seq: usize,
    tab_context_menu: Option<(usize, Point<Pixels>)>,
    viewport_context_menu: Option<(Point<Pixels>, bool)>,
    header_menu_open: bool,
    dragging_tab: Option<gpui::EntityId>,
    bookmarks: SharedBookmarks,
    lightbox: Option<(PathBuf, String, Option<String>)>,
    mermaid_lightbox: Option<MermaidLightboxState>,
    last_window_title: String,
    focus_handle: FocusHandle,
    toast_message: Option<(String, bool, Instant)>,
    toast_generation: u64,
    session_store: SessionStore,
    hot_exit_task: Option<Task<()>>,
    pending_close: Option<PendingClose>,
    close_after_save: Option<PendingClose>,
    recent_entries: Vec<RecentFileEntry>,
    recent_generation: u64,
    tray: Option<TrayController>,
    single_instance: Option<SingleInstanceServer>,
    update_state: UpdateUiState,
    update_task: Option<Task<()>>,
    update_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    toast_opens_updates: bool,
    git_status: GitRepoStatus,
    git_refresh_in_flight: bool,
    git_refresh_queued: bool,
    git_diff_open_gen: u64,
    git_gutter_load_gen: u64,
    git_diff_disk_stamp: Option<(
        PathBuf,
        gmtext::git::GitDiffSection,
        Option<SystemTime>,
        u64,
    )>,
    git_poll_task: Option<Task<()>>,
    quitting: bool,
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
        single_instance: Option<SingleInstanceServer>,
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

        let session_store = SessionStore::new_default();
        let next_untitled_seq = session_store.load_manifest().next_untitled_seq.max(1);
        let locale = config.locale;
        let s_init = strings(locale);
        let sidebar = cx.new(|cx| Sidebar::new(locale, initial_folder.clone(), window, cx));
        let goto_modal = cx.new(|cx| GotoLineModal::new(locale, window, cx));
        let settings_modal = cx.new(|cx| {
            SettingsModal::new(
                config.clone(),
                config_store.path().to_path_buf(),
                window,
                cx,
            )
        });
        let command_palette = cx.new(|cx| {
            let mut p = CommandPaletteModal::new(locale, window, cx);
            p.set_root_folder(initial_folder.clone(), cx);
            p
        });
        let language_filter_input = cx
            .new(|cx| InputState::new(window, cx).placeholder(s_init.language_picker_placeholder));

        let sub_sidebar = cx.subscribe_in(&sidebar, window, Self::on_sidebar_event);
        let sub_goto = cx.subscribe_in(&goto_modal, window, Self::on_goto_event);
        let sub_settings = cx.subscribe_in(&settings_modal, window, Self::on_settings_event);
        let sub_palette = cx.subscribe_in(&command_palette, window, Self::on_palette_event);
        let sub_lang_filter = cx.subscribe_in(
            &language_filter_input,
            window,
            Self::on_language_filter_event,
        );
        let sub_activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                if this.settings_modal.read(cx).is_visible() {
                    this.settings_modal
                        .update(cx, |modal, cx| modal.refresh_integration_status(cx));
                }
                this.refresh_git_status(cx);
            }
        });

        let tray = match TrayController::new(locale) {
            Ok(t) => Some(t),
            Err(err) => {
                tracing::warn!("Failed to initialize system tray icon: {}", err);
                None
            }
        };

        let recent_entries = build_recent_entries_fast(&config);

        let mut app = Self {
            config_store,
            config,
            tabs: Vec::new(),
            active_tab: None,
            last_active_tab: None,
            sidebar,
            goto_modal,
            settings_modal,
            command_palette,
            encoding_picker_open: false,
            language_picker_open: false,
            language_filter_input,
            loading_path: None,
            next_untitled_seq,
            tab_context_menu: None,
            viewport_context_menu: None,
            header_menu_open: false,
            dragging_tab: None,
            bookmarks: BookmarkStore::for_config_dir().share(),
            lightbox: None,
            mermaid_lightbox: None,
            last_window_title: String::new(),
            focus_handle: cx.focus_handle(),
            toast_message: None,
            toast_generation: 0,
            session_store,
            hot_exit_task: None,
            pending_close: None,
            close_after_save: None,
            recent_entries,
            recent_generation: 0,
            tray,
            single_instance,
            update_state: UpdateUiState::Idle,
            update_task: None,
            update_cancel: None,
            toast_opens_updates: false,
            git_status: GitRepoStatus::NotInRepo,
            git_refresh_in_flight: false,
            git_refresh_queued: false,
            git_diff_open_gen: 0,
            git_gutter_load_gen: 0,
            git_diff_disk_stamp: None,
            git_poll_task: None,
            quitting: false,
            _subs: vec![
                sub_sidebar,
                sub_goto,
                sub_settings,
                sub_palette,
                sub_lang_filter,
                sub_activation,
            ],
        };

        // Ensure global shortcuts (`Ctrl+O`, `Ctrl+,`, ...) work immediately on launch.
        app.focus_handle.focus(window, cx);

        // Save window geometry and open tabs cleanly when the window is closed.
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
            let (hide_to_tray, blocked) = app_entity.update(cx, |this, cx| {
                this.config.window_state = Some(geom);
                if this.config.hot_exit {
                    this.persist_hot_exit_sync(cx);
                    this.persist_session_tabs(cx);
                } else {
                    this.persist_session_tabs(cx);
                    if this.any_dirty(cx) {
                        let tab_ids = this.all_tab_ids(cx);
                        this.pending_close = Some(PendingClose {
                            tab_ids,
                            quit_after: true,
                            saving_id: None,
                        });
                        cx.notify();
                        return (false, true);
                    }
                }
                let hide =
                    cfg!(target_os = "windows") && this.config.close_to_tray && !this.quitting;
                if !hide {
                    this.cancel_background_update_download();
                    this.tray = None;
                }
                (hide, false)
            });
            if blocked {
                return false;
            }
            if hide_to_tray {
                hide_window(window);
                return false;
            }
            true
        });

        app.start_external_file_watcher(cx);
        app.start_git_poller(cx);
        app.refresh_git_status(cx);
        app.start_tray_poller(window, cx);
        app.start_ipc_poller(window, cx);
        app.refresh_recent_entries(cx);
        cx.background_executor()
            .spawn(async {
                cleanup_old_binary();
            })
            .detach();
        app.start_auto_update_check(cx);

        for p in initial_paths {
            if p.is_file() {
                app.open_file_path(&p, window, cx);
            } else if p.is_dir() {
                app.open_folder_path(p, cx);
            }
        }

        let has_hot_exit =
            app.config.hot_exit && !app.session_store.load_manifest().tabs.is_empty();
        if !has_initial_files
            && app.config.restore_session
            && (has_hot_exit || !app.config.session_tabs.is_empty())
        {
            app.restore_saved_session(window, cx);
        }

        app
    }

    pub(super) fn persist_session_tabs(&mut self, cx: &App) {
        self.config.session_tabs = self
            .tabs
            .iter()
            .filter_map(|entry| entry.session())
            .map(|session| {
                let sess = session.read(cx);
                let view_mode = if sess.document().is_markdown() {
                    Some(match sess.view_mode() {
                        MarkdownViewMode::Source => DefaultMdMode::Source,
                        MarkdownViewMode::Preview => DefaultMdMode::Preview,
                        MarkdownViewMode::Split => DefaultMdMode::Split,
                    })
                } else {
                    None
                };
                SessionTabState {
                    path: sess.document().path().to_path_buf(),
                    active_line: sess.active_line(cx),
                    view_mode,
                }
            })
            .collect();
        self.config.session_active_tab = self.active_tab;
        self.save_config();
    }

    fn persist_window_and_session(&mut self, geom: WindowGeometry, cx: &App) {
        self.config.window_state = Some(geom);
        self.persist_session_tabs(cx);
    }

    pub(super) fn toggle_home_view(&mut self, cx: &mut Context<Self>) {
        if self.active_tab.is_some() {
            self.last_active_tab = self.active_tab;
            self.active_tab = None;
        } else if !self.tabs.is_empty() {
            self.active_tab = self
                .last_active_tab
                .filter(|&ix| ix < self.tabs.len())
                .or(Some(0));
        }
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.tab_context_menu = None;
        self.viewport_context_menu = None;
        self.sync_sidebar_toc(cx);
        cx.notify();
    }

    fn start_tray_poller(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tray) = &self.tray else {
            return;
        };
        let waiter = tray.waiter();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(cmds) = waiter.recv().await {
                let keep_going = this
                    .update_in(cx, |this, window, cx| {
                        if this.tray.is_none() {
                            return false;
                        }
                        for cmd in cmds {
                            match cmd {
                                TrayCommand::ShowWindow => {
                                    show_and_focus_window(window);
                                    cx.activate(true);
                                }
                                TrayCommand::OpenFile => {
                                    show_and_focus_window(window);
                                    cx.activate(true);
                                    this.open_file_dialog(window, cx);
                                }
                                TrayCommand::Quit => {
                                    if !this.config.hot_exit && this.any_dirty(cx) {
                                        let tab_ids = this.all_tab_ids(cx);
                                        this.pending_close = Some(PendingClose {
                                            tab_ids,
                                            quit_after: true,
                                            saving_id: None,
                                        });
                                        cx.notify();
                                        return true;
                                    }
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
                                    if this.config.hot_exit {
                                        this.persist_hot_exit_sync(cx);
                                    }
                                    this.persist_window_and_session(geom, cx);
                                    this.quitting = true;
                                    this.cancel_background_update_download();
                                    this.tray = None;
                                    cx.quit();
                                    return false;
                                }
                            }
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    fn start_ipc_poller(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = &self.single_instance else {
            return;
        };
        let waiter = server.waiter();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(requests) = waiter.recv().await {
                let keep_going = this
                    .update_in(cx, |this, window, cx| {
                        if this.single_instance.is_none() {
                            return false;
                        }
                        for request in requests {
                            if request.focus {
                                show_and_focus_window(window);
                                cx.activate(true);
                            }
                            for path in request.paths {
                                let path = gmtext::pathnorm::normalize_user_path(&path);
                                if path.is_dir() {
                                    this.open_folder_path(path, cx);
                                } else {
                                    this.open_file_path(&path, window, cx);
                                }
                            }
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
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

    fn refresh_recent_entries(&mut self, cx: &mut Context<Self>) {
        self.recent_generation = self.recent_generation.wrapping_add(1);
        let expected = self.recent_generation;
        self.recent_entries = build_recent_entries_fast(&self.config);
        if self.config.recent_files.is_empty() {
            return;
        }
        let paths = self.config.recent_files.clone();
        let opened_at = self.config.recent_opened_at.clone();
        cx.spawn(async move |this, cx| {
            let entries = cx
                .background_executor()
                .spawn(async move { build_recent_entries_with_metadata(&paths, &opened_at) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.recent_generation != expected {
                    return;
                }
                this.recent_entries = entries;
                cx.notify();
            });
        })
        .detach();
    }

    fn set_toast(&mut self, msg: impl Into<String>, is_error: bool, cx: &mut Context<Self>) {
        self.toast_generation = self.toast_generation.wrapping_add(1);
        let expected = self.toast_generation;
        self.toast_opens_updates = false;
        self.toast_message = Some((msg.into(), is_error, Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |this, cx| {
                if this.toast_generation == expected {
                    this.toast_message = None;
                    this.toast_opens_updates = false;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn set_update_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.set_toast(msg, false, cx);
        self.toast_opens_updates = true;
    }

    fn active_session(&self) -> Option<&Entity<TabSession>> {
        self.active_tab
            .and_then(|ix| self.tabs.get(ix))
            .and_then(|entry| entry.session())
    }

    fn active_diff(&self) -> Option<&Entity<DiffView>> {
        self.active_tab
            .and_then(|ix| self.tabs.get(ix))
            .and_then(|entry| entry.diff_view())
    }

    fn focus_active_tab(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = self.active_session().cloned() {
            session.update(cx, |s, cx| s.focus_editor(window, cx));
        } else if let Some(diff) = self.active_diff().cloned() {
            diff.update(cx, |d, cx| d.focus(window, cx));
        }
    }

    fn active_content(&self) -> Option<AnyElement> {
        self.active_tab
            .and_then(|ix| self.tabs.get(ix))
            .map(|entry| match &entry.content {
                TabContent::Document(session) => session.clone().into_any_element(),
                TabContent::Diff(view) => view.clone().into_any_element(),
            })
    }

    fn sync_sidebar_toc(&mut self, cx: &mut Context<Self>) {
        let active_git_key = self
            .active_diff()
            .and_then(|d| d.read(cx).git_target())
            .map(|gt| (gt.rel_path.clone(), gt.section));
        if let Some(session) = self.active_session() {
            let sess = session.read(cx);
            let doc = sess.document();
            let is_md = doc.is_markdown();
            let toc = sess.toc_items();
            let active_line = sess.active_line(cx);
            let physical_line = if sess.is_editable() && !sess.json_pretty_visible() {
                active_line
            } else {
                doc.physical_line(active_line)
            };
            let active_path = Some(doc.path().to_path_buf());
            let bookmark_items: Vec<SidebarBookmarkItem> = {
                let entries = self.bookmarks.borrow().entries(doc.path());
                entries
                    .into_iter()
                    .map(|entry| {
                        let preview = doc
                            .read_line(entry.line)
                            .map(|l| truncate_preview(l.text.trim(), 120))
                            .unwrap_or_default();
                        SidebarBookmarkItem {
                            line: entry.line,
                            preview,
                            note: entry.note,
                        }
                    })
                    .collect()
            };
            self.sidebar.update(cx, |sb, cx| {
                sb.set_toc(is_md, toc, cx);
                sb.set_active_source_line(physical_line, cx);
                sb.set_bookmarks(true, bookmark_items, cx);
                sb.set_active_file(active_path, cx);
                sb.set_active_git_diff(active_git_key, cx);
            });
            self.refresh_active_tab_git_gutter(cx);
        } else {
            self.sidebar.update(cx, |sb, cx| {
                sb.set_toc(false, Vec::new(), cx);
                sb.set_active_source_line(0, cx);
                sb.set_bookmarks(false, Vec::new(), cx);
                sb.set_active_file(None, cx);
                sb.set_active_git_diff(active_git_key, cx);
            });
        }
    }

    fn next_available_seq(&self, prefix: &str, cx: &App) -> usize {
        let titles: Vec<String> = self.tabs.iter().map(|entry| entry.title(cx)).collect();
        next_available_seq_from_titles(titles.iter().map(String::as_str), prefix)
    }

    pub(super) fn new_untitled_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = strings(self.config.locale);
        let sequence = self.next_available_seq(s.editor_untitled, cx);
        let title = format!("{} {}", s.editor_untitled, sequence);
        let prefs = ViewerPrefs::from_config(&self.config);
        let bookmarks = self.bookmarks.clone();
        let session =
            cx.new(|cx| TabSession::new_untitled(title, "", prefs, bookmarks, window, cx));
        session.update(cx, |session, cx| session.focus_editor(window, cx));
        let sub = cx.subscribe_in(&session, window, Self::on_tab_event);
        self.tabs.push(TabEntry::document(session, sub));
        self.active_tab = Some(self.tabs.len() - 1);
        if self.config.hot_exit {
            self.persist_hot_exit_async(cx);
        }
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.tab_context_menu = None;
        self.viewport_context_menu = None;
        self.sync_sidebar_toc(cx);
        cx.notify();
    }

    pub(super) fn open_save_as_dialog(
        &mut self,
        session: Entity<TabSession>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (is_untitled, file_name) = {
            let tab = session.read(cx);
            (tab.is_untitled(), tab.document().file_name().to_owned())
        };
        let directory = session
            .read(cx)
            .document()
            .path()
            .parent()
            .map(PathBuf::from)
            .or_else(|| self.config.recent_folder.clone())
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let suggested = (!is_untitled).then_some(file_name);
        let rx = cx.prompt_for_new_path(&directory, suggested.as_deref());
        cx.spawn_in(window, async move |this, cx| match rx.await {
            Ok(Ok(Some(path))) => {
                let _ = this.update_in(cx, |this, window, cx| {
                    let path = gmtext::pathnorm::normalize_user_path(&path);
                    session.update(cx, |session, cx| {
                        session.save_to_path(path.clone(), window, cx);
                    });
                    this.config.push_recent_file(path);
                    this.refresh_recent_entries(cx);
                    this.save_config();
                    cx.notify();
                });
            }
            _ => {
                let _ = this.update(cx, |this, cx| {
                    this.close_after_save = None;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn open_compare_with_saved(
        &mut self,
        session: Entity<TabSession>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let s = strings(self.config.locale);
        let (is_dirty, opened_text, current_text, path, file_name) = {
            let sess = session.read(cx);
            let Some(current_text) = sess.editor_text(cx) else {
                self.set_toast(s.editor_diff_error, true, cx);
                return;
            };
            (
                sess.is_dirty(),
                sess.opened_text(),
                current_text,
                sess.document().path().to_path_buf(),
                sess.document().file_name().to_owned(),
            )
        };
        let title = format!("{} - {}", s.editor_compare_saved, file_name);
        let prefs = DiffPrefs::from_config(&self.config);
        let target = session.downgrade();

        if !is_dirty
            && let Some(opened) = opened_text
            && opened.as_ref() != current_text
        {
            let view = cx.new(|cx| {
                let mut v = DiffView::new_compare_with_baseline(
                    target,
                    title,
                    s.editor_opened_version.to_owned(),
                    s.editor_saved.to_owned(),
                    opened.as_ref().to_owned(),
                    current_text,
                    CompareBaseline::SessionOpened,
                    prefs,
                    cx,
                );
                v.set_file_path(path.clone(), cx);
                v
            });
            view.update(cx, |v, cx| v.focus(window, cx));
            self.tabs.push(TabEntry::diff(view));
            self.active_tab = Some(self.tabs.len() - 1);
            self.encoding_picker_open = false;
            self.language_picker_open = false;
            self.tab_context_menu = None;
            self.viewport_context_menu = None;
            if self.config.hot_exit {
                self.persist_hot_exit_async(cx);
            }
            cx.notify();
            return;
        }

        let path_for_hl = path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let saved = if path.as_os_str().is_empty() {
                Some(String::new())
            } else {
                cx.background_executor()
                    .spawn(async move {
                        Document::open(&path).ok().and_then(|doc| {
                            doc.full_text_if_within(crate::engine::diff::MAX_DIFF_BYTES)
                        })
                    })
                    .await
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(saved) = saved else {
                    this.set_toast(strings(prefs.locale).editor_diff_error, true, cx);
                    return;
                };
                let view = cx.new(|cx| {
                    let mut v =
                        DiffView::new_compare(target, title, saved, current_text, prefs, cx);
                    v.set_file_path(path_for_hl, cx);
                    v
                });
                view.update(cx, |v, cx| v.focus(window, cx));
                this.tabs.push(TabEntry::diff(view));
                this.active_tab = Some(this.tabs.len() - 1);
                this.encoding_picker_open = false;
                this.language_picker_open = false;
                this.tab_context_menu = None;
                this.viewport_context_menu = None;
                if this.config.hot_exit {
                    this.persist_hot_exit_async(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn open_scratch_diff_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = strings(self.config.locale);
        let sequence = self.next_available_seq(s.editor_diff_new_tab, cx);
        let title = format!("{} {}", s.editor_diff_new_tab, sequence);
        let prefs = DiffPrefs::from_config(&self.config);
        let view = cx.new(|cx| DiffView::new_scratch(title, prefs, window, cx));
        view.update(cx, |v, cx| v.focus(window, cx));
        self.tabs.push(TabEntry::diff(view));
        self.active_tab = Some(self.tabs.len() - 1);
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.tab_context_menu = None;
        self.viewport_context_menu = None;
        if self.config.hot_exit {
            self.persist_hot_exit_async(cx);
        }
        cx.notify();
    }

    pub(super) fn open_compare_two_tabs(
        &mut self,
        left: Entity<TabSession>,
        right: Entity<TabSession>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let left_text = left.read(cx).editor_text(cx);
        let right_text = right.read(cx).editor_text(cx);
        let (Some(left_text), Some(right_text)) = (left_text, right_text) else {
            let s = strings(self.config.locale);
            self.set_toast(s.editor_diff_error, true, cx);
            return;
        };
        let left_label = left.read(cx).document().file_name().to_owned();
        let right_label = right.read(cx).document().file_name().to_owned();
        let title = format!(
            "{}: {} <> {}",
            strings(self.config.locale).editor_diff_two_files,
            left_label,
            right_label
        );
        self.open_two_sources_diff(
            title,
            left_label,
            right_label,
            left_text,
            right_text,
            window,
            cx,
        );
    }

    pub(super) fn open_clipboard_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            let s = strings(self.config.locale);
            self.set_toast(s.editor_diff_error, true, cx);
            return;
        };
        let Some(session) = self.active_session().cloned() else {
            let title = strings(self.config.locale)
                .editor_diff_compare_clipboard
                .to_owned();
            self.open_two_sources_diff(
                title,
                "Clipboard".to_owned(),
                "Current".to_owned(),
                text,
                String::new(),
                window,
                cx,
            );
            return;
        };
        let current = session.read(cx).editor_text(cx).unwrap_or_default();
        let title = format!(
            "{} - {}",
            strings(self.config.locale).editor_diff_compare_clipboard,
            session.read(cx).document().file_name()
        );
        self.open_two_sources_diff(
            title,
            "Clipboard".to_owned(),
            strings(self.config.locale)
                .editor_status_editable
                .to_owned(),
            text,
            current,
            window,
            cx,
        );
    }

    pub(super) fn open_two_file_diff_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(strings(self.config.locale).editor_diff_two_files.into()),
        });
        let locale = self.config.locale;
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            if paths.len() < 2 {
                return;
            }
            let left_path = paths[0].clone();
            let right_path = paths[1].clone();
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let left = Document::open(&left_path).ok().and_then(|doc| {
                        doc.full_text_if_within(crate::engine::diff::MAX_DIFF_BYTES)
                    });
                    let right = Document::open(&right_path).ok().and_then(|doc| {
                        doc.full_text_if_within(crate::engine::diff::MAX_DIFF_BYTES)
                    });
                    (left, right)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                let (Some(left), Some(right)) = loaded else {
                    this.set_toast(strings(locale).editor_diff_error, true, cx);
                    return;
                };
                let title = strings(locale).editor_diff_two_files.to_owned();
                this.open_two_sources_diff(
                    title,
                    paths[0].display().to_string(),
                    paths[1].display().to_string(),
                    left,
                    right,
                    window,
                    cx,
                );
            });
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn open_two_sources_diff(
        &mut self,
        title: String,
        left_label: String,
        right_label: String,
        left_text: String,
        right_text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prefs = DiffPrefs::from_config(&self.config);
        let view = cx.new(|cx| {
            DiffView::new_two_sources(
                title,
                left_label,
                right_label,
                left_text,
                right_text,
                prefs,
                cx,
            )
        });
        view.update(cx, |v, cx| v.focus(window, cx));
        self.tabs.push(TabEntry::diff(view));
        self.active_tab = Some(self.tabs.len() - 1);
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.tab_context_menu = None;
        self.viewport_context_menu = None;
        if self.config.hot_exit {
            self.persist_hot_exit_async(cx);
        }
        cx.notify();
    }

    fn restore_saved_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let manifest = self.session_store.load_manifest();
        if !manifest.tabs.is_empty() {
            self.restore_hot_exit_session(manifest, window, cx);
            return;
        }
        self.restore_legacy_session(window, cx);
    }

    fn restore_legacy_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saved = self.config.session_tabs.clone();
        if saved.is_empty() {
            return;
        }
        let target_active = self.config.session_active_tab;
        cx.spawn_in(window, async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let mut out = Vec::new();
                    for item in saved {
                        if item.path.is_file()
                            && let Ok(doc) = Document::open(&item.path)
                        {
                            let stamp = crate::ui::document::tab_session::read_file_stamp(
                                doc.path(),
                                doc.file_size(),
                            );
                            let highlighter = Arc::new(ViewportHighlighter::for_document(&doc));
                            out.push((doc, highlighter, stamp, item));
                        }
                    }
                    out
                })
                .await;

            let _ = this.update_in(cx, |this, window, cx| {
                if !this.tabs.is_empty() {
                    return;
                }
                let prefs = ViewerPrefs::from_config(&this.config);
                for (doc, highlighter, stamp, item) in loaded {
                    let session = cx.new(|cx| {
                        TabSession::new(
                            doc,
                            highlighter,
                            stamp,
                            prefs,
                            this.bookmarks.clone(),
                            window,
                            cx,
                        )
                    });
                    let mode = item.view_mode.map(|m| match m {
                        DefaultMdMode::Source => MarkdownViewMode::Source,
                        DefaultMdMode::Preview => MarkdownViewMode::Preview,
                        DefaultMdMode::Split => MarkdownViewMode::Split,
                    });
                    session.update(cx, |sess, cx| {
                        sess.restore_position(item.active_line, mode, window, cx);
                    });
                    let sub = cx.subscribe_in(&session, window, Self::on_tab_event);
                    this.tabs.push(TabEntry::document(session, sub));
                }
                if !this.tabs.is_empty() {
                    let ix = target_active
                        .unwrap_or(0)
                        .min(this.tabs.len().saturating_sub(1));
                    this.active_tab = Some(ix);
                    this.sync_sidebar_toc(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

fn build_recent_entries_fast(config: &AppConfig) -> Vec<RecentFileEntry> {
    config
        .recent_files
        .iter()
        .map(|path| {
            let key = path.to_string_lossy();
            let opened_ts = config.recent_opened_at.get(key.as_ref()).copied();
            RecentFileEntry {
                path: path.clone(),
                size_bytes: None,
                timestamp_secs: opened_ts,
                metadata_loaded: false,
            }
        })
        .collect()
}

fn build_recent_entries_with_metadata(
    paths: &[PathBuf],
    opened_at: &std::collections::HashMap<String, u64>,
) -> Vec<RecentFileEntry> {
    paths
        .iter()
        .map(|path| {
            let key = path.to_string_lossy();
            let opened_ts = opened_at.get(key.as_ref()).copied();
            match fs::metadata(path) {
                Ok(meta) if meta.is_file() => {
                    let mtime_ts = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs());
                    RecentFileEntry {
                        path: path.clone(),
                        size_bytes: Some(meta.len()),
                        timestamp_secs: opened_ts.or(mtime_ts),
                        metadata_loaded: true,
                    }
                }
                _ => RecentFileEntry {
                    path: path.clone(),
                    size_bytes: None,
                    timestamp_secs: opened_ts,
                    metadata_loaded: true,
                },
            }
        })
        .collect()
}

fn truncate_preview(text: &str, max_chars: usize) -> String {
    let mut iter = text.char_indices();
    if let Some((idx, _)) = iter.nth(max_chars) {
        format!("{}…", &text[..idx])
    } else {
        text.to_string()
    }
}

fn next_available_seq_from_titles<'a>(
    titles: impl IntoIterator<Item = &'a str>,
    prefix: &str,
) -> usize {
    let mut used = std::collections::HashSet::new();
    for title in titles {
        if let Some(rest) = title.strip_prefix(prefix)
            && let Some(num_str) = rest.strip_prefix(' ')
            && let Ok(n) = num_str.trim().parse::<usize>()
            && n >= 1
        {
            used.insert(n);
        }
    }
    (1..).find(|n| !used.contains(n)).unwrap_or(1)
}

#[cfg(test)]
mod seq_tests {
    use super::next_available_seq_from_titles;

    #[test]
    fn next_available_seq_reuses_closed_numbers() {
        assert_eq!(next_available_seq_from_titles([], "新建 Diff 标签"), 1);
        assert_eq!(
            next_available_seq_from_titles(["新建 Diff 标签 1", "foo.txt"], "新建 Diff 标签"),
            2
        );
        // Closing tab 1 lets the next tab reuse 1 instead of climbing monotonically.
        assert_eq!(
            next_available_seq_from_titles(
                ["新建 Diff 标签 2", "新建 Diff 标签 3"],
                "新建 Diff 标签"
            ),
            1
        );
        assert_eq!(
            next_available_seq_from_titles(
                ["新建 Diff 标签 1", "新建 Diff 标签 3"],
                "新建 Diff 标签"
            ),
            2
        );
    }
}

mod actions;
mod git;
mod header;
mod hot_exit;
mod lightbox;
mod overlays;
mod render;
mod status_bar;
mod tabs;
mod updater;
