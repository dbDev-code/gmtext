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
    App, AppContext as _, Bounds, ClipboardItem, Context, CursorStyle, Entity, ExternalPaths,
    FocusHandle, Focusable, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, PathPromptOptions, Pixels, Point, Render,
    ScrollEvent, SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
    WindowBounds, WindowControlArea, div, img, point, prelude::FluentBuilder as _, px, relative,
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
    SessionTabState, ThemePreference, WindowGeometry,
};
use crate::engine::{Document, TextEncoding, ViewportHighlighter};
use crate::i18n::strings;
use crate::markdown::{MarkdownViewMode, MermaidDiagram};
use crate::ui::command_palette::{CommandPaletteModal, PaletteCommand, PaletteEvent};
use crate::ui::file_icons::file_icon_and_color;
use crate::ui::goto_line::{GotoLineEvent, GotoLineModal};
use crate::ui::mermaid_view::render_mermaid_canvas;
use crate::ui::settings_modal::{SettingsEvent, SettingsModal};
use crate::ui::sidebar::{Sidebar, SidebarEvent};
use crate::ui::tab_session::{TabSession, TabSessionEvent, ViewerPrefs};
use crate::ui::theme_palette::apply_theme;
use crate::ui::tray::{TrayCommand, TrayController, hide_window, show_and_focus_window};
use crate::ui::welcome::{RecentFileEntry, WelcomeProps, format_file_size, render_welcome};
use gmtext::single_instance::SingleInstanceServer;

const HEADER_HEIGHT: f32 = 38.0;

struct TabEntry {
    session: Entity<TabSession>,
    _sub: gpui::Subscription,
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
    sidebar: Entity<Sidebar>,
    goto_modal: Entity<GotoLineModal>,
    settings_modal: Entity<SettingsModal>,
    command_palette: Entity<CommandPaletteModal>,
    encoding_picker_open: bool,
    language_picker_open: bool,
    language_filter_input: Entity<InputState>,
    loading_path: Option<PathBuf>,
    tab_context_menu: Option<(usize, Point<Pixels>)>,
    viewport_context_menu: Option<(Point<Pixels>, bool)>,
    header_menu_open: bool,
    bookmarks: SharedBookmarks,
    lightbox: Option<(PathBuf, String, Option<String>)>,
    mermaid_lightbox: Option<MermaidLightboxState>,
    last_window_title: String,
    focus_handle: FocusHandle,
    toast_message: Option<(String, bool, Instant)>,
    toast_generation: u64,
    recent_entries: Vec<RecentFileEntry>,
    tray: Option<TrayController>,
    single_instance: Option<SingleInstanceServer>,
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

        let locale = config.locale;
        let s_init = strings(locale);
        let sidebar = cx.new(|cx| Sidebar::new(locale, initial_folder.clone(), cx));
        let goto_modal = cx.new(|cx| GotoLineModal::new(locale, window, cx));
        let settings_modal =
            cx.new(|cx| SettingsModal::new(config.clone(), config_store.path().to_path_buf(), cx));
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
            if window.is_window_active() && this.settings_modal.read(cx).is_visible() {
                this.settings_modal
                    .update(cx, |modal, cx| modal.refresh_integration_status(cx));
            }
        });

        let tray = match TrayController::new(locale) {
            Ok(t) => Some(t),
            Err(err) => {
                tracing::warn!("Failed to initialize system tray icon: {}", err);
                None
            }
        };

        let recent_entries = build_recent_entries(&config);

        let mut app = Self {
            config_store,
            config,
            tabs: Vec::new(),
            active_tab: None,
            sidebar,
            goto_modal,
            settings_modal,
            command_palette,
            encoding_picker_open: false,
            language_picker_open: false,
            language_filter_input,
            loading_path: None,
            tab_context_menu: None,
            viewport_context_menu: None,
            header_menu_open: false,
            bookmarks: BookmarkStore::for_config_dir().share(),
            lightbox: None,
            mermaid_lightbox: None,
            last_window_title: String::new(),
            focus_handle: cx.focus_handle(),
            toast_message: None,
            toast_generation: 0,
            recent_entries,
            tray,
            single_instance,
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
            let hide_to_tray = app_entity.update(cx, |this, cx| {
                this.persist_window_and_session(geom, cx);
                if cfg!(target_os = "windows") && this.config.close_to_tray && !this.quitting {
                    true
                } else {
                    this.tray = None;
                    false
                }
            });
            if hide_to_tray {
                hide_window(window);
                return false;
            }
            true
        });

        app.start_external_file_watcher(cx);
        app.start_tray_poller(window, cx);
        app.start_ipc_poller(window, cx);

        for p in initial_paths {
            if p.is_file() {
                app.open_file_path(&p, window, cx);
            } else if p.is_dir() {
                app.open_folder_path(p, cx);
            }
        }

        if !has_initial_files && app.config.restore_session && !app.config.session_tabs.is_empty() {
            app.restore_saved_session(window, cx);
        }

        app
    }

    fn persist_window_and_session(&mut self, geom: WindowGeometry, cx: &App) {
        self.config.window_state = Some(geom);
        self.config.session_tabs = self
            .tabs
            .iter()
            .map(|entry| {
                let sess = entry.session.read(cx);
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

    fn start_tray_poller(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tray.is_none() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                let keep_going = this
                    .update_in(cx, |this, window, cx| {
                        let Some(tray) = &this.tray else {
                            return false;
                        };
                        let cmds = tray.drain_commands();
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
                                    this.persist_window_and_session(geom, cx);
                                    this.quitting = true;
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
        if self.single_instance.is_none() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                let keep_going = this
                    .update_in(cx, |this, window, cx| {
                        let requests = match &this.single_instance {
                            Some(server) => server.drain_requests(),
                            None => return false,
                        };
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

    fn refresh_recent_entries(&mut self) {
        self.recent_entries = build_recent_entries(&self.config);
    }

    fn set_toast(&mut self, msg: impl Into<String>, is_error: bool, cx: &mut Context<Self>) {
        self.toast_generation = self.toast_generation.wrapping_add(1);
        let expected = self.toast_generation;
        self.toast_message = Some((msg.into(), is_error, Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |this, cx| {
                if this.toast_generation == expected {
                    this.toast_message = None;
                    cx.notify();
                }
            });
        })
        .detach();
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
            load_remote_images: self.config.load_remote_images,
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
            let active_path = Some(sess.document().path().to_path_buf());
            self.sidebar.update(cx, |sb, cx| {
                sb.set_toc(is_md, toc, cx);
                sb.set_active_file(active_path, cx);
            });
        } else {
            self.sidebar.update(cx, |sb, cx| {
                sb.set_toc(false, Vec::new(), cx);
                sb.set_active_file(None, cx);
            });
        }
    }

    fn restore_saved_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saved: Vec<SessionTabState> = self
            .config
            .session_tabs
            .iter()
            .filter(|t| t.path.is_file())
            .cloned()
            .collect();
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
                        if let Ok(doc) = Document::open(&item.path) {
                            out.push((doc, item));
                        }
                    }
                    out
                })
                .await;

            let _ = this.update_in(cx, |this, window, cx| {
                if !this.tabs.is_empty() {
                    return;
                }
                let prefs = this.current_viewer_prefs();
                for (doc, item) in loaded {
                    let session = cx
                        .new(|cx| TabSession::new(doc, prefs, this.bookmarks.clone(), window, cx));
                    let mode = item.view_mode.map(|m| match m {
                        DefaultMdMode::Source => MarkdownViewMode::Source,
                        DefaultMdMode::Preview => MarkdownViewMode::Preview,
                        DefaultMdMode::Split => MarkdownViewMode::Split,
                    });
                    session.update(cx, |sess, cx| {
                        sess.restore_position(item.active_line, mode, window, cx);
                    });
                    let sub = cx.subscribe_in(&session, window, Self::on_tab_event);
                    this.tabs.push(TabEntry { session, _sub: sub });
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
            self.language_picker_open = false;
            self.tab_context_menu = None;
            self.viewport_context_menu = None;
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
                    this.language_picker_open = false;
                    this.tab_context_menu = None;
                    this.viewport_context_menu = None;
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
                        let session = cx.new(|cx| {
                            TabSession::new(doc, prefs, this.bookmarks.clone(), window, cx)
                        });
                        if let Some(fragment) = fragment_bg.clone() {
                            session.update(cx, |sess, cx| sess.reveal_anchor(&fragment, cx));
                        }
                        let sub = cx.subscribe_in(&session, window, Self::on_tab_event);
                        this.tabs.push(TabEntry { session, _sub: sub });
                        this.active_tab = Some(this.tabs.len() - 1);
                        this.encoding_picker_open = false;
                        this.language_picker_open = false;
                        this.tab_context_menu = None;
                        this.viewport_context_menu = None;

                        this.config.push_recent_file(target);
                        this.refresh_recent_entries();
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
        self.command_palette
            .update(cx, |cp, cx| cp.set_root_folder(Some(folder.clone()), cx));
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
        self.language_picker_open = false;
        self.tab_context_menu = None;
        self.viewport_context_menu = None;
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
        self.language_picker_open = false;
        self.tab_context_menu = None;
        self.viewport_context_menu = None;
        self.sync_sidebar_toc(cx);
        cx.notify();
    }

    fn close_all_tabs(&mut self, cx: &mut Context<Self>) {
        self.tabs.clear();
        self.active_tab = None;
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.tab_context_menu = None;
        self.viewport_context_menu = None;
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
        self.command_palette
            .update(cx, |cp, cx| cp.set_locale(prefs.locale, window, cx));
        let lang_ph = strings(prefs.locale).language_picker_placeholder;
        self.language_filter_input
            .update(cx, |inp, cx| inp.set_placeholder(lang_ph, window, cx));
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
        self.language_picker_open = false;
        self.viewport_context_menu = None;
        self.tab_context_menu = None;
        self.settings_modal
            .update(cx, |sm, cx| sm.open(self.config.clone(), cx));
        cx.notify();
    }

    fn open_palette(&mut self, command_mode: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.viewport_context_menu = None;
        self.tab_context_menu = None;
        let open_tabs: Vec<PathBuf> = self
            .tabs
            .iter()
            .map(|t| t.session.read(cx).document().path().to_path_buf())
            .collect();
        let recent = self.config.recent_files.clone();
        let folder = self.config.recent_folder.clone();
        let has_active = self.active_tab.is_some();
        self.command_palette.update(cx, |cp, cx| {
            cp.open(
                command_mode,
                has_active,
                open_tabs,
                recent,
                folder,
                window,
                cx,
            );
        });
        cx.notify();
    }

    fn open_language_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab.is_none() {
            return;
        }
        self.encoding_picker_open = false;
        self.viewport_context_menu = None;
        self.tab_context_menu = None;
        self.language_picker_open = true;
        self.language_filter_input.update(cx, |inp, cx| {
            inp.set_value("", window, cx);
        });
        let fh = self.language_filter_input.read(cx).focus_handle(cx);
        fh.focus(window, cx);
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
                self.config = (**new_cfg).clone();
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
                self.refresh_recent_entries();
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
            TabSessionEvent::ReloadFailed(err) => {
                let prefix = strings(self.config.locale).err_open_failed;
                self.set_toast(format!("{prefix}: {err}"), true, cx);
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
            TabSessionEvent::OpenImageLightbox {
                path,
                title,
                external_url,
            } => {
                self.lightbox = Some((path.clone(), title.clone(), external_url.clone()));
                cx.notify();
            }
            TabSessionEvent::OpenMermaidLightbox { diagram, source } => {
                let vp = window.viewport_size();
                let modal_w = (f32::from(vp.width) * 0.90).max(400.0);
                let modal_h = (f32::from(vp.height) * 0.78).max(300.0);
                let (dw, dh) = diagram.size();
                let fit = ((modal_w - 56.0) / dw.max(1.0))
                    .min((modal_h - 56.0) / dh.max(1.0))
                    .clamp(0.35, 1.15);
                let pan_x = (modal_w - dw * fit) * 0.5;
                let pan_y = (modal_h - dh * fit) * 0.5;
                self.mermaid_lightbox = Some(MermaidLightboxState {
                    diagram: Arc::clone(diagram),
                    source: source.clone(),
                    zoom: fit,
                    pan: point(px(pan_x), px(pan_y)),
                    dragging: false,
                    drag_start: Point::default(),
                    pan_start: Point::default(),
                    frame_bounds: Rc::new(Cell::new(None)),
                });
                cx.notify();
            }
            TabSessionEvent::ContextMenu {
                position,
                has_selection,
            } => {
                self.tab_context_menu = None;
                self.encoding_picker_open = false;
                self.language_picker_open = false;
                self.viewport_context_menu = Some((*position, *has_selection));
                cx.notify();
            }
        }
    }

    fn on_palette_event(
        &mut self,
        _palette: &Entity<CommandPaletteModal>,
        ev: &PaletteEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            PaletteEvent::OpenFile(path) => {
                self.open_file_path(path, window, cx);
            }
            PaletteEvent::RunCommand(cmd) => match cmd {
                PaletteCommand::OpenFile => self.open_file_dialog(window, cx),
                PaletteCommand::OpenFolder => self.open_folder_dialog(window, cx),
                PaletteCommand::ToggleSidebar => {
                    self.act_toggle_sidebar(&ToggleSidebar, window, cx);
                }
                PaletteCommand::ToggleWordWrap => {
                    self.act_toggle_wrap(&ToggleWordWrap, window, cx);
                }
                PaletteCommand::ToggleLineNumbers => {
                    self.act_toggle_line_numbers(&ToggleLineNumbers, window, cx);
                }
                PaletteCommand::ModeSource => self.set_active_mode(MarkdownViewMode::Source, cx),
                PaletteCommand::ModePreview => self.set_active_mode(MarkdownViewMode::Preview, cx),
                PaletteCommand::ModeSplit => self.set_active_mode(MarkdownViewMode::Split, cx),
                PaletteCommand::ToggleBookmark => {
                    self.act_toggle_bookmark(&ToggleBookmark, window, cx)
                }
                PaletteCommand::CycleTheme => self.act_cycle_theme(&CycleTheme, window, cx),
                PaletteCommand::CycleLocale => self.act_cycle_locale(&CycleLocale, window, cx),
                PaletteCommand::ReloadFile => self.act_reload(&ReloadFile, window, cx),
                PaletteCommand::ToggleTail => {
                    if let Some(tab) = self.active_session().cloned() {
                        tab.update(cx, |sess, cx| sess.toggle_auto_reload(cx));
                    }
                }
                PaletteCommand::OpenGotoLine => {
                    self.act_goto_line(&OpenGotoLine, window, cx);
                }
                PaletteCommand::OpenSettings => self.open_settings(cx),
                PaletteCommand::OpenLanguagePicker => self.open_language_picker(window, cx),
                PaletteCommand::OpenEncodingPicker => {
                    if self.active_tab.is_some() {
                        self.language_picker_open = false;
                        self.encoding_picker_open = true;
                        cx.notify();
                    }
                }
                PaletteCommand::ZoomIn => self.act_zoom_in(&ZoomIn, window, cx),
                PaletteCommand::ZoomOut => self.act_zoom_out(&ZoomOut, window, cx),
                PaletteCommand::ZoomReset => self.act_zoom_reset(&ZoomReset, window, cx),
                PaletteCommand::CloseTab => self.act_close_tab(&CloseTab, window, cx),
                PaletteCommand::CloseAllTabs => self.close_all_tabs(cx),
            },
            PaletteEvent::Closed => {
                cx.notify();
            }
        }
    }

    fn on_language_filter_event(
        &mut self,
        _state: &Entity<InputState>,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.language_picker_open {
            return;
        }
        match event {
            InputEvent::Change => {
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let needle = self
                    .language_filter_input
                    .read(cx)
                    .value()
                    .trim()
                    .to_ascii_lowercase();
                if let Some(first_lang) = ViewportHighlighter::available_languages()
                    .iter()
                    .find(|lang| needle.is_empty() || lang.to_ascii_lowercase().contains(&needle))
                    .map(String::as_str)
                    && let Some(tab) = self.active_session().cloned()
                {
                    tab.update(cx, |sess, cx| sess.set_language(first_lang, cx));
                }
                self.language_picker_open = false;
                cx.notify();
            }
            _ => {}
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

    fn act_open_quick_open(
        &mut self,
        _: &OpenQuickOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_palette(false, window, cx);
    }

    fn act_open_command_palette(
        &mut self,
        _: &OpenCommandPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_palette(true, window, cx);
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
            self.language_picker_open = false;
            self.tab_context_menu = None;
            self.viewport_context_menu = None;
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
            self.language_picker_open = false;
            self.tab_context_menu = None;
            self.viewport_context_menu = None;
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
        if self.mermaid_lightbox.take().is_some() {
            cx.notify();
            return;
        }
        if self.lightbox.take().is_some() {
            cx.notify();
            return;
        }
        if self.viewport_context_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.header_menu_open {
            self.header_menu_open = false;
            cx.notify();
            return;
        }
        if self.tab_context_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.command_palette.read(cx).is_visible() {
            self.command_palette.update(cx, |cp, cx| cp.close(cx));
            return;
        }
        if self.settings_modal.read(cx).is_visible() {
            self.settings_modal.update(cx, |sm, cx| sm.close(cx));
            return;
        }
        if self.language_picker_open {
            self.language_picker_open = false;
            cx.notify();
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

    fn set_active_table_mode(&mut self, table: bool, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.set_table_visible(table, cx));
        }
        cx.notify();
    }

    fn act_toggle_bookmark(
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

    fn act_next_bookmark(&mut self, _: &NextBookmark, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.next_bookmark(window, cx));
        }
    }

    fn act_prev_bookmark(&mut self, _: &PrevBookmark, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_session().cloned() {
            tab.update(cx, |sess, cx| sess.prev_bookmark(window, cx));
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

    fn set_theme_mode(
        &mut self,
        mode: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.config.theme_mode == mode {
            return;
        }
        self.config.theme_mode = mode;
        apply_theme(
            mode,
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

    /// Unified 38px header bar hosting brand/tabs, view mode switcher, utility actions,
    /// drag spacers (`WindowControlArea::Drag`), and native window controls.
    fn render_header_bar(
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

fn build_recent_entries(config: &AppConfig) -> Vec<RecentFileEntry> {
    config
        .recent_files
        .iter()
        .map(|path| {
            let key = path.to_string_lossy();
            let opened_ts = config.recent_opened_at.get(key.as_ref()).copied();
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
                    }
                }
                _ => RecentFileEntry {
                    path: path.clone(),
                    size_bytes: None,
                    timestamp_secs: opened_ts,
                },
            }
        })
        .collect()
}

fn format_bytes(bytes: u64) -> String {
    format_file_size(bytes)
}

fn lightbox_frame_dims(state: &MermaidLightboxState, window: &Window) -> (f32, f32) {
    match state.frame_bounds.get() {
        Some(b) if f32::from(b.size.width) > 100.0 && f32::from(b.size.height) > 100.0 => {
            (f32::from(b.size.width), f32::from(b.size.height))
        }
        _ => {
            let vp = window.viewport_size();
            (
                (f32::from(vp.width) * 0.90).max(400.0),
                (f32::from(vp.height) * 0.78).max(300.0),
            )
        }
    }
}

fn zoom_lightbox_around_center(state: &mut MermaidLightboxState, new_zoom: f32) {
    let old_zoom = state.zoom;
    if (new_zoom - old_zoom).abs() <= 0.001 {
        return;
    }
    let ratio = new_zoom / old_zoom;
    let (cx, cy) = match state.frame_bounds.get() {
        Some(b) => (
            f32::from(b.size.width) * 0.5,
            f32::from(b.size.height) * 0.5,
        ),
        None => (450.0, 280.0),
    };
    let nx = cx - (cx - f32::from(state.pan.x)) * ratio;
    let ny = cy - (cy - f32::from(state.pan.y)) * ratio;
    state.zoom = new_zoom;
    state.pan = point(px(nx), px(ny));
}

fn center_lightbox_at_zoom(state: &mut MermaidLightboxState, zoom: f32, window: &Window) {
    let (bw, bh) = lightbox_frame_dims(state, window);
    let (dw, dh) = state.diagram.size();
    state.zoom = zoom;
    state.pan = point(px((bw - dw * zoom) * 0.5), px((bh - dh * zoom) * 0.5));
}
