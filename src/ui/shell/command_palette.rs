//! Quick Open (`Ctrl+P`) & Command Palette (`Ctrl+Shift+P` / `F1`).
//!
//! - Typing normally searches open tabs, recent files, and workspace folder files.
//! - Starting with `>` (or opening via `Ctrl+Shift+P`) searches application commands.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, Render, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled, UniformListScrollHandle, Window, div,
    prelude::FluentBuilder as _, px, uniform_list,
};
use gpui_component::ActiveTheme as _;
use gpui_component::FocusableExt as _;
use gpui_component::Icon;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_kit_assets::IconName as LucideIcon;

use crate::config::UiStyle;
use crate::i18n::{Locale, Strings, strings};
use crate::ui::common::file_icons::file_icon_and_color;
use crate::ui::styles::{UiStyleSpec, active_style_spec, modal_shadows};

const MAX_WORKSPACE_FILES: usize = 4000;
const MAX_RESULTS: usize = 12;

/// Commands executable from the Command Palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteCommand {
    OpenFile,
    OpenFolder,
    ToggleSidebar,
    ToggleWordWrap,
    ToggleLineNumbers,
    ModeSource,
    ModePreview,
    ModeSplit,
    ToggleBookmark,
    CycleTheme,
    SetUiStyle(UiStyle),
    CycleLocale,
    ReloadFile,
    ToggleTail,
    OpenGotoLine,
    OpenSettings,
    ShowGitChanges,
    RefreshGitStatus,
    CheckForUpdates,
    OpenLanguagePicker,
    OpenEncodingPicker,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    CloseTab,
    CloseAllTabs,
    NewTab,
    SaveFile,
    SaveFileAs,
    ToggleReplace,
    CompareWithSaved,
    NewDiffTab,
    CompareClipboard,
    CompareTwoFiles,
}

/// Events emitted by [`CommandPaletteModal`] to [`super::app_shell::GmtextApp`].
#[derive(Debug, Clone)]
pub enum PaletteEvent {
    OpenFile(PathBuf),
    RunCommand(PaletteCommand),
    Closed,
}

impl gpui::EventEmitter<PaletteEvent> for CommandPaletteModal {}

#[derive(Debug, Clone)]
enum PaletteEntry {
    File {
        path: PathBuf,
        display_name: String,
        subtitle: String,
    },
    Command {
        cmd: PaletteCommand,
        label: String,
        shortcut: &'static str,
        icon: LucideIcon,
    },
}

/// Centered Quick Open & Command Palette overlay.
pub struct CommandPaletteModal {
    input_state: Entity<InputState>,
    visible: bool,
    locale: Locale,
    has_active_doc: bool,
    root_folder: Option<PathBuf>,
    scanned_folder: Option<PathBuf>,
    folder_files: Vec<PathBuf>,
    known_files: Vec<PathBuf>,
    known_files_version: u64,
    selected_ix: usize,
    scan_generation: u64,
    cache_key: Option<(String, u64, u64, bool, Locale)>,
    cached_entries: Rc<Vec<PaletteEntry>>,
    list_scroll: UniformListScrollHandle,
    _sub: gpui::Subscription,
}

impl Focusable for CommandPaletteModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input_state.read(cx).focus_handle(cx)
    }
}

impl CommandPaletteModal {
    pub fn new(locale: Locale, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let s = strings(locale);
        let input_state =
            cx.new(|cx| InputState::new(window, cx).placeholder(s.palette_files_placeholder));
        let sub = cx.subscribe_in(&input_state, window, Self::on_input_event);

        Self {
            input_state,
            visible: false,
            locale,
            has_active_doc: false,
            root_folder: None,
            scanned_folder: None,
            folder_files: Vec::new(),
            known_files: Vec::new(),
            known_files_version: 0,
            selected_ix: 0,
            scan_generation: 0,
            cache_key: None,
            cached_entries: Rc::new(Vec::new()),
            list_scroll: UniformListScrollHandle::new(),
            _sub: sub,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn set_locale(&mut self, locale: Locale, window: &mut Window, cx: &mut Context<Self>) {
        self.locale = locale;
        let placeholder = strings(locale).palette_files_placeholder;
        self.input_state.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx);
        });
        cx.notify();
    }

    pub fn set_root_folder(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.root_folder != folder {
            self.root_folder = folder;
            self.scanned_folder = None;
            self.folder_files.clear();
            self.cache_key = None;
            cx.notify();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open(
        &mut self,
        command_mode: bool,
        has_active_doc: bool,
        open_tabs: Vec<PathBuf>,
        recent_files: Vec<PathBuf>,
        root_folder: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.has_active_doc = has_active_doc;
        if self.root_folder != root_folder {
            self.root_folder = root_folder.clone();
            self.scanned_folder = None;
            self.folder_files.clear();
        }

        let mut seen = HashSet::new();
        let mut combined = Vec::new();
        for p in open_tabs.into_iter().chain(recent_files) {
            if seen.insert(p.clone()) {
                combined.push(p);
            }
        }
        self.known_files = combined;
        self.known_files_version = self.known_files_version.wrapping_add(1);
        self.cache_key = None;

        if let Some(folder) = root_folder
            && self.scanned_folder.as_ref() != Some(&folder)
        {
            self.scan_generation = self.scan_generation.wrapping_add(1);
            let expected = self.scan_generation;
            let dir_bg = folder.clone();
            cx.spawn(async move |this, cx| {
                let files = cx
                    .background_executor()
                    .spawn(async move {
                        if dir_bg.is_dir() {
                            collect_workspace_files(&dir_bg, MAX_WORKSPACE_FILES)
                        } else {
                            Vec::new()
                        }
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this.scan_generation != expected {
                        return;
                    }
                    this.scanned_folder = Some(folder);
                    this.folder_files = files;
                    this.cache_key = None;
                    this.selected_ix = 0;
                    cx.notify();
                });
            })
            .detach();
        }

        self.visible = true;
        self.selected_ix = 0;
        self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
        let initial_value = if command_mode { ">" } else { "" };
        self.input_state.update(cx, |state, cx| {
            state.set_value(initial_value, window, cx);
        });
        let fh = self.input_state.read(cx).focus_handle(cx);
        fh.focus(window, cx);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.visible {
            self.visible = false;
            cx.emit(PaletteEvent::Closed);
            cx.notify();
        }
    }

    fn on_input_event(
        &mut self,
        _state: &Entity<InputState>,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.selected_ix = 0;
                self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                self.activate_selected(cx);
            }
            _ => {}
        }
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let count = self.filtered_entries(cx).len();
        if count == 0 {
            return;
        }
        match ev.keystroke.key.as_str() {
            "up" => {
                self.selected_ix = if self.selected_ix == 0 {
                    count - 1
                } else {
                    self.selected_ix - 1
                };
                self.list_scroll
                    .scroll_to_item(self.selected_ix, ScrollStrategy::Nearest);
                cx.stop_propagation();
                cx.notify();
            }
            "down" => {
                self.selected_ix = (self.selected_ix + 1) % count;
                self.list_scroll
                    .scroll_to_item(self.selected_ix, ScrollStrategy::Nearest);
                cx.stop_propagation();
                cx.notify();
            }
            _ => {}
        }
    }

    fn activate_selected(&mut self, cx: &mut Context<Self>) {
        let entries = self.filtered_entries(cx);
        if let Some(entry) = entries.get(self.selected_ix).cloned() {
            self.activate_entry(entry, cx);
        }
    }

    fn activate_entry(&mut self, entry: PaletteEntry, cx: &mut Context<Self>) {
        self.visible = false;
        match entry {
            PaletteEntry::File { path, .. } => {
                cx.emit(PaletteEvent::OpenFile(path));
            }
            PaletteEntry::Command { cmd, .. } => {
                cx.emit(PaletteEvent::RunCommand(cmd));
            }
        }
        cx.notify();
    }

    fn filtered_entries(&mut self, cx: &App) -> Rc<Vec<PaletteEntry>> {
        let raw = self.input_state.read(cx).value().to_string();
        let key = (
            raw.clone(),
            self.scan_generation,
            self.known_files_version,
            self.has_active_doc,
            self.locale,
        );
        if self.cache_key.as_ref() == Some(&key) {
            return Rc::clone(&self.cached_entries);
        }

        let trimmed = raw.trim_start();
        let s = strings(self.locale);

        let computed: Vec<PaletteEntry> = if let Some(cmd_query) = trimmed.strip_prefix('>') {
            let needle = cmd_query.trim();
            let mut scored: Vec<(i32, usize, PaletteEntry)> = all_commands(s, self.has_active_doc)
                .into_iter()
                .enumerate()
                .filter_map(|(ix, entry)| {
                    let PaletteEntry::Command {
                        label, shortcut, ..
                    } = &entry
                    else {
                        return None;
                    };
                    if needle.is_empty() {
                        Some((0, ix, entry))
                    } else {
                        let hay = format!("{label} {shortcut}");
                        fuzzy_score(&hay, needle).map(|sc| (-sc, ix, entry))
                    }
                })
                .collect();
            scored.sort_by_key(|(sc, ix, _)| (*sc, *ix));
            scored.truncate(MAX_RESULTS);
            scored.into_iter().map(|(_, _, e)| e).collect()
        } else {
            let needle = trimmed.trim();
            let mut seen = HashSet::new();
            let mut candidates = Vec::new();
            for p in self.known_files.iter().chain(self.folder_files.iter()) {
                if seen.insert(p.clone()) {
                    candidates.push(p);
                }
            }

            let mut scored: Vec<(i32, usize, PaletteEntry)> = candidates
                .into_iter()
                .enumerate()
                .filter_map(|(ix, path)| {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file")
                        .to_string();
                    let subtitle = if let Some(root) = &self.root_folder
                        && let Ok(rel) = path.strip_prefix(root)
                    {
                        rel.display().to_string()
                    } else {
                        path.display().to_string()
                    };

                    if needle.is_empty() {
                        Some((
                            0,
                            ix,
                            PaletteEntry::File {
                                path: path.clone(),
                                display_name: name,
                                subtitle,
                            },
                        ))
                    } else {
                        let hay = format!("{name} {subtitle}");
                        let score = fuzzy_score(&name, needle)
                            .map(|s| s + 40)
                            .or_else(|| fuzzy_score(&hay, needle))?;
                        Some((
                            -score,
                            ix,
                            PaletteEntry::File {
                                path: path.clone(),
                                display_name: name,
                                subtitle,
                            },
                        ))
                    }
                })
                .collect();

            scored.sort_by_key(|(sc, ix, _)| (*sc, *ix));
            scored.truncate(MAX_RESULTS);
            scored.into_iter().map(|(_, _, e)| e).collect()
        };

        let rc = Rc::new(computed);
        self.cache_key = Some(key);
        self.cached_entries = Rc::clone(&rc);
        rc
    }
}

impl Render for CommandPaletteModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible {
            return div().into_any_element();
        }

        let s = strings(self.locale);
        let colors = cx.theme().colors;
        let is_dark = cx.theme().is_dark();
        let spec = active_style_spec(cx);
        let mono_font = cx.theme().mono_font_family.clone();
        let entries = self.filtered_entries(cx);
        let selected_ix = self.selected_ix.min(entries.len().saturating_sub(1));
        let count = entries.len();
        let list_height = (count.clamp(1, 10) as f32) * PALETTE_ROW_H;

        div()
            .id("command-palette-backdrop")
            .absolute()
            .inset_0()
            .bg(colors.overlay)
            .occlude()
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .flex()
            .items_start()
            .justify_center()
            .pt(px(56.0))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close(cx)),
            )
            .child(
                div()
                    .id("command-palette-card")
                    .role(gpui::Role::Dialog)
                    .w(px(580.0))
                    .max_w(gpui::relative(0.92))
                    .rounded(px(spec.panel_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .when(spec.enable_shadow, |d| d.shadow(modal_shadows(&spec)))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_key_down(cx.listener(Self::handle_key_down))
                    .child(
                        div()
                            .p_2p5()
                            .border_b_1()
                            .border_color(colors.border)
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(30.0))
                                    .when(spec.pill_search_bar, |d| d.px_3p5())
                                    .when(!spec.pill_search_bar, |d| d.px_2())
                                    .rounded(px(if spec.pill_search_bar {
                                        9999.0
                                    } else {
                                        spec.control_radius
                                    }))
                                    .border_1()
                                    .border_color(colors.border)
                                    .bg(colors.background)
                                    .flex()
                                    .items_center()
                                    .child(
                                        Input::new(&self.input_state)
                                            .small()
                                            .appearance(false)
                                            .bordered(false)
                                            .focus_ring(false)
                                            .w_full(),
                                    ),
                            )
                            .child(
                                Button::new("palette-close")
                                    .xsmall()
                                    .ghost()
                                    .rounded(px(spec.control_radius))
                                    .cursor_pointer()
                                    .icon(LucideIcon::Close)
                                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                            ),
                    )
                    .child(if entries.is_empty() {
                        div()
                            .h(px(64.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.5))
                            .text_color(colors.muted_foreground)
                            .child(s.palette_no_results)
                            .into_any_element()
                    } else {
                        let rows = std::rc::Rc::clone(&entries);
                        let view = cx.entity().clone();
                        div()
                            .px_1p5()
                            .py_1()
                            .child(
                                uniform_list(
                                    "palette-entries",
                                    count,
                                    move |range, _window, _cx| {
                                        range
                                            .map(|ix| {
                                                render_palette_row(
                                                    ix,
                                                    rows[ix].clone(),
                                                    ix == selected_ix,
                                                    is_dark,
                                                    spec,
                                                    &colors,
                                                    &mono_font,
                                                    &view,
                                                )
                                            })
                                            .collect::<Vec<_>>()
                                    },
                                )
                                .h(px(list_height))
                                .w_full()
                                .track_scroll(&self.list_scroll),
                            )
                            .into_any_element()
                    }),
            )
            .into_any_element()
    }
}

const PALETTE_ROW_H: f32 = 34.0;

#[allow(clippy::too_many_arguments)]
fn render_palette_row(
    ix: usize,
    entry: PaletteEntry,
    selected: bool,
    is_dark: bool,
    spec: UiStyleSpec,
    colors: &gpui_component::ThemeColor,
    mono_font: &SharedString,
    view: &Entity<CommandPaletteModal>,
) -> gpui::AnyElement {
    let entry_click = entry.clone();
    let view = view.clone();
    let mut row = div()
        .id(("palette-row", ix))
        .w_full()
        .h(px(PALETTE_ROW_H))
        .px_2p5()
        .rounded(px(spec.control_radius))
        .cursor_pointer()
        .bg(if selected {
            colors.list_active
        } else {
            gpui::transparent_black()
        })
        .hover(|st| st.bg(colors.list_hover))
        .on_click(move |_, _, cx| {
            view.update(cx, |this, cx| {
                this.activate_entry(entry_click.clone(), cx);
            });
        })
        .flex()
        .items_center()
        .justify_between()
        .gap_2();

    match entry {
        PaletteEntry::File {
            path,
            display_name,
            subtitle,
        } => {
            let (ic, ic_color) = file_icon_and_color(&path, is_dark);
            row = row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(ic_color)
                            .child(Icon::new(ic).small()),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(colors.foreground)
                            .child(display_name),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.0))
                            .text_color(colors.muted_foreground)
                            .truncate()
                            .child(subtitle),
                    ),
            );
        }
        PaletteEntry::Command {
            label,
            shortcut,
            icon,
            ..
        } => {
            row = row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(if spec.restrained_chrome_accent {
                                colors.muted_foreground
                            } else {
                                colors.primary
                            })
                            .child(Icon::new(icon).small()),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(colors.foreground)
                            .truncate()
                            .child(label),
                    ),
            );
            if !shortcut.is_empty() {
                row = row.child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px((spec.control_radius - 1.0).max(2.0)))
                        .bg(colors.muted)
                        .border_1()
                        .border_color(colors.border)
                        .font_family(mono_font.clone())
                        .text_size(px(10.5))
                        .text_color(colors.muted_foreground)
                        .child(SharedString::from(shortcut)),
                );
            }
        }
    }

    row.into_any_element()
}

fn all_commands(s: &Strings, has_active_doc: bool) -> Vec<PaletteEntry> {
    let mut list = vec![
        PaletteEntry::Command {
            cmd: PaletteCommand::OpenFile,
            label: s.open_file.to_string(),
            shortcut: "Ctrl+O",
            icon: LucideIcon::FileText,
        },
        PaletteEntry::Command {
            cmd: PaletteCommand::OpenFolder,
            label: s.open_folder.to_string(),
            shortcut: "Ctrl+Shift+O",
            icon: LucideIcon::FolderOpen,
        },
        PaletteEntry::Command {
            cmd: PaletteCommand::ToggleSidebar,
            label: s.toggle_sidebar.to_string(),
            shortcut: "Ctrl+B",
            icon: LucideIcon::PanelLeft,
        },
        PaletteEntry::Command {
            cmd: PaletteCommand::CycleTheme,
            label: s.switch_theme.to_string(),
            shortcut: "",
            icon: LucideIcon::Sun,
        },
        PaletteEntry::Command {
            cmd: PaletteCommand::CycleLocale,
            label: s.switch_language.to_string(),
            shortcut: "",
            icon: LucideIcon::Globe,
        },
        PaletteEntry::Command {
            cmd: PaletteCommand::OpenSettings,
            label: s.settings_title.to_string(),
            shortcut: "Ctrl+,",
            icon: LucideIcon::Settings,
        },
        PaletteEntry::Command {
            cmd: PaletteCommand::ShowGitChanges,
            label: s.palette_show_git_changes.to_string(),
            shortcut: "",
            icon: LucideIcon::GitBranch,
        },
        PaletteEntry::Command {
            cmd: PaletteCommand::RefreshGitStatus,
            label: s.palette_refresh_git.to_string(),
            shortcut: "",
            icon: LucideIcon::RefreshCw,
        },
        PaletteEntry::Command {
            cmd: PaletteCommand::CheckForUpdates,
            label: s.palette_check_updates.to_string(),
            shortcut: "",
            icon: LucideIcon::RefreshCw,
        },
        PaletteEntry::Command {
            cmd: PaletteCommand::NewTab,
            label: s.editor_new_tab.to_string(),
            shortcut: "Ctrl+N",
            icon: LucideIcon::FilePlus,
        },
        PaletteEntry::Command {
            cmd: PaletteCommand::NewDiffTab,
            label: s.editor_diff_new_tab.to_string(),
            shortcut: "Ctrl+Shift+D",
            icon: LucideIcon::FileDiff,
        },
    ];

    for &ui_style in UiStyle::all() {
        list.push(PaletteEntry::Command {
            cmd: PaletteCommand::SetUiStyle(ui_style),
            label: format!("{}: {}", s.settings_ui_style, ui_style.label()),
            shortcut: "",
            icon: LucideIcon::Palette,
        });
    }

    if has_active_doc {
        list.extend([
            PaletteEntry::Command {
                cmd: PaletteCommand::OpenLanguagePicker,
                label: s.cmd_change_language.to_string(),
                shortcut: "",
                icon: LucideIcon::Code,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::OpenEncodingPicker,
                label: s.cmd_change_encoding.to_string(),
                shortcut: "",
                icon: LucideIcon::FileCog,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::OpenGotoLine,
                label: s.shortcut_goto_line.to_string(),
                shortcut: "Ctrl+G",
                icon: LucideIcon::ArrowRight,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::ToggleWordWrap,
                label: s.toggle_wrap.to_string(),
                shortcut: "Alt+Z",
                icon: LucideIcon::TextWrap,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::ToggleLineNumbers,
                label: s.toggle_line_numbers.to_string(),
                shortcut: "",
                icon: LucideIcon::ListOrdered,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::ModeSource,
                label: s.mode_source.to_string(),
                shortcut: "Ctrl+1",
                icon: LucideIcon::Code,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::ModePreview,
                label: s.mode_preview.to_string(),
                shortcut: "Ctrl+2",
                icon: LucideIcon::Eye,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::ModeSplit,
                label: s.mode_split.to_string(),
                shortcut: "Ctrl+3",
                icon: LucideIcon::Columns2,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::ToggleBookmark,
                label: s.ctx_toggle_bookmark.to_string(),
                shortcut: "Ctrl+F2",
                icon: LucideIcon::Bookmark,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::ToggleTail,
                label: s.cmd_toggle_tail.to_string(),
                shortcut: "",
                icon: LucideIcon::RefreshCw,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::ReloadFile,
                label: s.reload_file.to_string(),
                shortcut: "F5",
                icon: LucideIcon::RotateCw,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::ZoomIn,
                label: s.zoom_in.to_string(),
                shortcut: "Ctrl+=",
                icon: LucideIcon::ZoomIn,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::ZoomOut,
                label: s.zoom_out.to_string(),
                shortcut: "Ctrl+-",
                icon: LucideIcon::ZoomOut,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::ZoomReset,
                label: s.zoom_reset.to_string(),
                shortcut: "Ctrl+0",
                icon: LucideIcon::RotateCcw,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::CloseTab,
                label: s.close_tab.to_string(),
                shortcut: "Ctrl+W",
                icon: LucideIcon::Close,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::CloseAllTabs,
                label: s.cmd_close_all_tabs.to_string(),
                shortcut: "",
                icon: LucideIcon::Trash,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::SaveFile,
                label: s.editor_save.to_string(),
                shortcut: "Ctrl+S",
                icon: LucideIcon::FileText,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::SaveFileAs,
                label: s.editor_save_as.to_string(),
                shortcut: "Ctrl+Shift+S",
                icon: LucideIcon::FileText,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::ToggleReplace,
                label: s.editor_replace_toggle.to_string(),
                shortcut: "Ctrl+H",
                icon: LucideIcon::Replace,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::CompareWithSaved,
                label: s.editor_compare_saved.to_string(),
                shortcut: "Alt+D",
                icon: LucideIcon::FileDiff,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::CompareClipboard,
                label: s.editor_diff_compare_clipboard.to_string(),
                shortcut: "",
                icon: LucideIcon::FileText,
            },
            PaletteEntry::Command {
                cmd: PaletteCommand::CompareTwoFiles,
                label: s.editor_diff_two_files.to_string(),
                shortcut: "",
                icon: LucideIcon::FileDiff,
            },
        ]);
    }
    list
}

fn should_skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git" | "target" | "node_modules" | ".hg" | ".svn" | "dist" | ".next" | "__pycache__"
    )
}

fn collect_workspace_files(root: &Path, limit: usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut subdirs = Vec::new();
        let mut files = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if !should_skip_dir(&name) {
                    subdirs.push(path);
                }
            } else {
                files.push(path);
            }
        }
        subdirs.sort();
        files.sort();
        for f in files {
            out.push(f);
            if out.len() >= limit {
                return out;
            }
        }
        for sd in subdirs.into_iter().rev() {
            stack.push(sd);
        }
    }
    out
}

/// Simple case-insensitive subsequence fuzzy scorer (higher is better).
pub fn fuzzy_score(haystack: &str, needle: &str) -> Option<i32> {
    let needle_chars: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    if needle_chars.is_empty() {
        return Some(0);
    }
    let hay_chars: Vec<char> = haystack.chars().flat_map(char::to_lowercase).collect();
    let mut score = 0i32;
    let mut hi = 0usize;
    let mut prev_match: Option<usize> = None;

    for nc in &needle_chars {
        let mut found = None;
        while hi < hay_chars.len() {
            if hay_chars[hi] == *nc {
                found = Some(hi);
                hi += 1;
                break;
            }
            hi += 1;
        }
        let pos = found?;
        score += 10;
        if pos == 0 {
            score += 20;
        } else if matches!(hay_chars[pos - 1], '/' | '\\' | '_' | '-' | '.' | ' ') {
            score += 15;
        }
        if prev_match.is_some_and(|p| p + 1 == pos) {
            score += 12;
        }
        prev_match = Some(pos);
    }

    score -= (hay_chars.len() as i32) / 4;
    Some(score)
}

#[cfg(test)]
mod tests {
    use super::fuzzy_score;

    #[test]
    fn fuzzy_score_prefers_prefix_and_consecutive_matches() {
        let exact = fuzzy_score("app_shell.rs", "app").unwrap();
        let scattered = fuzzy_score("alpha_paper_plain.rs", "app").unwrap();
        assert!(exact > scattered);
        assert!(fuzzy_score("readme.md", "xyz").is_none());
    }
}
