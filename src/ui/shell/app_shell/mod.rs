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
use crate::ui::common::file_icons::file_icon_and_color;
use crate::ui::common::theme_palette::apply_theme;
use crate::ui::document::mermaid_view::render_mermaid_canvas;
use crate::ui::document::tab_session::{TabSession, TabSessionEvent, ViewerPrefs};
use crate::ui::settings_modal::{SettingsEvent, SettingsModal};
use crate::ui::shell::command_palette::{CommandPaletteModal, PaletteCommand, PaletteEvent};
use crate::ui::shell::goto_line::{GotoLineEvent, GotoLineModal};
use crate::ui::shell::sidebar::{Sidebar, SidebarEvent};
use crate::ui::shell::tray::{TrayCommand, TrayController, hide_window, show_and_focus_window};
use crate::ui::shell::welcome::{RecentFileEntry, WelcomeProps, format_file_size, render_welcome};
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
                let prefs = ViewerPrefs::from_config(&this.config);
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

mod actions;
mod render;
mod tabs;
