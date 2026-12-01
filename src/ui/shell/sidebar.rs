//! Collapsible left sidebar with two tabs:
//! 1. **Files**: async-cached lazy directory tree (`gpui_component::tree::Tree`).
//! 2. **Outline (TOC)**: Markdown headings outline with click-to-jump.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use gpui::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::list::ListItem;
use gpui_component::scroll::ScrollbarHandle as _;
use gpui_component::tree::{TreeEntry, TreeEvent, TreeItem, TreeState, tree};
use gpui_kit_assets::IconName as LucideIcon;

use crate::i18n::{Locale, strings};
use crate::markdown::TocItem;
use crate::ui::common::file_icons::file_icon_and_color;

const PLACEHOLDER_PREFIX: &str = "__placeholder__:";

/// Active sidebar panel mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarTab {
    #[default]
    Files,
    Outline,
}

/// Events emitted by [`Sidebar`] to [`super::app_shell::GmtextApp`].
#[derive(Debug, Clone)]
pub enum SidebarEvent {
    OpenFile(PathBuf),
    OpenFolderRequested,
    JumpToToc(TocItem),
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
    is_markdown: bool,
    locale: Locale,
    _sub: gpui::Subscription,
}

impl Sidebar {
    pub fn new(locale: Locale, initial_folder: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let tree_state = cx.new(|cx| TreeState::new(cx));
        let sub = cx.subscribe(&tree_state, Self::on_tree_event);

        let mut sidebar = Self {
            active_tab: SidebarTab::Files,
            root_folder: None,
            active_file: None,
            tree_state,
            expanded_dirs: HashSet::new(),
            dir_cache: HashMap::new(),
            folder_generation: 0,
            toc: Vec::new(),
            is_markdown: false,
            locale,
            _sub: sub,
        };

        if let Some(folder) = initial_folder
            && folder.is_dir()
        {
            sidebar.set_folder(folder, cx);
        }
        sidebar
    }

    pub fn set_locale(&mut self, locale: Locale, cx: &mut Context<Self>) {
        self.locale = locale;
        cx.notify();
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
        if is_markdown && self.root_folder.is_none() && !self.toc.is_empty() {
            self.active_tab = SidebarTab::Outline;
        }
        cx.notify();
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
        let sidebar_entity = cx.entity().clone();

        div()
            .id("gmtext-sidebar")
            .role(gpui::Role::Region)
            .size_full()
            .bg(colors.sidebar)
            .text_color(colors.sidebar_foreground)
            .flex()
            .flex_col()
            // Top mode tabs: Files | Outline
            .child(
                div()
                    .w_full()
                    .px_2()
                    .py_1p5()
                    .border_b_1()
                    .border_color(colors.sidebar_border)
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("sidebar-tab-files")
                            .xsmall()
                            .flex_1()
                            .with_variant(if self.active_tab == SidebarTab::Files {
                                gpui_component::button::ButtonVariant::Secondary
                            } else {
                                gpui_component::button::ButtonVariant::Ghost
                            })
                            .icon(LucideIcon::FolderOpen)
                            .label(s.sidebar_files)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.active_tab = SidebarTab::Files;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("sidebar-tab-outline")
                            .xsmall()
                            .flex_1()
                            .with_variant(if self.active_tab == SidebarTab::Outline {
                                gpui_component::button::ButtonVariant::Secondary
                            } else {
                                gpui_component::button::ButtonVariant::Ghost
                            })
                            .icon(LucideIcon::ListTree)
                            .label(s.sidebar_outline)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.active_tab = SidebarTab::Outline;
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
                                        let (icon_name, icon_color) = if is_dir {
                                            (
                                                if entry.is_expanded() {
                                                    LucideIcon::FolderOpen
                                                } else {
                                                    LucideIcon::Folder
                                                },
                                                cx.theme().colors.primary,
                                            )
                                        } else {
                                            file_icon_and_color(&path, is_dark)
                                        };
                                        let icon: gpui_component::Icon = icon_name.into();

                                        let item = ListItem::new(("tree-row", ix))
                                            .pl(px(8.0 + depth as f32 * 14.0))
                                            .pr_2()
                                            .py_1()
                                            .selected(selected || is_active_file)
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .min_w_0()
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
                                                            .truncate()
                                                            .child(label),
                                                    ),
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
                                            .icon(LucideIcon::FolderOpen)
                                            .label(s.open_folder)
                                            .on_click(cx.listener(|_, _, _, cx| {
                                                cx.emit(SidebarEvent::OpenFolderRequested);
                                            })),
                                    ),
                                )
                        }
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
                            d.child(
                                div()
                                    .id("toc-scroll")
                                    .size_full()
                                    .overflow_y_scroll()
                                    .p_2()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .children(self.toc.iter().enumerate().map(|(ix, item)| {
                                        let indent = item.level.saturating_sub(1) as f32 * 12.0;
                                        let toc_clone = item.clone();
                                        let badge = format!("H{}", item.level);
                                        div()
                                            .id(("toc-item", ix))
                                            .pl(px(8.0 + indent))
                                            .pr_2()
                                            .py_1()
                                            .rounded_sm()
                                            .cursor_pointer()
                                            .hover(|st| st.bg(colors.list_hover))
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                cx.emit(SidebarEvent::JumpToToc(toc_clone.clone()));
                                            }))
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_size(px(10.5))
                                                    .text_color(colors.muted_foreground)
                                                    .child(badge),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(colors.foreground)
                                                    .truncate()
                                                    .child(item.title.clone()),
                                            )
                                    })),
                            )
                        }
                    }),
            )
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

    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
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
