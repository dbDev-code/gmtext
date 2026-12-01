//! Per-tab document session managing text engine, background MD parsing,
//! view mode switching, floating search bar, split-view scroll sync,
//! binary-file guard, and external change / tail monitoring.

use std::fs;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gpui::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement, Pixels, Point, Render,
    ScrollStrategy, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_kit_assets::IconName as LucideIcon;

use crate::bookmarks::SharedBookmarks;
use crate::config::{AppConfig, DefaultMdMode};
use crate::engine::delimited::{MAX_TABLE_BYTES, TableData, delimiter_for_path, parse_delimited};
use crate::engine::{Document, SearchJob, TextEncoding, ViewportHighlighter, mapped_file_shrank};
use crate::i18n::{Locale, strings};
use crate::markdown::{
    MarkdownDoc, MarkdownViewMode, ScrollSyncGuard, SyncOrigin, TocItem, block_to_source_line,
    parse_markdown, source_line_to_block,
};
use crate::ui::markdown_view::{MarkdownPrefs, MarkdownView, MarkdownViewEvent};
use crate::ui::search_bar::{SearchBar, SearchBarEvent};
use crate::ui::split_view::render_split_view;
use crate::ui::table_view::TableView;
use crate::ui::text_viewport::{TextViewport, TextViewportPrefs};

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
}

impl gpui::EventEmitter<TabSessionEvent> for TabSession {}

/// Snapshot of user viewer preferences applied to a tab session.
#[derive(Debug, Clone, Copy)]
pub struct ViewerPrefs {
    pub font_size: f32,
    pub line_height: f32,
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    pub sync_scroll_enabled: bool,
    pub default_md_mode: DefaultMdMode,
    pub load_remote_images: bool,
    pub md_huge_threshold_mb: u64,
    pub md_max_width: u32,
    pub locale: Locale,
}

impl ViewerPrefs {
    /// The one place that maps app settings onto what a tab actually reads.
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            font_size: config.font_size,
            line_height: config.line_height,
            word_wrap: config.word_wrap,
            show_line_numbers: config.show_line_numbers,
            sync_scroll_enabled: config.sync_scroll,
            default_md_mode: config.default_md_mode,
            load_remote_images: config.load_remote_images,
            md_huge_threshold_mb: config.md_huge_threshold_mb,
            md_max_width: config.md_max_width,
            locale: config.locale,
        }
    }

    fn text_prefs(self) -> TextViewportPrefs {
        TextViewportPrefs {
            font_size: self.font_size,
            line_height_ratio: self.line_height,
            word_wrap: self.word_wrap,
            show_line_numbers: self.show_line_numbers,
            locale: self.locale,
        }
    }

    fn markdown_prefs(self) -> MarkdownPrefs {
        MarkdownPrefs {
            font_size: self.font_size,
            line_height: self.line_height,
            max_width: self.md_max_width,
            locale: self.locale,
            load_remote_images: self.load_remote_images,
        }
    }
}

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
    search_bar: Entity<SearchBar>,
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
    _subs: Vec<gpui::Subscription>,
}

impl TabSession {
    pub fn new(
        doc: Arc<Document>,
        prefs: ViewerPrefs,
        bookmarks: SharedBookmarks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let highlighter = Arc::new(ViewportHighlighter::for_document(&doc));
        let base_dir = doc.path().parent().map(PathBuf::from);
        let (last_mtime, last_len) = read_file_stamp(doc.path(), doc.file_size());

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

        let search_sub = cx.subscribe_in(&search_bar, window, Self::on_search_event);
        let md_sub = cx.subscribe_in(&markdown_view, window, Self::on_markdown_event);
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
            search_bar,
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
            _subs: vec![search_sub, md_sub],
        };

        session.wire_callbacks(cx);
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
            let virtual_line = self.doc.first_virtual_line(target_line);
            self.text_viewport.update(cx, |tv, cx| {
                tv.scroll_to_line(virtual_line, ScrollStrategy::Top, false, Some(window), cx);
            });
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
                            query,
                            case_sensitive,
                            use_regex,
                            Some(block_idx),
                            cx,
                        );
                        mv.scroll_to_block(block_idx, cx);
                    });
                }
            }
            SearchBarEvent::ResultsUpdated => {
                let job = self.search_bar.read(cx).job();
                let active = self.search_bar.read(cx).active_match_coords();
                let active_block = active.as_ref().and_then(|(line, _)| {
                    if let MarkdownLoadState::Ready(md_doc) = &self.md_state {
                        let physical = self.doc.physical_line(*line);
                        Some(source_line_to_block(&md_doc.blocks, physical))
                    } else {
                        None
                    }
                });
                self.text_viewport.update(cx, |tv, cx| {
                    tv.set_search_state(job, active, cx);
                });
                self.markdown_view.update(cx, |mv, cx| {
                    mv.set_search_highlight(query, case_sensitive, use_regex, active_block, cx);
                });
                self.ensure_background_poll(cx);
            }
            SearchBarEvent::Closed => {
                self.text_viewport.update(cx, |tv, cx| {
                    tv.set_search_state(SearchJob::empty(), None, cx);
                });
                self.markdown_view.update(cx, |mv, cx| {
                    mv.set_search_highlight(String::new(), false, false, None, cx);
                });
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

    fn refresh_table_state(&mut self, cx: &mut Context<Self>) {
        if delimiter_for_path(self.doc.path()).is_none() {
            self.table_state = TableLoadState::NotDelimited;
            self.table_visible = false;
            return;
        }
        if self.doc.file_size() > MAX_TABLE_BYTES as u64 {
            self.table_state = TableLoadState::TooLarge;
            self.table_visible = false;
            return;
        }
        self.table_state = TableLoadState::Loading;
        self.table_visible = true;
        self.start_table_parse(cx);
    }

    /// Parses a CSV / TSV file off the UI thread. Files above the cap stay in source view.
    fn start_table_parse(&mut self, cx: &mut Context<Self>) {
        let doc = Arc::clone(&self.doc);
        let Some(delimiter) = delimiter_for_path(doc.path()) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let parsed = cx
                .background_executor()
                .spawn(async move {
                    doc.full_text_if_within(MAX_TABLE_BYTES)
                        .map(|text| parse_delimited(&text, delimiter))
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                match parsed {
                    Some(data) => {
                        this.table_view
                            .update(cx, |tv, cx| tv.set_data(Arc::new(data), cx));
                        this.table_state = TableLoadState::Ready;
                    }
                    None => {
                        this.table_state = TableLoadState::TooLarge;
                        this.table_visible = false;
                    }
                }
                cx.emit(TabSessionEvent::TitleOrStatusChanged);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_bookmark(&mut self, cx: &mut Context<Self>) {
        self.text_viewport
            .update(cx, |tv, cx| tv.toggle_bookmark(cx));
    }

    pub fn next_bookmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text_viewport
            .update(cx, |tv, cx| tv.next_bookmark(window, cx));
    }

    pub fn prev_bookmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text_viewport
            .update(cx, |tv, cx| tv.prev_bookmark(window, cx));
    }

    pub fn is_table(&self) -> bool {
        self.table_state != TableLoadState::NotDelimited
    }
    /// Loading or ready: the table/source toggle is meaningful.
    pub fn table_available(&self) -> bool {
        matches!(
            self.table_state,
            TableLoadState::Loading | TableLoadState::Ready
        )
    }

    pub fn table_visible(&self) -> bool {
        self.table_visible
    }

    pub fn set_table_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if !self.table_available() || self.table_visible == visible {
            return;
        }
        self.table_visible = visible;
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
        cx.notify();
    }

    pub fn start_markdown_parse(&mut self, cx: &mut Context<Self>) {
        self.md_state = MarkdownLoadState::Loading;
        let doc = Arc::clone(&self.doc);
        let base_dir = doc.path().parent().map(PathBuf::from);
        cx.spawn(async move |this, cx| {
            let parsed = cx
                .background_executor()
                .spawn(async move {
                    let text = doc.full_text_if_within(128 * 1024 * 1024);
                    match text {
                        Some(raw) => {
                            let parent = doc.path().parent().map(std::path::PathBuf::from);
                            let result =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    parse_markdown(&raw, parent.as_deref())
                                }));
                            match result {
                                Ok(doc) => Ok(Arc::new(doc)),
                                Err(_) => {
                                    Err("Markdown preview stopped after an internal parser error"
                                        .to_string())
                                }
                            }
                        }
                        None => Err("File exceeds 128 MB Markdown preview cap".to_string()),
                    }
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                match parsed {
                    Ok(md_doc) => {
                        this.markdown_view.update(cx, |mv, cx| {
                            mv.set_document(Arc::clone(&md_doc), base_dir, cx);
                        });
                        this.md_state = MarkdownLoadState::Ready(md_doc);
                    }
                    Err(err) => {
                        this.md_state = MarkdownLoadState::Error(err);
                    }
                }
                this.apply_pending_anchor(cx);
                cx.emit(TabSessionEvent::TitleOrStatusChanged);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn reveal_anchor(&mut self, fragment: &str, cx: &mut Context<Self>) {
        let fragment = fragment.trim();
        if fragment.is_empty() {
            return;
        }
        self.pending_anchor = Some(fragment.to_string());
        if !self.doc.is_markdown() {
            self.pending_anchor = None;
            return;
        }
        if matches!(
            self.md_state,
            MarkdownLoadState::DeferredHuge | MarkdownLoadState::NotMarkdown
        ) {
            self.start_markdown_parse(cx);
            return;
        }
        self.apply_pending_anchor(cx);
    }

    fn apply_pending_anchor(&mut self, cx: &mut Context<Self>) {
        let Some(fragment) = self.pending_anchor.clone() else {
            return;
        };
        let MarkdownLoadState::Ready(md) = &self.md_state else {
            return;
        };
        let slug_hit = md.toc.iter().find(|item| {
            item.anchor.eq_ignore_ascii_case(&fragment)
                || item.title.eq_ignore_ascii_case(&fragment)
                || crate::markdown::normalize_heading_slug(&item.anchor)
                    .eq_ignore_ascii_case(&crate::markdown::normalize_heading_slug(&fragment))
                || crate::markdown::normalize_heading_slug(&item.title)
                    .eq_ignore_ascii_case(&crate::markdown::normalize_heading_slug(&fragment))
        });
        let Some(item) = slug_hit.cloned() else {
            self.pending_anchor = None;
            return;
        };
        self.pending_anchor = None;
        self.text_viewport.update(cx, |tv, cx| {
            tv.scroll_to_line(item.source_line, ScrollStrategy::Top, true, None, cx);
        });
        self.markdown_view.update(cx, |mv, cx| {
            mv.scroll_to_block(item.block_idx, cx);
        });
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

    pub fn on_external_metadata(
        &mut self,
        new_mtime: Option<SystemTime>,
        new_len: u64,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        if new_mtime == self.last_mtime && new_len == self.last_len {
            return Ok(());
        }
        // A truncated mmap can SIGBUS the process the next time a line is read.
        // Reload before that read, even when tail-follow is off.
        if mapped_file_shrank(self.doc.is_mapped(), self.doc.file_size(), new_len) {
            // A truncated mmap can SIGBUS on the next line read: this reload must
            // win over any in-flight reopen, so clear the guard and bump the generation.
            self.reload_pending = false;
            return self.reload_from_disk_with_tail(self.auto_reload, false, cx);
        }
        if self.auto_reload {
            self.reload_from_disk_with_tail(true, false, cx)?;
        } else if !self.externally_modified {
            self.externally_modified = true;
            cx.emit(TabSessionEvent::TitleOrStatusChanged);
            cx.notify();
        }
        Ok(())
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
        let virtual_line = self.doc.first_virtual_line(item.source_line);
        self.text_viewport.update(cx, |tv, cx| {
            tv.scroll_to_line(virtual_line, ScrollStrategy::Top, true, Some(window), cx);
        });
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
        self.text_viewport.update(cx, |tv, cx| {
            tv.scroll_to_line(
                zero_based_line,
                ScrollStrategy::Center,
                true,
                Some(window),
                cx,
            );
        });
        if let MarkdownLoadState::Ready(md) = &self.md_state {
            let block_idx = source_line_to_block(&md.blocks, zero_based_line);
            self.markdown_view.update(cx, |mv, cx| {
                mv.scroll_to_block(block_idx, cx);
            });
        }
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
    }

    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_bar.update(cx, |sb, cx| sb.open(window, cx));
        cx.notify();
    }

    pub fn close_search(&mut self, cx: &mut Context<Self>) -> bool {
        if self.search_bar.read(cx).is_visible() {
            self.search_bar.update(cx, |sb, cx| sb.close(cx));
            return true;
        }
        false
    }

    pub fn next_match(&mut self, cx: &mut Context<Self>) {
        self.search_bar.update(cx, |sb, cx| sb.next_match(cx));
    }

    pub fn prev_match(&mut self, cx: &mut Context<Self>) {
        self.search_bar.update(cx, |sb, cx| sb.prev_match(cx));
    }

    pub fn copy_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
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
        self.text_viewport.update(cx, |tv, cx| {
            tv.clear_caches();
            cx.notify();
        });
        self.ensure_background_poll(cx);
        if self.doc.is_markdown() && !matches!(self.md_state, MarkdownLoadState::DeferredHuge) {
            self.start_markdown_parse(cx);
        }
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
        cx.notify();
    }

    pub fn reload_from_disk(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        self.reload_from_disk_with_tail(false, true, cx)
    }

    /// Reopens the file on the background executor; the result is applied when it lands.
    fn reload_from_disk_with_tail(
        &mut self,
        tail_to_bottom: bool,
        announce_errors: bool,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        if !announce_errors && self.reload_pending {
            // The in-flight reopen will refresh the stamp; a second one would only cancel it.
            return Ok(());
        }
        self.reload_generation = self.reload_generation.wrapping_add(1);
        let generation = self.reload_generation;
        self.reload_pending = true;
        let path = self.doc.path().to_path_buf();
        cx.spawn(async move |this, cx| {
            let opened = cx
                .background_executor()
                .spawn(async move {
                    let doc = Document::open(&path)?;
                    let (mtime, len) = read_file_stamp(doc.path(), doc.file_size());
                    let highlighter = Arc::new(ViewportHighlighter::for_document(&doc));
                    Ok::<_, anyhow::Error>((doc, highlighter, mtime, len))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.reload_generation != generation {
                    return;
                }
                match opened {
                    Ok((doc, highlighter, mtime, len)) => {
                        this.apply_reloaded_doc(doc, highlighter, mtime, len, tail_to_bottom, cx);
                    }
                    Err(err) => {
                        // The watcher retries every 1.5 s; only a manual reload explains itself.
                        this.reload_pending = false;
                        this.externally_modified = true;
                        if announce_errors {
                            cx.emit(TabSessionEvent::ReloadFailed(err.to_string()));
                        }
                        cx.emit(TabSessionEvent::TitleOrStatusChanged);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        Ok(())
    }

    fn apply_reloaded_doc(
        &mut self,
        new_doc: Arc<Document>,
        new_hl: Arc<ViewportHighlighter>,
        mtime: Option<SystemTime>,
        len: u64,
        tail_to_bottom: bool,
        cx: &mut Context<Self>,
    ) {
        self.reload_pending = false;
        self.last_mtime = mtime;
        self.last_len = len;
        self.externally_modified = false;
        self.force_open_binary = false;

        self.doc = new_doc;
        self.highlighter = new_hl;
        self.tail_follow = if tail_to_bottom {
            TailFollow::on_reload(self.doc.is_indexing_complete())
        } else {
            TailFollow::default()
        };
        self.text_viewport.update(cx, |tv, cx| {
            tv.set_document(Arc::clone(&self.doc), Arc::clone(&self.highlighter), cx);
            if tail_to_bottom {
                let last = self.doc.total_lines().saturating_sub(1);
                tv.scroll_to_line(last, ScrollStrategy::Bottom, false, None, cx);
            }
        });
        self.search_bar.update(cx, |sb, cx| {
            sb.set_document(Arc::clone(&self.doc), cx);
        });
        if self.doc.is_markdown() {
            if self.doc.file_size() > self.md_huge_threshold_bytes {
                self.md_state = MarkdownLoadState::DeferredHuge;
            } else {
                self.start_markdown_parse(cx);
            }
        }
        self.refresh_table_state(cx);
        self.ensure_background_poll(cx);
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
        }
        self.table_view.update(cx, |tv, cx| {
            tv.set_font_size(prefs.font_size, cx);
            if locale_changed {
                tv.set_locale(prefs.locale, cx);
            }
        });
        cx.notify();
    }

    pub fn active_line(&self, cx: &App) -> usize {
        self.text_viewport.read(cx).active_line()
    }
}

impl Render for TabSession {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = strings(self.locale);
        let colors = cx.theme().colors;

        if self.doc.is_binary() && !self.force_open_binary {
            return div()
                .size_full()
                .bg(colors.background)
                .flex()
                .items_center()
                .justify_center()
                .p_8()
                .child(
                    div()
                        .w(px(440.0))
                        .p_6()
                        .rounded_xl()
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.popover)
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_3()
                        .text_center()
                        .child(
                            div()
                                .p_3()
                                .rounded_full()
                                .bg(colors.warning.opacity(0.16))
                                .text_color(colors.warning)
                                .child(
                                    gpui_component::Icon::new(LucideIcon::TriangleAlert).large(),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(16.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(colors.foreground)
                                .child(s.binary_file_title),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(colors.muted_foreground)
                                .child(format!(
                                    "{} ({} bytes)",
                                    self.doc.file_name(),
                                    self.doc.file_size()
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(colors.muted_foreground)
                                .child(s.binary_file_desc),
                        )
                        .child(
                            div().pt_2().child(
                                Button::new("binary-open-anyway")
                                    .small()
                                    .outline()
                                    .label(s.binary_open_anyway)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.force_open_binary = true;
                                        cx.notify();
                                    })),
                            ),
                        ),
                )
                .into_any_element();
        }

        let show_huge_banner = matches!(self.md_state, MarkdownLoadState::DeferredHuge);
        let is_md_loading = matches!(self.md_state, MarkdownLoadState::Loading)
            && self.view_mode != MarkdownViewMode::Source;
        let md_error = match &self.md_state {
            MarkdownLoadState::Error(msg) => Some(msg.clone()),
            _ => None,
        };

        let body: gpui::AnyElement = if self.is_table() && self.table_visible {
            self.table_view.clone().into_any_element()
        } else {
            match self.view_mode {
                MarkdownViewMode::Source => self.text_viewport.clone().into_any_element(),
                MarkdownViewMode::Preview => self.markdown_view.clone().into_any_element(),
                MarkdownViewMode::Split => render_split_view(
                    ("split-pane", cx.entity_id().as_u64()),
                    &self.text_viewport,
                    &self.markdown_view,
                    window,
                    cx,
                ),
            }
        };

        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .when(show_huge_banner, |d| {
                d.child(
                    div()
                        .w_full()
                        .px_4()
                        .py_1p5()
                        .bg(colors.warning.opacity(0.14))
                        .border_b_1()
                        .border_color(colors.warning.opacity(0.4))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(colors.foreground)
                                .child(s.huge_md_notice),
                        )
                        .child(
                            Button::new("force-md-preview")
                                .xsmall()
                                .primary()
                                .icon(LucideIcon::Eye)
                                .label(s.huge_md_force_render)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.view_mode = MarkdownViewMode::Preview;
                                    this.start_markdown_parse(cx);
                                    cx.emit(TabSessionEvent::TitleOrStatusChanged);
                                })),
                        ),
                )
            })
            .when(is_md_loading, |d| {
                d.child(
                    div()
                        .w_full()
                        .px_4()
                        .py_1()
                        .bg(colors.info.opacity(0.14))
                        .border_b_1()
                        .border_color(colors.info.opacity(0.35))
                        .text_size(px(12.0))
                        .text_color(colors.foreground)
                        .child(s.md_parsing),
                )
            })
            .when_some(md_error, |d, err| {
                d.child(
                    div()
                        .w_full()
                        .px_4()
                        .py_1()
                        .bg(colors.danger.opacity(0.14))
                        .border_b_1()
                        .border_color(colors.danger.opacity(0.4))
                        .text_size(px(12.0))
                        .text_color(colors.danger)
                        .child(format!("{}: {}", s.md_parse_error, err)),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .child(body)
                    .when(self.search_bar.read(cx).is_visible(), |d| {
                        d.child(
                            div()
                                .absolute()
                                .top_3()
                                .right_5()
                                .child(self.search_bar.clone()),
                        )
                    }),
            )
            .into_any_element()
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

fn read_file_stamp(path: &std::path::Path, fallback_len: u64) -> (Option<SystemTime>, u64) {
    match fs::metadata(path) {
        Ok(m) => (m.modified().ok(), m.len()),
        Err(_) => (None, fallback_len),
    }
}

#[allow(dead_code)]
fn _unused_range(_: Range<usize>) {}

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
            ..AppConfig::default()
        };
        let prefs = ViewerPrefs::from_config(&config);
        assert_eq!(prefs.font_size, 17.0);
        assert!(!prefs.word_wrap);
        assert!(!prefs.sync_scroll_enabled);
        assert!(prefs.load_remote_images);
        assert_eq!(prefs.md_max_width, 900);
        assert_eq!(prefs.md_huge_threshold_mb, 7);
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
