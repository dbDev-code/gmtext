//! Collapsible left sidebar with two tabs:
//! 1. **Files**: lazy-loaded directory tree (`gpui_component::tree::Tree`).
//! 2. **Outline (TOC)**: Markdown headings outline with click-to-jump.

use std::collections::HashSet;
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
use gpui_component::tree::{TreeEntry, TreeEvent, TreeItem, TreeState, tree};
use gpui_kit_assets::IconName as LucideIcon;

use crate::i18n::{Locale, strings};
use crate::markdown::TocItem;

/// Active sidebar panel mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarTab {
    #[default]
    Files,
    Outline,
}

/// Events emitted by [`Sidebar`] to [`super::GmtextApp`].
#[derive(Debug, Clone)]
pub enum SidebarEvent {
    OpenFile(PathBuf),
    OpenFolderRequested,
    JumpToToc(TocItem),
}

impl gpui::EventEmitter<SidebarEvent> for Sidebar {}

/// Left sidebar entity hosting the file tree and Markdown outline.
pub struct Sidebar {
    active_tab: SidebarTab,
    root_folder: Option<PathBuf>,
    tree_state: Entity<TreeState>,
    loaded_dirs: HashSet<PathBuf>,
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
            tree_state,
            loaded_dirs: HashSet::new(),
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

    pub fn set_toc(&mut self, is_markdown: bool, toc: Vec<TocItem>, cx: &mut Context<Self>) {
        self.is_markdown = is_markdown;
        self.toc = toc;
        if is_markdown && self.root_folder.is_none() && !self.toc.is_empty() {
            self.active_tab = SidebarTab::Outline;
        }
        cx.notify();
    }

    pub fn set_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.root_folder = Some(folder.clone());
        self.loaded_dirs.clear();
        let items = read_dir_items(&folder, 1, &mut self.loaded_dirs);
        self.tree_state.update(cx, |state, cx| {
            state.set_items(items, cx);
        });
        self.active_tab = SidebarTab::Files;
        cx.notify();
    }

    fn on_tree_event(&mut self, _tree: Entity<TreeState>, ev: &TreeEvent, cx: &mut Context<Self>) {
        if let TreeEvent::Expanded(id) = ev {
            let dir_path = PathBuf::from(id.as_ref());
            if dir_path.is_dir() && !self.loaded_dirs.contains(&dir_path) {
                self.loaded_dirs.insert(dir_path.clone());
                // Rebuild items starting from root_folder preserving expanded directories.
                if let Some(root) = &self.root_folder.clone() {
                    let items = rebuild_tree_with_loaded(root, &self.loaded_dirs);
                    self.tree_state.update(cx, |state, cx| {
                        state.set_items(items, cx);
                    });
                }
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
                                        .py_1p5()
                                        .text_size(px(11.5))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(colors.muted_foreground)
                                        .truncate()
                                        .child(folder_name),
                                )
                                .child(div().flex_1().min_h_0().child(tree(
                                    &self.tree_state,
                                    move |ix, entry: &TreeEntry, selected, _window, cx| {
                                        let path = PathBuf::from(entry.item().id.as_ref());
                                        let is_dir = entry.is_folder();
                                        let depth = entry.depth();
                                        let label = entry.item().label.clone();
                                        let sidebar_entity = sidebar_entity.clone();
                                        let icon: gpui_component::Icon = if is_dir {
                                            if entry.is_expanded() {
                                                LucideIcon::FolderOpen.into()
                                            } else {
                                                LucideIcon::Folder.into()
                                            }
                                        } else {
                                            LucideIcon::FileText.into()
                                        };

                                        let item = ListItem::new(("tree-row", ix))
                                            .pl(px(8.0 + depth as f32 * 14.0))
                                            .pr_2()
                                            .py_1()
                                            .selected(selected)
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .text_color(if is_dir {
                                                                cx.theme().colors.primary
                                                            } else {
                                                                cx.theme().colors.muted_foreground
                                                            })
                                                            .child(icon),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(12.5))
                                                            .truncate()
                                                            .child(label),
                                                    ),
                                            );

                                        if !is_dir {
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

fn read_dir_items(dir: &Path, depth_budget: usize, loaded: &mut HashSet<PathBuf>) -> Vec<TreeItem> {
    loaded.insert(dir.to_path_buf());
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
                dirs.push((name, path));
            }
        } else {
            files.push((name, path));
        }
    }

    dirs.sort_by_key(|a| a.0.to_lowercase());
    files.sort_by_key(|a| a.0.to_lowercase());

    let mut out = Vec::with_capacity(dirs.len() + files.len());
    for (name, path) in dirs {
        let mut item = TreeItem::new(path.to_string_lossy().to_string(), name);
        if depth_budget > 0 {
            let children = read_dir_items(&path, depth_budget - 1, loaded);
            item = item.children(children);
        } else {
            // Check if directory has at least one child so Tree shows an expand chevron.
            if let Ok(mut rd) = fs::read_dir(&path)
                && rd.next().is_some()
            {
                item = item.child(TreeItem::new(
                    format!("__placeholder__:{}", path.display()),
                    "...",
                ));
            }
        }
        out.push(item);
    }

    for (name, path) in files {
        out.push(TreeItem::new(path.to_string_lossy().to_string(), name));
    }

    out
}

fn rebuild_tree_with_loaded(dir: &Path, loaded: &HashSet<PathBuf>) -> Vec<TreeItem> {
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
                dirs.push((name, path));
            }
        } else {
            files.push((name, path));
        }
    }
    dirs.sort_by_key(|a| a.0.to_lowercase());
    files.sort_by_key(|a| a.0.to_lowercase());

    let mut out = Vec::with_capacity(dirs.len() + files.len());
    for (name, path) in dirs {
        let mut item = TreeItem::new(path.to_string_lossy().to_string(), name);
        if loaded.contains(&path) {
            item = item.expanded(true);
            item = item.children(rebuild_tree_with_loaded(&path, loaded));
        } else if let Ok(mut rd) = fs::read_dir(&path)
            && rd.next().is_some()
        {
            item = item.child(TreeItem::new(
                format!("__placeholder__:{}", path.display()),
                "...",
            ));
        }
        out.push(item);
    }

    for (name, path) in files {
        out.push(TreeItem::new(path.to_string_lossy().to_string(), name));
    }
    out
}
