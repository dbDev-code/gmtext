//! Collapsible left sidebar with three tabs:
//! 1. **Files**: async-cached lazy directory tree (`gpui_component::tree::Tree`).
//! 2. **Outline (TOC)**: Markdown headings outline with click-to-jump.
//! 3. **Bookmarks**: per-file line bookmarks and optional notes.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled,
    Window, div, prelude::FluentBuilder as _, px, uniform_list,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::list::ListItem;
use gpui_component::scroll::ScrollbarHandle as _;
use gpui_component::tree::{TreeEntry, TreeEvent, TreeItem, TreeState, tree};
use gpui_kit_assets::IconName as LucideIcon;

use crate::git::{
    GitChangeKind, GitDiffSection, GitFileChange, GitRepoSnapshot, GitRepoStatus, badge_path_key,
};
use crate::i18n::{Locale, Strings, strings};
use crate::markdown::TocItem;
use crate::ui::common::file_icons::file_icon_and_color;
use crate::ui::styles::{UiStyleSpec, active_style_spec, diff_colors, eyebrow_label};

const PLACEHOLDER_PREFIX: &str = "__placeholder__:";
const MAX_DIR_ENTRIES: usize = 2000;

/// Active sidebar panel mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarTab {
    #[default]
    Files,
    Git,
    Outline,
    Bookmarks,
}

/// Display entry for a bookmark + note row in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarBookmarkItem {
    pub line: usize,
    pub preview: String,
    pub note: String,
}

/// Events emitted by [`Sidebar`] to [`super::app_shell::GmtextApp`].
#[derive(Debug, Clone)]
pub enum SidebarEvent {
    OpenFile(PathBuf),
    OpenFolderRequested,
    JumpToToc(TocItem),
    JumpToBookmark(usize),
    RemoveBookmark(usize),
    ClearBookmarks,
    UpdateBookmarkNote {
        line: usize,
        note: String,
    },
    OpenGitDiff {
        file: GitFileChange,
        pinned: bool,
    },
    StageFile {
        repo_root: PathBuf,
        rel_path: String,
    },
    UnstageFile {
        repo_root: PathBuf,
        rel_path: String,
    },
    StageAll {
        repo_root: PathBuf,
    },
    UnstageAll {
        repo_root: PathBuf,
    },
    DiscardFile {
        repo_root: PathBuf,
        rel_path: String,
        kind: GitChangeKind,
    },
    RefreshGitRequested,
}

impl gpui::EventEmitter<SidebarEvent> for Sidebar {}

#[derive(Debug, Clone)]
struct DirEntryMeta {
    name: String,
    path: PathBuf,
    is_dir: bool,
    has_children: bool,
}

/// Left sidebar entity hosting the file tree and Markdown outline.
pub struct Sidebar {
    active_tab: SidebarTab,
    root_folder: Option<PathBuf>,
    active_file: Option<PathBuf>,
    tree_state: Entity<TreeState>,
    expanded_dirs: HashSet<PathBuf>,
    dir_cache: HashMap<PathBuf, Vec<DirEntryMeta>>,
    folder_generation: u64,
    toc: Vec<TocItem>,
    active_toc_idx: Option<usize>,
    is_markdown: bool,
    bookmarks: Vec<SidebarBookmarkItem>,
    has_active_doc: bool,
    editing_bookmark_line: Option<usize>,
    bookmark_note_input: Entity<InputState>,
    git_status: GitRepoStatus,
    git_tree_badges: HashMap<PathBuf, GitChangeKind>,
    active_git_diff_key: Option<(String, GitDiffSection)>,
    confirming_discard: Option<String>,
    locale: Locale,
    _subs: Vec<gpui::Subscription>,
}

impl Sidebar {
    pub fn new(
        locale: Locale,
        initial_folder: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let s = strings(locale);
        let tree_state = cx.new(|cx| TreeState::new(cx));
        let sub_tree = cx.subscribe(&tree_state, Self::on_tree_event);
        let bookmark_note_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(s.bookmark_note_placeholder));
        let sub_note = cx.subscribe_in(&bookmark_note_input, window, Self::on_note_input_event);

        let mut sidebar = Self {
            active_tab: SidebarTab::Files,
            root_folder: None,
            active_file: None,
            tree_state,
            expanded_dirs: HashSet::new(),
            dir_cache: HashMap::new(),
            folder_generation: 0,
            toc: Vec::new(),
            active_toc_idx: None,
            is_markdown: false,
            bookmarks: Vec::new(),
            has_active_doc: false,
            editing_bookmark_line: None,
            bookmark_note_input,
            git_status: GitRepoStatus::NotInRepo,
            git_tree_badges: HashMap::new(),
            active_git_diff_key: None,
            confirming_discard: None,
            locale,
            _subs: vec![sub_tree, sub_note],
        };

        if let Some(folder) = initial_folder
            && folder.is_dir()
        {
            sidebar.set_folder(folder, cx);
        }
        sidebar
    }

    pub fn set_locale(&mut self, locale: Locale, window: &mut Window, cx: &mut Context<Self>) {
        self.locale = locale;
        let placeholder = strings(locale).bookmark_note_placeholder;
        self.bookmark_note_input.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx);
        });
        cx.notify();
    }

    pub fn set_bookmarks(
        &mut self,
        has_active_doc: bool,
        items: Vec<SidebarBookmarkItem>,
        cx: &mut Context<Self>,
    ) {
        self.has_active_doc = has_active_doc;
        self.bookmarks = items;
        if let Some(editing) = self.editing_bookmark_line
            && !self.bookmarks.iter().any(|b| b.line == editing)
        {
            self.editing_bookmark_line = None;
        }
        cx.notify();
    }

    pub fn open_bookmarks_tab(&mut self, cx: &mut Context<Self>) {
        self.active_tab = SidebarTab::Bookmarks;
        cx.notify();
    }

    pub fn set_active_tab(&mut self, tab: SidebarTab, cx: &mut Context<Self>) {
        if self.active_tab != tab {
            self.active_tab = tab;
            cx.notify();
        }
    }

    pub fn set_git_status(&mut self, status: GitRepoStatus, cx: &mut Context<Self>) {
        if self.git_status == status {
            return;
        }
        self.git_tree_badges = match &status {
            GitRepoStatus::Ready(snap) => snap.tree_badges.clone(),
            _ => HashMap::new(),
        };
        if let Some(pending) = &self.confirming_discard {
            let still_present = matches!(
                &status,
                GitRepoStatus::Ready(snap)
                    if snap.changes.iter().any(|c| &c.rel_path == pending)
            );
            if !still_present {
                self.confirming_discard = None;
            }
        }
        self.git_status = status;
        cx.notify();
    }

    pub fn set_active_git_diff(
        &mut self,
        key: Option<(String, GitDiffSection)>,
        cx: &mut Context<Self>,
    ) {
        if self.active_git_diff_key != key {
            self.active_git_diff_key = key;
            cx.notify();
        }
    }

    fn begin_edit_note(
        &mut self,
        line: usize,
        existing_note: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editing_bookmark_line = Some(line);
        self.bookmark_note_input.update(cx, |state, cx| {
            state.set_value(existing_note, window, cx);
        });
        let fh = self.bookmark_note_input.read(cx).focus_handle(cx);
        fh.focus(window, cx);
        cx.notify();
    }

    fn commit_edit_note(&mut self, cx: &mut Context<Self>) {
        let Some(line) = self.editing_bookmark_line.take() else {
            return;
        };
        let note = self.bookmark_note_input.read(cx).value().to_string();
        cx.emit(SidebarEvent::UpdateBookmarkNote { line, note });
        cx.notify();
    }

    fn cancel_edit_note(&mut self, cx: &mut Context<Self>) {
        if self.editing_bookmark_line.take().is_some() {
            cx.notify();
        }
    }

    fn on_note_input_event(
        &mut self,
        _state: &Entity<InputState>,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::PressEnter { .. }) {
            self.commit_edit_note(cx);
        }
    }

    pub fn set_active_file(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.active_file != path {
            self.active_file = path;
            cx.notify();
        }
    }

    pub fn set_toc(&mut self, is_markdown: bool, toc: Vec<TocItem>, cx: &mut Context<Self>) {
        self.is_markdown = is_markdown;
        self.toc = toc;
        if self.toc.is_empty() || !is_markdown {
            self.active_toc_idx = None;
        } else if let Some(ix) = self.active_toc_idx
            && ix >= self.toc.len()
        {
            self.active_toc_idx = Some(self.toc.len() - 1);
        }
        if is_markdown && self.root_folder.is_none() && !self.toc.is_empty() {
            self.active_tab = SidebarTab::Outline;
        }
        cx.notify();
    }

    pub fn set_active_source_line(&mut self, line: usize, cx: &mut Context<Self>) {
        let next = if !self.is_markdown || self.toc.is_empty() {
            None
        } else {
            self.toc.iter().rposition(|item| item.source_line <= line)
        };
        if self.active_toc_idx != next {
            self.active_toc_idx = next;
            cx.notify();
        }
    }

    pub fn set_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.folder_generation = self.folder_generation.wrapping_add(1);
        let expected_gen = self.folder_generation;
        self.root_folder = Some(folder.clone());
        self.expanded_dirs.clear();
        self.expanded_dirs.insert(folder.clone());
        self.dir_cache.clear();
        self.active_tab = SidebarTab::Files;

        let target = folder.clone();
        cx.spawn(async move |this, cx| {
            let root_entries = cx
                .background_executor()
                .spawn(async move { scan_dir_entries(&target) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.folder_generation != expected_gen {
                    return;
                }
                this.dir_cache.insert(folder, root_entries);
                this.rebuild_tree_preserving_scroll(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn refresh_folder(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root_folder.clone() else {
            return;
        };
        self.folder_generation = self.folder_generation.wrapping_add(1);
        let expected_gen = self.folder_generation;
        self.dir_cache.clear();
        let dirs_to_reload: Vec<PathBuf> = std::iter::once(root.clone())
            .chain(self.expanded_dirs.iter().cloned())
            .collect();

        cx.spawn(async move |this, cx| {
            let scanned = cx
                .background_executor()
                .spawn(async move {
                    let mut map = HashMap::with_capacity(dirs_to_reload.len());
                    for dir in dirs_to_reload {
                        if dir.is_dir() {
                            map.insert(dir.clone(), scan_dir_entries(&dir));
                        }
                    }
                    map
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                if this.folder_generation != expected_gen {
                    return;
                }
                this.dir_cache.extend(scanned);
                this.rebuild_tree_preserving_scroll(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn rebuild_tree_preserving_scroll(&mut self, cx: &mut Context<Self>) {
        let Some(root) = &self.root_folder else {
            return;
        };
        let items = build_tree_items(root, &self.dir_cache, &self.expanded_dirs);
        self.tree_state.update(cx, |state, cx| {
            let prev_offset = state.scroll_handle().offset();
            state.set_items(items, cx);
            state.scroll_handle().set_offset(prev_offset);
        });
    }

    fn on_tree_event(&mut self, _tree: Entity<TreeState>, ev: &TreeEvent, cx: &mut Context<Self>) {
        match ev {
            TreeEvent::Expanded(id) => {
                if id.as_ref().starts_with(PLACEHOLDER_PREFIX) {
                    return;
                }
                let dir_path = PathBuf::from(id.as_ref());
                if !dir_path.is_dir() {
                    return;
                }
                self.expanded_dirs.insert(dir_path.clone());
                if self.dir_cache.contains_key(&dir_path) {
                    self.rebuild_tree_preserving_scroll(cx);
                    return;
                }
                let expected_gen = self.folder_generation;
                let scan_target = dir_path.clone();
                cx.spawn(async move |this, cx| {
                    let entries = cx
                        .background_executor()
                        .spawn(async move { scan_dir_entries(&scan_target) })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        if this.folder_generation != expected_gen {
                            return;
                        }
                        this.dir_cache.insert(dir_path, entries);
                        this.rebuild_tree_preserving_scroll(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
            TreeEvent::Collapsed(id) => {
                let dir_path = PathBuf::from(id.as_ref());
                self.expanded_dirs.remove(&dir_path);
            }
        }
    }
}

impl Render for Sidebar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = strings(self.locale);
        let colors = cx.theme().colors;
        let style = active_style_spec(cx);
        let tab_btn_radius = if style.pill_sidebar_tabs {
            9999.0
        } else {
            style.control_radius
        };
        let mono_font = cx.theme().mono_font_family.clone();
        let sidebar_entity = cx.entity().clone();
        let bm_entity = sidebar_entity.clone();

        let git_total_count = match &self.git_status {
            GitRepoStatus::Ready(snap) => snap.staged.len() + snap.changes.len(),
            _ => 0,
        };

        div()
            .id("gmtext-sidebar")
            .role(gpui::Role::Region)
            .size_full()
            .bg(colors.sidebar)
            .text_color(colors.sidebar_foreground)
            .flex()
            .flex_col()
            // Top mode tabs: Files | Git | Outline | Bookmarks
            .child(
                div()
                    .w_full()
                    .px_1p5()
                    .py_1p5()
                    .border_b_1()
                    .border_color(colors.sidebar_border)
                    .flex()
                    .items_center()
                    .gap_0p5()
                    .child(
                        Button::new("sidebar-tab-files")
                            .xsmall()
                            .flex_1()
                            .px_1()
                            .rounded(px(tab_btn_radius))
                            .cursor_pointer()
                            .tooltip(s.sidebar_files)
                            .with_variant(if self.active_tab == SidebarTab::Files {
                                gpui_component::button::ButtonVariant::Secondary
                            } else {
                                gpui_component::button::ButtonVariant::Ghost
                            })
                            .when(self.active_tab == SidebarTab::Files, |b| {
                                b.bg(colors.popover)
                                    .border_1()
                                    .border_color(colors.border)
                            })
                            .icon(LucideIcon::FolderOpen)
                            .label(s.sidebar_files)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.active_tab = SidebarTab::Files;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("sidebar-tab-git")
                            .xsmall()
                            .flex_1()
                            .px_1()
                            .rounded(px(tab_btn_radius))
                            .cursor_pointer()
                            .tooltip(s.sidebar_git)
                            .with_variant(if self.active_tab == SidebarTab::Git {
                                gpui_component::button::ButtonVariant::Secondary
                            } else {
                                gpui_component::button::ButtonVariant::Ghost
                            })
                            .when(self.active_tab == SidebarTab::Git, |b| {
                                b.bg(colors.popover)
                                    .border_1()
                                    .border_color(colors.border)
                            })
                            .icon(LucideIcon::GitBranch)
                            .label(if git_total_count == 0 {
                                s.sidebar_git.to_string()
                            } else {
                                format!("{} {}", s.sidebar_git, git_total_count)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.active_tab = SidebarTab::Git;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("sidebar-tab-outline")
                            .xsmall()
                            .flex_1()
                            .px_1()
                            .rounded(px(tab_btn_radius))
                            .cursor_pointer()
                            .tooltip(s.sidebar_outline)
                            .with_variant(if self.active_tab == SidebarTab::Outline {
                                gpui_component::button::ButtonVariant::Secondary
                            } else {
                                gpui_component::button::ButtonVariant::Ghost
                            })
                            .when(self.active_tab == SidebarTab::Outline, |b| {
                                b.bg(colors.popover)
                                    .border_1()
                                    .border_color(colors.border)
                            })
                            .icon(LucideIcon::ListTree)
                            .label(s.sidebar_outline)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.active_tab = SidebarTab::Outline;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("sidebar-tab-bookmarks")
                            .xsmall()
                            .flex_1()
                            .px_1()
                            .rounded(px(tab_btn_radius))
                            .cursor_pointer()
                            .tooltip(s.sidebar_bookmarks)
                            .with_variant(if self.active_tab == SidebarTab::Bookmarks {
                                gpui_component::button::ButtonVariant::Secondary
                            } else {
                                gpui_component::button::ButtonVariant::Ghost
                            })
                            .when(self.active_tab == SidebarTab::Bookmarks, |b| {
                                b.bg(colors.popover)
                                    .border_1()
                                    .border_color(colors.border)
                            })
                            .icon(LucideIcon::Bookmark)
                            .label(if self.bookmarks.is_empty() {
                                s.sidebar_bookmarks.to_string()
                            } else {
                                format!("{} {}", s.sidebar_bookmarks, self.bookmarks.len())
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.active_tab = SidebarTab::Bookmarks;
                                cx.notify();
                            })),
                    ),
            )
            // Body
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when(self.active_tab == SidebarTab::Files, |d| {
                        if let Some(folder) = &self.root_folder {
                            let folder_name: SharedString = folder
                                .file_name()
                                .and_then(|n| n.to_str())
                                .map(ToOwned::to_owned)
                                .unwrap_or_else(|| folder.display().to_string())
                                .into();
                            d.flex()
                                .flex_col()
                                .child(
                                    div()
                                        .px_3()
                                        .py_1()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_1()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(px(11.5))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(colors.muted_foreground)
                                                .truncate()
                                                .child(folder_name),
                                        )
                                        .child(
                                            Button::new("sidebar-refresh-folder")
                                                .xsmall()
                                                .ghost()
                                                .cursor_pointer()
                                                .icon(LucideIcon::RefreshCw)
                                                .tooltip(s.sidebar_refresh)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.refresh_folder(cx);
                                                })),
                                        ),
                                )
                                .child(div().flex_1().min_h_0().child(tree(
                                    &self.tree_state,
                                    move |ix, entry: &TreeEntry, selected, _window, cx| {
                                        let raw_id = entry.item().id.as_ref();
                                        let is_placeholder = raw_id.starts_with(PLACEHOLDER_PREFIX);
                                        let path = PathBuf::from(raw_id);
                                        let is_dir = entry.is_folder();
                                        let depth = entry.depth();
                                        let label = entry.item().label.clone();
                                        let sidebar_entity = sidebar_entity.clone();
                                        let is_dark = cx.theme().is_dark();
                                        let is_active_file = !is_dir
                                            && !is_placeholder
                                            && sidebar_entity
                                                .read(cx)
                                                .active_file
                                                .as_ref()
                                                .is_some_and(|p| p == &path);
                                        let git_badge = if is_placeholder {
                                            None
                                        } else {
                                            sidebar_entity
                                                .read(cx)
                                                .git_tree_badges
                                                .get(&badge_path_key(&path))
                                                .copied()
                                        };
                                        let badge_color = git_badge.map(|kind| {
                                            let spec = active_style_spec(cx);
                                            let dc = diff_colors(&spec, &cx.theme().colors);
                                            git_kind_color(kind, &cx.theme().colors, &dc)
                                        });
                                        let (icon_name, icon_color) = if is_dir {
                                            (
                                                if entry.is_expanded() {
                                                    LucideIcon::FolderOpen
                                                } else {
                                                    LucideIcon::Folder
                                                },
                                                cx.theme().colors.muted_foreground,
                                            )
                                        } else {
                                            file_icon_and_color(&path, is_dark)
                                        };
                                        let icon: gpui_component::Icon = icon_name.into();

                                        let item = ListItem::new(("tree-row", ix))
                                            .pl(px(8.0 + depth as f32 * 14.0))
                                            .pr_2()
                                            .py_1()
                                            .when(!is_placeholder, |li| li.cursor_pointer())
                                            .selected(selected || is_active_file)
                                            .child(
                                                div()
                                                    .w_full()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap_1p5()
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .flex()
                                                            .items_center()
                                                            .gap_1p5()
                                                            .child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .text_color(icon_color)
                                                                    .child(icon),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_size(px(12.5))
                                                                    .when(is_active_file, |d| {
                                                                        d.font_weight(
                                                                            gpui::FontWeight::SEMIBOLD,
                                                                        )
                                                                        .text_color(
                                                                            cx.theme().colors.primary,
                                                                        )
                                                                    })
                                                                    .when(
                                                                        !is_active_file && badge_color.is_some(),
                                                                        |d| d.text_color(badge_color.unwrap()),
                                                                    )
                                                                    .truncate()
                                                                    .child(label),
                                                            ),
                                                    )
                                                    .when_some(git_badge, |d, kind| {
                                                        let bc = badge_color.unwrap();
                                                        if is_dir {
                                                            d.child(
                                                                div()
                                                                    .w(px(6.0))
                                                                    .h(px(6.0))
                                                                    .flex_shrink_0()
                                                                    .rounded_full()
                                                                    .bg(bc),
                                                            )
                                                        } else {
                                                            d.child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .text_size(px(10.5))
                                                                    .font_weight(
                                                                        gpui::FontWeight::SEMIBOLD,
                                                                    )
                                                                    .text_color(bc)
                                                                    .child(kind.badge_letter()),
                                                            )
                                                        }
                                                    }),
                                            );

                                        if !is_dir && !is_placeholder {
                                            item.on_click(move |_, _, cx| {
                                                let p = path.clone();
                                                sidebar_entity.update(cx, |_, cx| {
                                                    cx.emit(SidebarEvent::OpenFile(p));
                                                });
                                            })
                                        } else {
                                            item
                                        }
                                    },
                                )))
                        } else {
                            d.p_5()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap_2p5()
                                .text_center()
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(colors.foreground)
                                        .child(s.sidebar_no_folder),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(colors.muted_foreground)
                                        .child(s.sidebar_open_folder_hint),
                                )
                                .child(
                                    div().pt_1().child(
                                        Button::new("sidebar-open-folder")
                                            .small()
                                            .outline()
                                            .cursor_pointer()
                                            .icon(LucideIcon::FolderOpen)
                                            .label(s.open_folder)
                                            .on_click(cx.listener(|_, _, _, cx| {
                                                cx.emit(SidebarEvent::OpenFolderRequested);
                                            })),
                                    ),
                                )
                        }
                    })
                    .when(self.active_tab == SidebarTab::Git, |d| {
                        d.child(self.render_git_panel(s, &colors, &style, &mono_font, cx))
                    })
                    .when(self.active_tab == SidebarTab::Outline, |d| {
                        if !self.is_markdown {
                            d.p_4()
                                .text_size(px(12.5))
                                .text_color(colors.muted_foreground)
                                .child(s.sidebar_not_markdown)
                        } else if self.toc.is_empty() {
                            d.p_4()
                                .text_size(px(12.5))
                                .text_color(colors.muted_foreground)
                                .child(s.sidebar_no_headings)
                        } else {
                            let toc = Rc::new(self.toc.clone());
                            let active_toc_idx = self.active_toc_idx;
                            let toc_entity = cx.entity().clone();
                            d.child(
                                div().size_full().p_2().child(
                                    uniform_list(
                                        "sidebar-toc-list",
                                        toc.len(),
                                        move |range, _window, cx| {
                                            let colors = cx.theme().colors;
                                            range
                                                .map(|ix| {
                                                    let item = &toc[ix];
                                                    let indent =
                                                        item.level.saturating_sub(1) as f32 * 12.0;
                                                    let toc_clone = item.clone();
                                                    let badge = format!("H{}", item.level);
                                                    let is_current = active_toc_idx == Some(ix);
                                                    let ent = toc_entity.clone();
                                                    div()
                                                        .id(("toc-item", ix))
                                                        .w_full()
                                                        .pl(px(8.0 + indent))
                                                        .pr_2()
                                                        .py_1()
                                                        .rounded(px(style.control_radius * 0.75))
                                                        .cursor_pointer()
                                                        .when(is_current, |d| {
                                                            d.bg(colors.list_active)
                                                        })
                                                        .hover(|st| st.bg(colors.list_hover))
                                                        .on_click(move |_, _, cx| {
                                                            ent.update(cx, |_, cx| {
                                                                cx.emit(SidebarEvent::JumpToToc(
                                                                    toc_clone.clone(),
                                                                ));
                                                            });
                                                        })
                                                        .flex()
                                                        .items_center()
                                                        .gap_1p5()
                                                        .child(
                                                            div()
                                                                .flex_shrink_0()
                                                                .text_size(px(10.5))
                                                                .text_color(if is_current {
                                                                    colors.primary
                                                                } else {
                                                                    colors.muted_foreground
                                                                })
                                                                .child(badge),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(12.5))
                                                                .when(is_current, |d| {
                                                                    d.font_weight(
                                                                        gpui::FontWeight::SEMIBOLD,
                                                                    )
                                                                    .text_color(colors.primary)
                                                                })
                                                                .when(!is_current, |d| {
                                                                    d.text_color(colors.foreground)
                                                                })
                                                                .truncate()
                                                                .child(item.title.clone()),
                                                        )
                                                        .into_any_element()
                                                })
                                                .collect::<Vec<_>>()
                                        },
                                    )
                                    .size_full(),
                                ),
                            )
                        }
                    })
                    .when(self.active_tab == SidebarTab::Bookmarks, |d| {
                        if !self.has_active_doc || self.bookmarks.is_empty() {
                            d.p_5()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap_2()
                                .text_center()
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(colors.foreground)
                                        .child(s.sidebar_no_bookmarks),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(colors.muted_foreground)
                                        .child(s.sidebar_bookmarks_hint),
                                )
                        } else {
                            let count = self.bookmarks.len();
                            let editing_line = self.editing_bookmark_line;
                            d.flex()
                                .flex_col()
                                .child(
                                    div()
                                        .px_3()
                                        .py_1()
                                        .border_b_1()
                                        .border_color(colors.sidebar_border.opacity(0.6))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(px(if style.mono_eyebrow {
                                                    10.5
                                                } else {
                                                    11.5
                                                }))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(colors.muted_foreground)
                                                .when(style.mono_eyebrow, |d| {
                                                    d.font_family(mono_font.clone())
                                                })
                                                .child(eyebrow_label(
                                                    &format!("{} ({count})", s.sidebar_bookmarks),
                                                    &style,
                                                )),
                                        )
                                        .child(
                                            Button::new("sidebar-clear-bookmarks")
                                                .xsmall()
                                                .ghost()
                                                .cursor_pointer()
                                                .icon(LucideIcon::Trash)
                                                .label(s.sidebar_clear_bookmarks)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.editing_bookmark_line = None;
                                                    cx.emit(SidebarEvent::ClearBookmarks);
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("sidebar-bookmarks-scroll")
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_y_scroll()
                                        .p_2()
                                        .flex()
                                        .flex_col()
                                        .gap_1p5()
                                        .children(self.bookmarks.iter().enumerate().map(
                                            |(ix, item)| {
                                                let line = item.line;
                                                let is_editing = editing_line == Some(line);
                                                let note_for_edit = item.note.clone();
                                                let note_text = item.note.clone();
                                                let preview = item.preview.clone();
                                                let sb_edit = bm_entity.clone();
                                                let sb_del = bm_entity.clone();
                                                let sb_save = bm_entity.clone();
                                                let sb_cancel = bm_entity.clone();

                                                div()
                                                    .id(("bm-card", ix))
                                                    .p_2()
                                                    .rounded(px(style.card_radius * 0.6))
                                                    .border_1()
                                                    .border_color(colors.border.opacity(0.65))
                                                    .bg(colors.background.opacity(0.55))
                                                    .cursor_pointer()
                                                    .hover(|st| st.bg(colors.list_hover))
                                                    .on_click(cx.listener(move |_, _, _, cx| {
                                                        cx.emit(SidebarEvent::JumpToBookmark(line));
                                                    }))
                                                    .flex()
                                                    .flex_col()
                                                    .gap_1()
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .gap_1()
                                                            .child(
                                                                div()
                                                                    .px_1p5()
                                                                    .py_0p5()
                                                                    .rounded(px(style.badge_radius))
                                                                    .bg(colors.danger.opacity(0.14))
                                                                    .text_size(px(11.0))
                                                                    .font_weight(
                                                                        gpui::FontWeight::SEMIBOLD,
                                                                    )
                                                                    .text_color(colors.danger)
                                                                    .child(format!("L{}", line + 1)),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap_0p5()
                                                                    .on_mouse_down(
                                                                        MouseButton::Left,
                                                                        |_, _, cx| {
                                                                            cx.stop_propagation();
                                                                        },
                                                                    )
                                                                    .child(
                                                                        Button::new((
                                                                            "bm-edit",
                                                                            ix,
                                                                        ))
                                                                        .xsmall()
                                                                        .ghost()
                                                                        .cursor_pointer()
                                                                        .icon(LucideIcon::FileText)
                                                                        .tooltip(s.bookmark_edit_note)
                                                                        .on_click(
                                                                            move |_, window, cx| {
                                                                                cx.stop_propagation();
                                                                                let existing = note_for_edit.clone();
                                                                                sb_edit.update(cx, |this, cx| {
                                                                                    this.begin_edit_note(
                                                                                        line,
                                                                                        existing,
                                                                                        window,
                                                                                        cx,
                                                                                    );
                                                                                });
                                                                            },
                                                                        ),
                                                                    )
                                                                    .child(
                                                                        Button::new((
                                                                            "bm-del",
                                                                            ix,
                                                                        ))
                                                                        .xsmall()
                                                                        .ghost()
                                                                        .cursor_pointer()
                                                                        .icon(LucideIcon::Close)
                                                                        .tooltip(s.bookmark_remove_item)
                                                                        .on_click(
                                                                            move |_, _, cx| {
                                                                                cx.stop_propagation();
                                                                                sb_del.update(cx, |_, cx| {
                                                                                    cx.emit(SidebarEvent::RemoveBookmark(line));
                                                                                });
                                                                            },
                                                                        ),
                                                                    ),
                                                            ),
                                                    )
                                                    .when(is_editing, |card| {
                                                        card.child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap_1()
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    |_, _, cx| {
                                                                        cx.stop_propagation();
                                                                    },
                                                                )
                                                                .child(
                                                                    div()
                                                                        .flex_1()
                                                                        .min_w_0()
                                                                        .on_action(cx.listener(
                                                                            |this,
                                                                             _: &gpui_component::input::Escape,
                                                                             _,
                                                                             cx| {
                                                                                cx.stop_propagation();
                                                                                this.cancel_edit_note(cx);
                                                                            },
                                                                        ))
                                                                        .child(
                                                                            Input::new(
                                                                                &self.bookmark_note_input,
                                                                            )
                                                                            .xsmall(),
                                                                        ),
                                                                )
                                                                .child(
                                                                    Button::new(("bm-save", ix))
                                                                        .xsmall()
                                                                        .primary()
                                                                        .cursor_pointer()
                                                                        .icon(LucideIcon::Check)
                                                                        .on_click(move |_, _, cx| {
                                                                            cx.stop_propagation();
                                                                            sb_save.update(cx, |this, cx| {
                                                                                this.commit_edit_note(cx);
                                                                            });
                                                                        }),
                                                                )
                                                                .child(
                                                                    Button::new(("bm-cancel", ix))
                                                                        .xsmall()
                                                                        .ghost()
                                                                        .cursor_pointer()
                                                                        .icon(LucideIcon::Close)
                                                                        .on_click(move |_, _, cx| {
                                                                            cx.stop_propagation();
                                                                            sb_cancel.update(cx, |this, cx| {
                                                                                this.editing_bookmark_line = None;
                                                                                cx.notify();
                                                                            });
                                                                        }),
                                                                ),
                                                        )
                                                    })
                                                    .when(!is_editing && !note_text.is_empty(), |card| {
                                                        card.child(
                                                            div()
                                                                .px_2()
                                                                .py_1()
                                                                .rounded(px(
                                                                    (style.control_radius - 2.0)
                                                                        .max(2.0),
                                                                ))
                                                                .when(style.wireframe_badges, |d| {
                                                                    d.bg(gpui::transparent_black())
                                                                        .border_1()
                                                                        .border_color(colors.border)
                                                                        .text_color(
                                                                            colors.foreground,
                                                                        )
                                                                })
                                                                .when(!style.wireframe_badges, |d| {
                                                                    d.bg(colors.primary.opacity(0.10))
                                                                        .text_color(colors.primary)
                                                                })
                                                                .text_size(px(11.5))
                                                                .child(note_text),
                                                        )
                                                    })
                                                    .when(!preview.is_empty(), |card| {
                                                        card.child(
                                                            div()
                                                                .text_size(px(11.5))
                                                                .text_color(colors.muted_foreground)
                                                                .truncate()
                                                                .child(preview),
                                                        )
                                                    })
                                            },
                                        )),
                                )
                        }
                    }),
            )
    }
}

impl Sidebar {
    fn render_git_panel(
        &self,
        s: &Strings,
        colors: &gpui_component::ThemeColor,
        style: &UiStyleSpec,
        mono_font: &SharedString,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        match &self.git_status {
            GitRepoStatus::NotInRepo => div()
                .size_full()
                .p_5()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2p5()
                .text_center()
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(colors.muted_foreground)
                        .child(s.git_not_repo),
                )
                .when(self.root_folder.is_none(), |d| {
                    d.child(
                        Button::new("git-open-folder")
                            .small()
                            .outline()
                            .cursor_pointer()
                            .icon(LucideIcon::FolderOpen)
                            .label(s.open_folder)
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(SidebarEvent::OpenFolderRequested);
                            })),
                    )
                })
                .into_any_element(),
            GitRepoStatus::GitMissing => div()
                .size_full()
                .p_5()
                .flex()
                .items_center()
                .justify_center()
                .text_center()
                .text_size(px(12.5))
                .text_color(colors.muted_foreground)
                .child(s.git_missing)
                .into_any_element(),
            GitRepoStatus::Error(err) => div()
                .size_full()
                .p_4()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(colors.danger)
                        .child(err.clone()),
                )
                .child(
                    Button::new("git-retry-refresh")
                        .xsmall()
                        .outline()
                        .cursor_pointer()
                        .icon(LucideIcon::RefreshCw)
                        .label(s.sidebar_refresh)
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.emit(SidebarEvent::RefreshGitRequested);
                        })),
                )
                .into_any_element(),
            GitRepoStatus::Ready(snapshot) => {
                self.render_git_ready(snapshot, s, colors, style, mono_font, cx)
            }
        }
    }

    fn render_git_ready(
        &self,
        snapshot: &GitRepoSnapshot,
        s: &Strings,
        colors: &gpui_component::ThemeColor,
        style: &UiStyleSpec,
        mono_font: &SharedString,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let diff_c = diff_colors(style, colors);
        let is_dark = cx.theme().is_dark();
        let repo_root = snapshot.repo_root.clone();

        let header = div()
            .px_3()
            .py_1p5()
            .border_b_1()
            .border_color(colors.sidebar_border.opacity(0.65))
            .flex()
            .items_center()
            .justify_between()
            .gap_1p5()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(colors.primary)
                            .child(gpui_component::Icon::new(LucideIcon::GitBranch).xsmall()),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors.foreground)
                            .truncate()
                            .child(snapshot.branch.clone()),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .when(
                        snapshot.total_added > 0 || snapshot.total_deleted > 0,
                        |d| {
                            d.child(
                                div()
                                    .text_size(px(11.0))
                                    .font_family(mono_font.clone())
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_color(diff_c.insert_fg)
                                            .child(format!("+{}", snapshot.total_added)),
                                    )
                                    .child(
                                        div()
                                            .text_color(diff_c.delete_fg)
                                            .child(format!("-{}", snapshot.total_deleted)),
                                    ),
                            )
                        },
                    )
                    .child(
                        Button::new("git-refresh-btn")
                            .xsmall()
                            .ghost()
                            .cursor_pointer()
                            .icon(LucideIcon::RefreshCw)
                            .tooltip(s.sidebar_refresh)
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(SidebarEvent::RefreshGitRequested);
                            })),
                    ),
            );

        if snapshot.staged.is_empty() && snapshot.changes.is_empty() {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .child(header)
                .child(
                    div()
                        .flex_1()
                        .p_5()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_center()
                        .text_size(px(12.0))
                        .text_color(colors.muted_foreground)
                        .child(s.git_clean),
                )
                .into_any_element();
        }

        let mut list = div()
            .id("sidebar-git-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_1p5()
            .flex()
            .flex_col()
            .gap_1();

        if !snapshot.staged.is_empty() {
            let root_unstage_all = repo_root.clone();
            list = list
                .child(
                    div()
                        .px_1p5()
                        .py_1()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(if style.mono_eyebrow { 10.5 } else { 11.0 }))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(colors.muted_foreground)
                                .when(style.mono_eyebrow, |d| d.font_family(mono_font.clone()))
                                .child(eyebrow_label(
                                    &format!(
                                        "{} ({})",
                                        s.git_staged_changes,
                                        snapshot.staged.len()
                                    ),
                                    style,
                                )),
                        )
                        .child(
                            Button::new("git-unstage-all")
                                .xsmall()
                                .ghost()
                                .cursor_pointer()
                                .icon(LucideIcon::Minus)
                                .tooltip(s.git_unstage_all)
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(SidebarEvent::UnstageAll {
                                        repo_root: root_unstage_all.clone(),
                                    });
                                })),
                        ),
                )
                .children(snapshot.staged.iter().enumerate().map(|(ix, item)| {
                    self.render_git_file_row(
                        ("git-staged", ix),
                        item,
                        &repo_root,
                        s,
                        colors,
                        style,
                        &diff_c,
                        mono_font,
                        is_dark,
                        cx,
                    )
                }));
        }

        if !snapshot.changes.is_empty() {
            let root_stage_all = repo_root.clone();
            list = list
                .child(
                    div()
                        .px_1p5()
                        .py_1()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(if style.mono_eyebrow { 10.5 } else { 11.0 }))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(colors.muted_foreground)
                                .when(style.mono_eyebrow, |d| d.font_family(mono_font.clone()))
                                .child(eyebrow_label(
                                    &format!("{} ({})", s.git_changes, snapshot.changes.len()),
                                    style,
                                )),
                        )
                        .child(
                            Button::new("git-stage-all")
                                .xsmall()
                                .ghost()
                                .cursor_pointer()
                                .icon(LucideIcon::Plus)
                                .tooltip(s.git_stage_all)
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(SidebarEvent::StageAll {
                                        repo_root: root_stage_all.clone(),
                                    });
                                })),
                        ),
                )
                .children(snapshot.changes.iter().enumerate().map(|(ix, item)| {
                    self.render_git_file_row(
                        ("git-change", ix),
                        item,
                        &repo_root,
                        s,
                        colors,
                        style,
                        &diff_c,
                        mono_font,
                        is_dark,
                        cx,
                    )
                }));
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(list)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_git_file_row(
        &self,
        id: (&'static str, usize),
        item: &GitFileChange,
        repo_root: &Path,
        s: &Strings,
        colors: &gpui_component::ThemeColor,
        style: &UiStyleSpec,
        diff_c: &crate::ui::styles::DiffColors,
        mono_font: &SharedString,
        is_dark: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let is_selected = self
            .active_git_diff_key
            .as_ref()
            .is_some_and(|(rel, sec)| rel == &item.rel_path && *sec == item.section);
        let confirming = item.section == GitDiffSection::Unstaged
            && self
                .confirming_discard
                .as_ref()
                .is_some_and(|rel| rel == &item.rel_path);

        let (file_name, parent_rel) = match item.rel_path.rsplit_once('/') {
            Some((dir, name)) => (name.to_owned(), Some(dir.to_owned())),
            None => (item.rel_path.clone(), None),
        };
        let (icon_name, icon_color) = file_icon_and_color(&item.abs_path, is_dark);
        let badge_color = git_kind_color(item.kind, colors, diff_c);

        let item_for_click = item.clone();
        let abs_for_open = item.abs_path.clone();
        let repo_for_stage = repo_root.to_path_buf();
        let rel_for_stage = item.rel_path.clone();
        let repo_for_discard = repo_root.to_path_buf();
        let rel_for_discard = item.rel_path.clone();
        let rel_for_confirm = item.rel_path.clone();
        let kind_for_discard = item.kind;
        let is_staged = item.section == GitDiffSection::Staged;
        let is_deleted = item.kind == GitChangeKind::Deleted;

        div()
            .id(id)
            .w_full()
            .px_2()
            .py_1()
            .rounded(px(style.control_radius * 0.75))
            .cursor_pointer()
            .when(is_selected, |d| d.bg(colors.list_active))
            .when(!is_selected, |d| d.hover(|st| st.bg(colors.list_hover)))
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                let pinned = ev.click_count() >= 2;
                this.confirming_discard = None;
                this.active_git_diff_key =
                    Some((item_for_click.rel_path.clone(), item_for_click.section));
                cx.emit(SidebarEvent::OpenGitDiff {
                    file: item_for_click.clone(),
                    pinned,
                });
                cx.notify();
            }))
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(icon_color)
                                    .child(gpui_component::Icon::new(icon_name).xsmall()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_baseline()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(if is_selected {
                                                gpui::FontWeight::SEMIBOLD
                                            } else {
                                                gpui::FontWeight::NORMAL
                                            })
                                            .text_color(if is_selected {
                                                colors.primary
                                            } else {
                                                badge_color
                                            })
                                            .truncate()
                                            .child(file_name),
                                    )
                                    .when_some(parent_rel, |d, dir| {
                                        d.child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(colors.muted_foreground)
                                                .truncate()
                                                .child(dir),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap_1()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .when_some(item.added.filter(|&a| a > 0), |d, a| {
                                d.child(
                                    div()
                                        .text_size(px(10.5))
                                        .font_family(mono_font.clone())
                                        .text_color(diff_c.insert_fg)
                                        .child(format!("+{a}")),
                                )
                            })
                            .when_some(item.deleted.filter(|&del| del > 0), |d, del| {
                                d.child(
                                    div()
                                        .text_size(px(10.5))
                                        .font_family(mono_font.clone())
                                        .text_color(diff_c.delete_fg)
                                        .child(format!("-{del}")),
                                )
                            })
                            .when(!is_deleted, |d| {
                                d.child(
                                    Button::new((id.0, id.1 * 10 + 1))
                                        .xsmall()
                                        .ghost()
                                        .cursor_pointer()
                                        .icon(LucideIcon::FileCode)
                                        .tooltip(s.git_open_file)
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            cx.stop_propagation();
                                            cx.emit(SidebarEvent::OpenFile(abs_for_open.clone()));
                                        })),
                                )
                            })
                            .child(
                                Button::new((id.0, id.1 * 10 + 2))
                                    .xsmall()
                                    .ghost()
                                    .cursor_pointer()
                                    .icon(if is_staged {
                                        LucideIcon::Minus
                                    } else {
                                        LucideIcon::Plus
                                    })
                                    .tooltip(if is_staged {
                                        s.git_unstage
                                    } else {
                                        s.git_stage
                                    })
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        cx.stop_propagation();
                                        if is_staged {
                                            cx.emit(SidebarEvent::UnstageFile {
                                                repo_root: repo_for_stage.clone(),
                                                rel_path: rel_for_stage.clone(),
                                            });
                                        } else {
                                            cx.emit(SidebarEvent::StageFile {
                                                repo_root: repo_for_stage.clone(),
                                                rel_path: rel_for_stage.clone(),
                                            });
                                        }
                                    })),
                            )
                            .when(!is_staged, |d| {
                                d.child(
                                    Button::new((id.0, id.1 * 10 + 3))
                                        .xsmall()
                                        .ghost()
                                        .cursor_pointer()
                                        .icon(LucideIcon::Undo2)
                                        .tooltip(s.git_discard)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            if this.confirming_discard.as_deref()
                                                == Some(rel_for_confirm.as_str())
                                            {
                                                this.confirming_discard = None;
                                            } else {
                                                this.confirming_discard =
                                                    Some(rel_for_confirm.clone());
                                            }
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(
                                div()
                                    .w(px(12.0))
                                    .text_right()
                                    .text_size(px(10.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(badge_color)
                                    .child(item.kind.badge_letter()),
                            ),
                    ),
            )
            .when(confirming, |card| {
                card.child(
                    div()
                        .pt_0p5()
                        .pl_4()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_1p5()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(diff_c.delete_fg)
                                .truncate()
                                .child(s.git_discard_confirm),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    Button::new((id.0, id.1 * 10 + 4))
                                        .xsmall()
                                        .outline()
                                        .border_color(colors.danger.opacity(0.65))
                                        .text_color(diff_c.delete_fg)
                                        .cursor_pointer()
                                        .icon(LucideIcon::Check)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.confirming_discard = None;
                                            cx.emit(SidebarEvent::DiscardFile {
                                                repo_root: repo_for_discard.clone(),
                                                rel_path: rel_for_discard.clone(),
                                                kind: kind_for_discard,
                                            });
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new((id.0, id.1 * 10 + 5))
                                        .xsmall()
                                        .ghost()
                                        .cursor_pointer()
                                        .icon(LucideIcon::Close)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.confirming_discard = None;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
            })
            .into_any_element()
    }
}

fn git_kind_color(
    kind: GitChangeKind,
    colors: &gpui_component::ThemeColor,
    diff_c: &crate::ui::styles::DiffColors,
) -> gpui::Hsla {
    match kind {
        GitChangeKind::Added | GitChangeKind::Untracked => diff_c.insert_fg,
        GitChangeKind::Deleted | GitChangeKind::Conflicted => diff_c.delete_fg,
        GitChangeKind::Modified => colors.primary,
        GitChangeKind::Renamed | GitChangeKind::TypeChanged => colors.muted_foreground,
    }
}

fn should_skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git" | "target" | "node_modules" | ".hg" | ".svn" | "dist"
    )
}

fn scan_dir_entries(dir: &Path) -> Vec<DirEntryMeta> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut dirs = Vec::new();
    let mut files = Vec::new();

    for entry in entries.flatten().take(MAX_DIR_ENTRIES) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if is_dir {
            if !should_skip_dir(&name) {
                let has_children = fs::read_dir(&path)
                    .map(|mut rd| rd.next().is_some())
                    .unwrap_or(false);
                dirs.push(DirEntryMeta {
                    name,
                    path,
                    is_dir: true,
                    has_children,
                });
            }
        } else {
            files.push(DirEntryMeta {
                name,
                path,
                is_dir: false,
                has_children: false,
            });
        }
    }

    dirs.sort_by_key(|a| a.name.to_lowercase());
    files.sort_by_key(|a| a.name.to_lowercase());
    dirs.extend(files);
    dirs
}

fn build_tree_items(
    dir: &Path,
    cache: &HashMap<PathBuf, Vec<DirEntryMeta>>,
    expanded: &HashSet<PathBuf>,
) -> Vec<TreeItem> {
    let Some(entries) = cache.get(dir) else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let mut item = TreeItem::new(entry.path.to_string_lossy().to_string(), entry.name.clone());
        if entry.is_dir {
            if let Some(children) = cache.get(&entry.path) {
                let child_items = build_tree_items(&entry.path, cache, expanded);
                if expanded.contains(&entry.path) {
                    item = item.expanded(true);
                }
                if !children.is_empty() {
                    item = item.children(child_items);
                } else if entry.has_children {
                    item = item.child(TreeItem::new(
                        format!("{PLACEHOLDER_PREFIX}{}", entry.path.display()),
                        "...",
                    ));
                }
            } else if entry.has_children {
                item = item.child(TreeItem::new(
                    format!("{PLACEHOLDER_PREFIX}{}", entry.path.display()),
                    "...",
                ));
            }
        }
        out.push(item);
    }
    out
}
