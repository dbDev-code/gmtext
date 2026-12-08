//! Per-tab document session managing text engine, background MD parsing,
//! view mode switching, floating search bar, split-view scroll sync,
//! binary-file guard, and external change / tail monitoring.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gpui::{
    App, AppContext as _, ClipboardItem, Context, Entity, Pixels, Point, ScrollStrategy, Task,
    Window,
};

use crate::bookmarks::SharedBookmarks;
use crate::config::{AppConfig, DefaultLineEnding, DefaultMdMode};
use crate::engine::buffer::{
    LineEnding, TextStats, apply_save_hygiene, atomic_write_file, compute_text_stats,
    encode_for_save, normalize_to_lf,
};
use crate::engine::delimited::{MAX_TABLE_BYTES, TableData, delimiter_for_path, parse_delimited};
use crate::engine::{
    Document, MAX_JSON_PRETTY_BYTES, SearchJob, TextEncoding, ViewportHighlighter, is_json_path,
    mapped_file_shrank, pretty_format_json,
};
use crate::i18n::{Locale, strings};
use crate::markdown::{
    MarkdownDoc, MarkdownViewMode, ScrollSyncGuard, SyncOrigin, TocItem, block_to_source_line,
    inspect_standalone_image, is_standalone_image_path, is_svg_path, parse_markdown,
    source_line_to_block,
};
use crate::session::{
    DiskBaseline, DiskConflictStatus, PersistedTab, PersistedTabKind, SessionStore, new_tab_id,
};
use crate::ui::document::editor_view::{
    EditorSearchBar, EditorSearchEvent, EditorView, EditorViewEvent, language_for_path,
};
use crate::ui::document::image_view::{ImagePreviewView, ImageViewEvent};
use crate::ui::document::markdown_view::{MarkdownPrefs, MarkdownView, MarkdownViewEvent};
use crate::ui::document::search_bar::{SearchBar, SearchBarEvent};
use crate::ui::document::table_view::{TableView, TableViewEvent};
use crate::ui::document::text_viewport::{TextViewport, TextViewportPrefs};

mod edit;
mod loaders;
mod prefs;
mod reload;
mod render;

pub use prefs::ViewerPrefs;

/// Background Markdown parsing status.
#[derive(Debug, Clone)]
pub enum MarkdownLoadState {
    NotMarkdown,
    DeferredHuge,
    Loading,
    Ready(Arc<MarkdownDoc>),
    Error(String),
}

/// CSV / TSV preview state. Files above the cap stay in the source view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableLoadState {
    NotDelimited,
    Loading,
    Ready,
    TooLarge,
}

/// Read-only in-memory JSON formatting state.
#[derive(Debug, Clone)]
pub enum JsonPrettyState {
    NotJson,
    Raw,
    Formatting,
    Pretty(Arc<Document>),
    TooLarge,
    Error(String),
}

/// Event emitted to parent `GmtextApp` for status bar / sidebar / tab updates.
#[derive(Debug, Clone)]
pub enum TabSessionEvent {
    TitleOrStatusChanged,
    CopyFeedback {
        chars: usize,
        capped: bool,
    },
    OpenLocalFile {
        path: PathBuf,
        fragment: Option<String>,
    },
    OpenLocalDirectory(PathBuf),
    LocalLinkMissing(PathBuf),
    OpenImageLightbox {
        path: PathBuf,
        title: String,
        external_url: Option<String>,
    },
    OpenMermaidLightbox {
        diagram: Arc<crate::markdown::MermaidDiagram>,
        source: String,
    },
    ContextMenu {
        position: Point<Pixels>,
        has_selection: bool,
    },
    /// Background reopen failed; the caller shows the message.
    ReloadFailed(String),
    /// The tab needs a native Save As dialog before it can write.
    SaveAsRequested,
    /// A save finished; the shell updates recents and the manifest.
    SaveCompleted {
        path: PathBuf,
        unmappable: bool,
    },
    SaveFailed(String),
    /// Saving was blocked because the file changed on disk.
    SaveConflict,
    /// Draft or dirty state changed; the shell debounces a manifest flush.
    SessionDirty,
    /// The user asked to compare this tab with its saved disk version.
    CompareWithSavedRequested,
}

impl gpui::EventEmitter<TabSessionEvent> for TabSession {}

/// State and view for a single open document tab.
pub struct TabSession {
    doc: Arc<Document>,
    highlighter: Arc<ViewportHighlighter>,
    view_mode: MarkdownViewMode,
    md_state: MarkdownLoadState,
    text_viewport: Entity<TextViewport>,
    markdown_view: Entity<MarkdownView>,
    table_view: Entity<TableView>,
    table_state: TableLoadState,
    table_visible: bool,
    image_view: Entity<ImagePreviewView>,
    is_image_file: bool,
    is_svg_file: bool,
    image_preview_visible: bool,
    image_generation: u64,
    json_state: JsonPrettyState,
    json_pretty_visible: bool,
    json_generation: u64,
    search_bar: Entity<SearchBar>,
    editor: Option<Entity<EditorView>>,
    editor_search: Option<Entity<EditorSearchBar>>,
    session_store: SessionStore,
    tab_id: String,
    is_untitled: bool,
    dirty: bool,
    baseline: Option<DiskBaseline>,
    opened_text: Option<Arc<str>>,
    disk_conflict: Option<DiskConflictStatus>,
    conflict_check_pending: bool,
    edit_max_bytes: u64,
    trim_trailing_whitespace: bool,
    ensure_final_newline: bool,
    stats: TextStats,
    stats_generation: u64,
    draft_task: Option<Task<()>>,
    stats_task: Option<Task<()>>,
    md_live_task: Option<Task<()>>,
    git_base_text: Option<Arc<String>>,
    git_gutter_task: Option<Task<()>>,
    git_gutter_generation: u64,
    save_generation: u64,
    sync_guard: ScrollSyncGuard,
    sync_scroll_enabled: bool,
    md_huge_threshold_bytes: u64,
    locale: Locale,
    polling_active: bool,
    force_open_binary: bool,
    auto_reload: bool,
    externally_modified: bool,
    last_mtime: Option<SystemTime>,
    last_len: u64,
    pending_anchor: Option<String>,
    tail_follow: TailFollow,
    /// Bumped per reload so a stale background reopen is discarded.
    reload_generation: u64,
    /// A background reopen is in flight; the file watcher must not stack another.
    reload_pending: bool,
    /// Bumped per Markdown parse so stale background parses are discarded.
    md_generation: u64,
    /// Bumped per CSV/TSV parse so stale background parses are discarded.
    table_generation: u64,
    _subs: Vec<gpui::Subscription>,
}

impl Drop for TabSession {
    fn drop(&mut self) {
        self.doc.cancel_indexing();
    }
}

impl TabSession {
    pub fn new(
        doc: Arc<Document>,
        highlighter: Arc<ViewportHighlighter>,
        file_stamp: (Option<SystemTime>, u64),
        prefs: ViewerPrefs,
        bookmarks: SharedBookmarks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let base_dir = doc.path().parent().map(PathBuf::from);
        let (last_mtime, last_len) = file_stamp;

        let text_viewport = cx.new(|cx| {
            TextViewport::new(
                Arc::clone(&doc),
                Arc::clone(&highlighter),
                prefs.text_prefs(),
                bookmarks,
                cx,
            )
        });
        let markdown_view = cx.new(|cx| {
            MarkdownView::new(
                Arc::new(MarkdownDoc::default()),
                base_dir,
                prefs.markdown_prefs(),
                cx,
            )
        });
        let search_bar = cx.new(|cx| SearchBar::new(Arc::clone(&doc), prefs.locale, window, cx));
        let table_state = if delimiter_for_path(doc.path()).is_some() {
            if doc.file_size() > MAX_TABLE_BYTES as u64 {
                TableLoadState::TooLarge
            } else {
                TableLoadState::Loading
            }
        } else {
            TableLoadState::NotDelimited
        };
        let table_visible = matches!(table_state, TableLoadState::Loading);
        let table_view = cx.new(|cx| {
            TableView::new(
                Arc::new(TableData::default()),
                prefs.font_size,
                prefs.locale,
                cx,
            )
        });

        let image_view =
            cx.new(|cx| ImagePreviewView::new(doc.path().to_path_buf(), prefs.locale, cx));
        let is_image_file = is_standalone_image_path(doc.path());
        let is_svg_file = is_image_file && is_svg_path(doc.path());
        let image_preview_visible = is_image_file;
        let json_state = loaders::initial_json_state(&doc);

        let threshold_bytes = prefs.md_huge_threshold_mb.saturating_mul(1024 * 1024);
        let default_mode = match prefs.default_md_mode {
            DefaultMdMode::Source => MarkdownViewMode::Source,
            DefaultMdMode::Preview => MarkdownViewMode::Preview,
            DefaultMdMode::Split => MarkdownViewMode::Split,
        };
        let is_md = doc.is_markdown();
        let (view_mode, md_state) = if !is_md {
            (MarkdownViewMode::Source, MarkdownLoadState::NotMarkdown)
        } else if doc.file_size() > threshold_bytes {
            (MarkdownViewMode::Source, MarkdownLoadState::DeferredHuge)
        } else {
            (default_mode, MarkdownLoadState::Loading)
        };

        let edit_max_bytes = prefs.edit_max_file_mb.saturating_mul(1024 * 1024);
        let is_untitled = doc.is_untitled();
        let editable = is_untitled
            || (!doc.is_binary() && !is_image_file && doc.file_size() <= edit_max_bytes);

        let (editor, editor_search, opened_text) = if editable {
            let text = doc
                .full_text_if_within(edit_max_bytes as usize)
                .map(|text| normalize_to_lf(&text))
                .unwrap_or_default();
            let opened_text = (!is_untitled && text.len() <= crate::engine::diff::MAX_DIFF_BYTES)
                .then(|| Arc::from(text.as_str()));
            let language = if is_untitled {
                "plaintext"
            } else {
                language_for_path(doc.path())
            };
            let editor =
                cx.new(|cx| EditorView::new(&text, language, prefs.editor_prefs(), window, cx));
            let state = editor.read(cx).state().clone();
            let editor_search = cx.new(|cx| EditorSearchBar::new(state, prefs.locale, window, cx));
            (Some(editor), Some(editor_search), opened_text)
        } else {
            (None, None, None)
        };

        let baseline = if editable && !is_untitled {
            Some(DiskBaseline::from_bytes(doc.raw_bytes(), last_mtime))
        } else {
            None
        };

        let search_sub = cx.subscribe_in(&search_bar, window, Self::on_search_event);
        let md_sub = cx.subscribe_in(&markdown_view, window, Self::on_markdown_event);
        let table_sub = cx.subscribe_in(&table_view, window, Self::on_table_event);
        let img_sub = cx.subscribe_in(&image_view, window, Self::on_image_event);
        let mut subs = vec![search_sub, md_sub, table_sub, img_sub];
        if let Some(editor) = &editor {
            subs.push(cx.subscribe_in(editor, window, Self::on_editor_event));
        }
        if let Some(editor_search) = &editor_search {
            subs.push(cx.subscribe_in(editor_search, window, Self::on_editor_search_event));
        }
        let mut session = Self {
            doc,
            highlighter,
            view_mode,
            md_state,
            text_viewport,
            markdown_view,
            table_view,
            table_state,
            table_visible,
            image_view,
            is_image_file,
            is_svg_file,
            image_preview_visible,
            image_generation: 0,
            json_state,
            json_pretty_visible: false,
            json_generation: 0,
            search_bar,
            editor,
            editor_search,
            session_store: SessionStore::new_default(),
            tab_id: new_tab_id(),
            is_untitled,
            dirty: false,
            baseline,
            opened_text,
            disk_conflict: None,
            conflict_check_pending: false,
            edit_max_bytes,
            trim_trailing_whitespace: prefs.trim_trailing_whitespace,
            ensure_final_newline: prefs.ensure_final_newline,
            stats: TextStats::default(),
            stats_generation: 0,
            draft_task: None,
            stats_task: None,
            md_live_task: None,
            git_base_text: None,
            git_gutter_task: None,
            git_gutter_generation: 0,
            save_generation: 0,
            sync_guard: ScrollSyncGuard::default(),
            sync_scroll_enabled: prefs.sync_scroll_enabled,
            md_huge_threshold_bytes: threshold_bytes,
            locale: prefs.locale,
            polling_active: false,
            force_open_binary: false,
            auto_reload: false,
            externally_modified: false,
            last_mtime,
            last_len,
            pending_anchor: None,
            tail_follow: TailFollow::default(),
            reload_generation: 0,
            reload_pending: false,
            md_generation: 0,
            table_generation: 0,
            _subs: subs,
        };

        session.wire_callbacks(cx);
        if session.is_image_file {
            session.start_image_inspect(cx);
        }
        if matches!(session.table_state, TableLoadState::Loading) {
            session.start_table_parse(cx);
        }
        if matches!(session.md_state, MarkdownLoadState::Loading) {
            session.start_markdown_parse(cx);
        }
        session.ensure_background_poll(cx);
        session
    }

    fn wire_callbacks(&mut self, cx: &mut Context<Self>) {
        let self_entity = cx.entity().clone();
        self.text_viewport.update(cx, |tv, _| {
            let e1 = self_entity.clone();
            tv.set_on_copy_feedback(move |chars, capped, _, cx| {
                e1.update(cx, |_, cx| {
                    cx.emit(TabSessionEvent::CopyFeedback { chars, capped });
                });
            });

            let e2 = self_entity.clone();
            tv.set_on_scroll(move |top_line, _, cx| {
                e2.update(cx, |this, cx| {
                    this.on_source_scrolled(top_line, cx);
                });
            });

            let e3 = self_entity.clone();
            tv.set_on_active_line_change(move |_, _, cx| {
                e3.update(cx, |_, cx| {
                    cx.emit(TabSessionEvent::TitleOrStatusChanged);
                });
            });

            let e4 = self_entity.clone();
            tv.set_on_context_menu(move |position, has_selection, _, cx| {
                e4.update(cx, |_, cx| {
                    cx.emit(TabSessionEvent::ContextMenu {
                        position,
                        has_selection,
                    });
                });
            });

            let e5 = self_entity.clone();
            tv.set_on_bookmarks_changed(move |cx| {
                e5.update(cx, |_, cx| {
                    cx.emit(TabSessionEvent::TitleOrStatusChanged);
                });
            });
        });

        let self_entity2 = cx.entity().clone();
        self.markdown_view.update(cx, |mv, _| {
            mv.set_on_scroll(move |top_block, window, cx| {
                self_entity2.update(cx, |this, cx| {
                    this.on_preview_scrolled(top_block, window, cx);
                });
            });
        });
    }

    fn on_source_scrolled(&mut self, top_line: usize, cx: &mut Context<Self>) {
        if !self.sync_scroll_enabled || self.view_mode != MarkdownViewMode::Split {
            return;
        }
        if let MarkdownLoadState::Ready(md_doc) = &self.md_state {
            if !self.sync_guard.try_begin(SyncOrigin::Source) {
                return;
            }
            let physical = self.doc.physical_line(top_line);
            let target_block = source_line_to_block(&md_doc.blocks, physical);
            self.markdown_view.update(cx, |mv, cx| {
                mv.scroll_to_block(target_block, cx);
            });
        }
    }

    fn on_preview_scrolled(
        &mut self,
        top_block: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.sync_scroll_enabled || self.view_mode != MarkdownViewMode::Split {
            return;
        }
        if let MarkdownLoadState::Ready(md_doc) = &self.md_state {
            if !self.sync_guard.try_begin(SyncOrigin::Preview) {
                return;
            }
            let target_line = block_to_source_line(&md_doc.blocks, top_block);
            if let Some(editor) = &self.editor {
                editor.update(cx, |editor, cx| {
                    editor.jump_to_line(target_line, window, cx);
                });
            } else {
                let virtual_line = self.doc.first_virtual_line(target_line);
                self.text_viewport.update(cx, |tv, cx| {
                    tv.scroll_to_line(virtual_line, ScrollStrategy::Top, false, Some(window), cx);
                });
            }
        }
    }

    fn on_markdown_event(
        &mut self,
        _mv: &Entity<MarkdownView>,
        ev: &MarkdownViewEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            MarkdownViewEvent::OpenLocalFile { path, fragment } => {
                cx.emit(TabSessionEvent::OpenLocalFile {
                    path: path.clone(),
                    fragment: fragment.clone(),
                });
            }
            MarkdownViewEvent::OpenLocalDirectory(path) => {
                cx.emit(TabSessionEvent::OpenLocalDirectory(path.clone()));
            }
            MarkdownViewEvent::LocalLinkMissing(path) => {
                cx.emit(TabSessionEvent::LocalLinkMissing(path.clone()));
            }
            MarkdownViewEvent::CopyFeedback { chars } => {
                cx.emit(TabSessionEvent::CopyFeedback {
                    chars: *chars,
                    capped: false,
                });
            }
            MarkdownViewEvent::OpenImageLightbox {
                path,
                title,
                external_url,
            } => {
                cx.emit(TabSessionEvent::OpenImageLightbox {
                    path: path.clone(),
                    title: title.clone(),
                    external_url: external_url.clone(),
                });
            }
            MarkdownViewEvent::OpenMermaidLightbox { diagram, source } => {
                cx.emit(TabSessionEvent::OpenMermaidLightbox {
                    diagram: Arc::clone(diagram),
                    source: source.clone(),
                });
            }
            MarkdownViewEvent::ContextMenu {
                position,
                has_selection,
            } => {
                cx.emit(TabSessionEvent::ContextMenu {
                    position: *position,
                    has_selection: *has_selection,
                });
            }
        }
    }

    fn on_table_event(
        &mut self,
        _tv: &Entity<TableView>,
        ev: &TableViewEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            TableViewEvent::Copied(chars) => {
                cx.emit(TabSessionEvent::CopyFeedback {
                    chars: *chars,
                    capped: false,
                });
            }
        }
    }

    fn on_image_event(
        &mut self,
        _iv: &Entity<ImagePreviewView>,
        ev: &ImageViewEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            ImageViewEvent::OpenAsText => {
                self.image_preview_visible = false;
                self.force_open_binary = true;
                cx.emit(TabSessionEvent::TitleOrStatusChanged);
                cx.notify();
            }
        }
    }

    fn on_search_event(
        &mut self,
        _bar: &Entity<SearchBar>,
        ev: &SearchBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = self.search_bar.read(cx).query(cx);
        let case_sensitive = self.search_bar.read(cx).case_sensitive();
        let use_regex = self.search_bar.read(cx).use_regex();
        match ev {
            SearchBarEvent::FocusMatch(m) => {
                let job = self.search_bar.read(cx).job();
                let active = Some((m.line_idx, m.col_byte_start..m.col_byte_end));
                self.text_viewport.update(cx, |tv, cx| {
                    tv.set_search_state(job, active, cx);
                    tv.scroll_to_line(m.line_idx, ScrollStrategy::Center, false, Some(window), cx);
                });
                if let MarkdownLoadState::Ready(md_doc) = &self.md_state {
                    let physical = self.doc.physical_line(m.line_idx);
                    let block_idx = source_line_to_block(&md_doc.blocks, physical);
                    self.markdown_view.update(cx, |mv, cx| {
                        mv.set_search_highlight(
                            query.clone(),
                            case_sensitive,
                            use_regex,
                            Some(block_idx),
                            cx,
                        );
                        mv.scroll_to_block_for_search(block_idx, cx);
                    });
                }
                if self.is_table() {
                    let physical = self.doc.physical_line(m.line_idx);
                    let table_row = TableView::source_line_to_data_row(physical, true);
                    self.table_view.update(cx, |tv, cx| {
                        tv.set_search_highlight(
                            &query,
                            case_sensitive,
                            use_regex,
                            Some(table_row),
                            cx,
                        );
                        tv.scroll_to_row(table_row, cx);
                    });
                }
            }
            SearchBarEvent::ResultsUpdated => {
                let job = self.search_bar.read(cx).job();
                let active = self.search_bar.read(cx).active_match_coords();
                let active_physical = active
                    .as_ref()
                    .map(|(line, _)| self.doc.physical_line(*line));
                let active_block = active_physical.and_then(|physical| {
                    if let MarkdownLoadState::Ready(md_doc) = &self.md_state {
                        Some(source_line_to_block(&md_doc.blocks, physical))
                    } else {
                        None
                    }
                });
                self.text_viewport.update(cx, |tv, cx| {
                    tv.set_search_state(job, active, cx);
                });
                self.markdown_view.update(cx, |mv, cx| {
                    mv.set_search_highlight(
                        query.clone(),
                        case_sensitive,
                        use_regex,
                        active_block,
                        cx,
                    );
                });
                if self.is_table() {
                    let active_row =
                        active_physical.map(|p| TableView::source_line_to_data_row(p, true));
                    self.table_view.update(cx, |tv, cx| {
                        tv.set_search_highlight(&query, case_sensitive, use_regex, active_row, cx);
                    });
                }
                self.ensure_background_poll(cx);
            }
            SearchBarEvent::Closed => {
                self.text_viewport.update(cx, |tv, cx| {
                    tv.set_search_state(SearchJob::empty(), None, cx);
                });
                self.markdown_view.update(cx, |mv, cx| {
                    mv.set_search_highlight(String::new(), false, false, None, cx);
                });
                if self.is_table() {
                    self.table_view.update(cx, |tv, cx| {
                        tv.set_search_highlight("", false, false, None, cx);
                    });
                }
            }
        }
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
    }

    fn ensure_background_poll(&mut self, cx: &mut Context<Self>) {
        if self.polling_active {
            return;
        }
        let need_poll = !self.doc.is_indexing_complete() || self.search_bar.read(cx).is_running();
        if !need_poll {
            return;
        }
        self.polling_active = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let keep_going = this
                    .update(cx, |this, cx| {
                        let still_indexing = !this.doc.is_indexing_complete();
                        let still_searching = this.search_bar.read(cx).is_running();
                        if this.auto_reload {
                            let (next, jump) = this
                                .tail_follow
                                .on_poll(!still_indexing, this.doc.total_lines());
                            this.tail_follow = next;
                            if let Some(line) = jump {
                                this.text_viewport.update(cx, |tv, cx| {
                                    tv.scroll_to_line(
                                        line,
                                        ScrollStrategy::Bottom,
                                        false,
                                        None,
                                        cx,
                                    );
                                });
                            }
                        } else {
                            this.tail_follow = TailFollow::default();
                        }
                        this.text_viewport.update(cx, |_, cx| cx.notify());
                        this.search_bar.update(cx, |_, cx| cx.notify());
                        cx.emit(TabSessionEvent::TitleOrStatusChanged);
                        cx.notify();
                        if !still_indexing && !still_searching {
                            this.polling_active = false;
                            false
                        } else {
                            true
                        }
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn toggle_bookmark(&mut self, cx: &mut Context<Self>) {
        self.text_viewport
            .update(cx, |tv, cx| tv.toggle_bookmark(cx));
    }

    pub fn notify_bookmarks_changed(&mut self, cx: &mut Context<Self>) {
        self.text_viewport.update(cx, |_, cx| cx.notify());
    }

    pub fn next_bookmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text_viewport
            .update(cx, |tv, cx| tv.next_bookmark(window, cx));
    }

    pub fn prev_bookmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text_viewport
            .update(cx, |tv, cx| tv.prev_bookmark(window, cx));
    }

    pub fn document(&self) -> &Arc<Document> {
        &self.doc
    }

    pub fn language_name(&self) -> &'static str {
        self.highlighter.language_name()
    }

    pub fn set_language(&mut self, lang_name: &str, cx: &mut Context<Self>) {
        let new_hl = Arc::new(ViewportHighlighter::with_language_name(lang_name));
        self.highlighter = Arc::clone(&new_hl);
        self.text_viewport.update(cx, |tv, cx| {
            tv.set_highlighter(new_hl, cx);
        });
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| editor.set_language(lang_name, cx));
        }
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
        cx.notify();
    }

    pub fn restore_position(
        &mut self,
        line: usize,
        mode: Option<MarkdownViewMode>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(m) = mode
            && self.doc.is_markdown()
            && !matches!(self.md_state, MarkdownLoadState::DeferredHuge)
        {
            self.set_view_mode(m, cx);
        }
        if line > 0 {
            self.jump_to_line(line, window, cx);
        }
    }

    pub fn view_mode(&self) -> MarkdownViewMode {
        self.view_mode
    }

    pub fn is_auto_reload(&self) -> bool {
        self.auto_reload
    }

    pub fn toggle_auto_reload(&mut self, cx: &mut Context<Self>) {
        self.auto_reload = !self.auto_reload;
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
        cx.notify();
    }

    pub fn is_externally_modified(&self) -> bool {
        self.externally_modified
    }

    pub fn is_wrap_capped(&self, cx: &App) -> bool {
        self.text_viewport.read(cx).is_wrap_capped()
    }

    pub fn file_stamp(&self) -> (Option<SystemTime>, u64) {
        (self.last_mtime, self.last_len)
    }

    pub fn set_view_mode(&mut self, mode: MarkdownViewMode, cx: &mut Context<Self>) {
        self.view_mode = mode;
        if mode != MarkdownViewMode::Source {
            match &self.md_state {
                MarkdownLoadState::NotMarkdown | MarkdownLoadState::DeferredHuge => {
                    self.start_markdown_parse(cx);
                }
                _ => {}
            }
        }
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
        cx.notify();
    }

    pub fn toc_items(&self) -> Vec<TocItem> {
        match &self.md_state {
            MarkdownLoadState::Ready(md) => md.toc.clone(),
            _ => Vec::new(),
        }
    }

    pub fn jump_to_toc(&mut self, item: &TocItem, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| {
                editor.jump_to_line(item.source_line, window, cx);
            });
        } else {
            let virtual_line = self.doc.first_virtual_line(item.source_line);
            self.text_viewport.update(cx, |tv, cx| {
                tv.scroll_to_line(virtual_line, ScrollStrategy::Top, true, Some(window), cx);
            });
        }
        self.markdown_view.update(cx, |mv, cx| {
            mv.scroll_to_block(item.block_idx, cx);
        });
    }

    pub fn jump_to_line(
        &mut self,
        zero_based_line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.json_pretty_visible
            && let Some(editor) = &self.editor
        {
            editor.update(cx, |editor, cx| {
                editor.jump_to_line(zero_based_line, window, cx);
            });
        } else {
            self.text_viewport.update(cx, |tv, cx| {
                tv.scroll_to_line(
                    zero_based_line,
                    ScrollStrategy::Center,
                    true,
                    Some(window),
                    cx,
                );
            });
        }
        if let MarkdownLoadState::Ready(md) = &self.md_state {
            let block_idx = source_line_to_block(&md.blocks, zero_based_line);
            self.markdown_view.update(cx, |mv, cx| {
                mv.scroll_to_block(block_idx, cx);
            });
        }
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
    }

    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_image_file && self.image_preview_visible {
            return;
        }
        let prefer_editor = self.editor.is_some()
            && self.view_mode != MarkdownViewMode::Preview
            && !self.json_pretty_visible
            && !(self.is_table() && self.table_visible);
        if prefer_editor && self.open_editor_search(false, window, cx) {
            return;
        }
        let initial_query = if self.view_mode != MarkdownViewMode::Preview
            && !(self.is_table() && self.table_visible)
        {
            self.text_viewport.read(cx).selected_single_line_text()
        } else {
            None
        };
        self.search_bar
            .update(cx, |sb, cx| sb.open(initial_query, window, cx));
        cx.notify();
    }

    pub fn open_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_image_file && self.image_preview_visible {
            return;
        }
        let prefer_editor = self.editor.is_some()
            && self.view_mode != MarkdownViewMode::Preview
            && !self.json_pretty_visible
            && !(self.is_table() && self.table_visible);
        if prefer_editor && self.open_editor_search(true, window, cx) {
            return;
        }
        self.open_search(window, cx);
    }

    pub fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.close_editor_search(window, cx) {
            return true;
        }
        if self.search_bar.read(cx).is_visible() {
            self.search_bar.update(cx, |sb, cx| sb.close(cx));
            return true;
        }
        false
    }

    pub fn next_match(&mut self, cx: &mut Context<Self>) {
        if self.editor_search_visible(cx) {
            self.next_editor_match(cx);
        } else {
            self.search_bar.update(cx, |sb, cx| sb.next_match(cx));
        }
    }

    pub fn prev_match(&mut self, cx: &mut Context<Self>) {
        if self.editor_search_visible(cx) {
            self.prev_editor_match(cx);
        } else {
            self.search_bar.update(cx, |sb, cx| sb.prev_match(cx));
        }
    }

    pub fn copy_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_image_file && self.image_preview_visible {
            return;
        }
        if !self.json_pretty_visible && self.editor.is_some() {
            self.copy_editor_selection(cx);
            return;
        }
        if self.is_table() && self.table_visible {
            self.table_view.update(cx, |tv, cx| tv.copy_selection(cx));
            return;
        }
        if self.view_mode == MarkdownViewMode::Preview {
            self.markdown_view.update(cx, |mv, cx| {
                mv.copy_selection(cx);
            });
        } else {
            self.text_viewport.update(cx, |tv, cx| {
                tv.copy_selection(window, cx);
            });
        }
    }

    pub fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_image_file && self.image_preview_visible {
            return;
        }
        if !self.json_pretty_visible && self.editor.is_some() {
            self.select_all_editor(window, cx);
            return;
        }
        if self.is_table() && self.table_visible {
            self.table_view.update(cx, |tv, cx| tv.select_all(cx));
            return;
        }
        if self.view_mode == MarkdownViewMode::Preview {
            self.markdown_view
                .update(cx, |mv, cx| mv.select_all_text(cx));
        } else {
            self.text_viewport.update(cx, |tv, cx| {
                tv.select_all(cx);
            });
        }
    }

    pub fn set_encoding(&mut self, enc: TextEncoding, cx: &mut Context<Self>) {
        if self.doc.encoding() == enc {
            return;
        }
        self.doc.set_encoding(enc);
        self.highlighter.clear_cache();
        if self.json_pretty_visible || !matches!(self.json_state, JsonPrettyState::NotJson) {
            let was_pretty = self.json_pretty_visible;
            self.json_generation = self.json_generation.wrapping_add(1);
            self.json_pretty_visible = false;
            self.json_state = loaders::initial_json_state(&self.doc);
            if was_pretty {
                self.swap_text_document(Arc::clone(&self.doc), cx);
            }
        }
        self.text_viewport.update(cx, |tv, cx| {
            tv.clear_caches();
            cx.notify();
        });
        self.ensure_background_poll(cx);
        if self.doc.is_markdown() && !matches!(self.md_state, MarkdownLoadState::DeferredHuge) {
            self.start_markdown_parse(cx);
        }
        if self.table_available() {
            self.start_table_parse(cx);
        }
        self.search_bar.update(cx, |sb, cx| sb.rerun_if_visible(cx));
        if self.editor.is_some() {
            self.mark_dirty(cx);
        }
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
        cx.notify();
    }

    pub fn apply_preferences(
        &mut self,
        prefs: ViewerPrefs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale_changed = self.locale != prefs.locale;
        self.locale = prefs.locale;
        self.sync_scroll_enabled = prefs.sync_scroll_enabled;
        self.md_huge_threshold_bytes = prefs.md_huge_threshold_mb.saturating_mul(1024 * 1024);
        self.trim_trailing_whitespace = prefs.trim_trailing_whitespace;
        self.ensure_final_newline = prefs.ensure_final_newline;

        self.text_viewport.update(cx, |tv, cx| {
            tv.set_preferences(prefs.text_prefs(), cx);
        });
        self.markdown_view.update(cx, |mv, cx| {
            mv.set_preferences(prefs.markdown_prefs(), cx);
        });
        if locale_changed {
            self.search_bar.update(cx, |sb, cx| {
                sb.set_locale(prefs.locale, window, cx);
            });
            self.image_view.update(cx, |iv, cx| {
                iv.set_locale(prefs.locale, cx);
            });
        }
        self.table_view.update(cx, |tv, cx| {
            tv.set_font_size(prefs.font_size, cx);
            if locale_changed {
                tv.set_locale(prefs.locale, cx);
            }
        });
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| {
                editor.set_preferences(prefs.editor_prefs(), window, cx);
            });
        }
        if locale_changed && let Some(search) = &self.editor_search {
            search.update(cx, |search, cx| search.set_locale(prefs.locale, window, cx));
        }
        cx.notify();
    }

    pub fn active_line(&self, cx: &App) -> usize {
        if !self.json_pretty_visible
            && let Some(editor) = &self.editor
        {
            return editor.read(cx).cursor_position(cx).0;
        }
        self.text_viewport.read(cx).active_line()
    }

    pub fn displayed_total_lines(&self, cx: &App) -> usize {
        if self.json_pretty_visible
            && let JsonPrettyState::Pretty(pretty) = &self.json_state
        {
            return pretty.total_lines();
        }
        if let Some(editor) = &self.editor {
            return editor.read(cx).line_count(cx);
        }
        self.doc.total_lines()
    }
}

/// Keeps the viewport pinned to the growing end of a file while indexing is unfinished.
///
/// Opening or reloading only indexes the first 4 MB synchronously. Scrolling to
/// `total_lines()` at that moment stops at the indexed prefix. While this is
/// active, later polls jump again until the real end is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct TailFollow {
    active: bool,
}

impl TailFollow {
    fn on_reload(indexing_complete: bool) -> Self {
        Self {
            active: !indexing_complete,
        }
    }

    fn on_poll(self, indexing_complete: bool, total_lines: usize) -> (Self, Option<usize>) {
        if !self.active || total_lines == 0 {
            return (Self { active: false }, None);
        }
        (
            Self {
                active: !indexing_complete,
            },
            Some(total_lines - 1),
        )
    }
}

pub fn read_file_stamp(path: &std::path::Path, fallback_len: u64) -> (Option<SystemTime>, u64) {
    match fs::metadata(path) {
        Ok(m) => (m.modified().ok(), m.len()),
        Err(_) => (None, fallback_len),
    }
}

#[cfg(test)]
mod tests {
    use super::{AppConfig, TailFollow, ViewerPrefs};

    #[test]
    fn viewer_prefs_follow_the_config() {
        let config = AppConfig {
            font_size: 17.0,
            word_wrap: false,
            sync_scroll: false,
            load_remote_images: true,
            md_max_width: 900,
            md_huge_threshold_mb: 7,
            default_line_ending: super::DefaultLineEnding::Lf,
            trim_trailing_whitespace: true,
            ensure_final_newline: true,
            ..AppConfig::default()
        };
        let prefs = ViewerPrefs::from_config(&config);
        assert_eq!(prefs.font_size, 17.0);
        assert!(!prefs.word_wrap);
        assert!(!prefs.sync_scroll_enabled);
        assert!(prefs.load_remote_images);
        assert_eq!(prefs.md_max_width, 900);
        assert_eq!(prefs.md_huge_threshold_mb, 7);
        assert_eq!(prefs.default_line_ending, super::DefaultLineEnding::Lf);
        assert!(prefs.trim_trailing_whitespace);
        assert!(prefs.ensure_final_newline);
        assert_eq!(prefs.text_prefs().line_height_ratio, config.line_height);
        assert_eq!(prefs.markdown_prefs().max_width, 900);
    }

    #[test]
    fn tail_follow_waits_for_the_real_end() {
        let follow = TailFollow::on_reload(false);
        assert!(follow.active);
        let (follow, jump) = follow.on_poll(false, 100);
        assert_eq!(jump, Some(99));
        assert!(follow.active);
        let (follow, jump) = follow.on_poll(true, 5_000);
        assert_eq!(jump, Some(4_999));
        assert!(!follow.active);
        let (_, jump) = follow.on_poll(true, 5_000);
        assert_eq!(jump, None);

        let done = TailFollow::on_reload(true);
        assert!(!done.active);
        assert_eq!(done.on_poll(true, 10).1, None);
    }
}
