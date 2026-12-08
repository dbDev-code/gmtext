//! Editable-engine glue: dirty tracking, drafts, saving, hot-exit snapshots and
//! external-conflict handling.

use super::*;

impl TabSession {
    pub fn new_untitled(
        title: impl Into<String>,
        initial_text: &str,
        prefs: ViewerPrefs,
        bookmarks: SharedBookmarks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let doc = Document::new_untitled(title, initial_text);
        if initial_text.is_empty() {
            doc.set_line_ending(prefs.default_line_ending.resolve());
        }
        let highlighter = Arc::new(ViewportHighlighter::for_document(&doc));
        let stamp = (None, doc.file_size());
        let mut session = Self::new(doc, highlighter, stamp, prefs, bookmarks, window, cx);
        session.dirty = !initial_text.is_empty();
        session.refresh_stats(cx);
        session
    }

    pub fn is_editable(&self) -> bool {
        self.editor.is_some()
    }

    pub fn focus_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| editor.focus(window, cx));
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn opened_text(&self) -> Option<Arc<str>> {
        self.opened_text.clone()
    }

    pub fn changed_since_open(&self, cx: &App) -> bool {
        if self.dirty {
            return true;
        }
        let Some(orig) = &self.opened_text else {
            return false;
        };
        self.editor
            .as_ref()
            .is_some_and(|editor| !editor.read(cx).matches_str(orig, cx))
    }

    pub fn is_untitled(&self) -> bool {
        self.is_untitled
    }

    pub fn tab_id(&self) -> &str {
        &self.tab_id
    }

    /// Adopts a persisted identity after a hot-exit restore.
    pub fn adopt_identity(&mut self, tab_id: String, baseline: Option<DiskBaseline>) {
        self.tab_id = tab_id;
        self.baseline = baseline;
    }

    pub fn discard_draft(&mut self) {
        self.session_store.remove_draft(&self.tab_id);
        self.dirty = false;
    }

    pub fn line_ending(&self) -> LineEnding {
        self.doc.line_ending()
    }

    pub fn set_line_ending(&mut self, line_ending: LineEnding, cx: &mut Context<Self>) {
        if self.doc.line_ending() == line_ending {
            return;
        }
        self.doc.set_line_ending(line_ending);
        self.mark_dirty(cx);
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
        cx.notify();
    }

    pub fn toggle_line_ending(&mut self, cx: &mut Context<Self>) {
        let next = self.doc.line_ending().next();
        self.set_line_ending(next, cx);
    }

    pub fn stats(&self) -> TextStats {
        self.stats
    }

    pub fn is_read_only_huge(&self) -> bool {
        self.editor.is_none()
            && !self.is_image_file
            && !self.doc.is_binary()
            && self.doc.file_size() > self.edit_max_bytes
    }

    pub fn editor_text(&self, cx: &App) -> Option<String> {
        self.editor
            .as_ref()
            .map(|editor| editor.read(cx).current_text(cx))
    }

    pub(super) fn on_editor_event(
        &mut self,
        _editor: &Entity<EditorView>,
        event: &EditorViewEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            EditorViewEvent::ContentChanged => {
                self.mark_dirty(cx);
                self.refresh_stats_debounced(cx);
                self.schedule_draft(cx);
                if self.doc.is_markdown() && self.view_mode != MarkdownViewMode::Source {
                    self.schedule_markdown_live(cx);
                }
                if self.git_base_text.is_some() {
                    self.recompute_git_gutter(cx);
                }
                cx.emit(TabSessionEvent::SessionDirty);
                cx.emit(TabSessionEvent::TitleOrStatusChanged);
                cx.notify();
            }
            EditorViewEvent::CursorMoved { line } => {
                if self.doc.is_markdown()
                    && self.view_mode == MarkdownViewMode::Split
                    && self.sync_scroll_enabled
                    && let MarkdownLoadState::Ready(md_doc) = &self.md_state
                {
                    let block = source_line_to_block(&md_doc.blocks, *line);
                    self.markdown_view.update(cx, |view, cx| {
                        view.scroll_to_block(block, cx);
                    });
                }
                cx.emit(TabSessionEvent::TitleOrStatusChanged);
            }
        }
    }

    pub(super) fn on_editor_search_event(
        &mut self,
        _search: &Entity<EditorSearchBar>,
        event: &EditorSearchEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, EditorSearchEvent::Edited) {
            self.mark_dirty(cx);
            self.refresh_stats_debounced(cx);
            self.schedule_draft(cx);
            if self.doc.is_markdown() && self.view_mode != MarkdownViewMode::Source {
                self.schedule_markdown_live(cx);
            }
            cx.emit(TabSessionEvent::SessionDirty);
            cx.emit(TabSessionEvent::TitleOrStatusChanged);
            cx.notify();
        }
    }

    pub(super) fn mark_dirty(&mut self, cx: &mut Context<Self>) {
        if !self.dirty {
            self.dirty = true;
            cx.emit(TabSessionEvent::SessionDirty);
        }
    }

    pub(super) fn refresh_stats(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            let text = editor.read(cx).current_text(cx);
            self.stats = compute_text_stats(&text);
        }
    }

    fn refresh_stats_debounced(&mut self, cx: &mut Context<Self>) {
        if self.editor.is_none() {
            return;
        }
        self.stats_generation = self.stats_generation.wrapping_add(1);
        let generation = self.stats_generation;
        self.stats_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let text = this
                .update(cx, |this, cx| {
                    if this.stats_generation != generation {
                        return None;
                    }
                    this.editor_text(cx)
                })
                .ok()
                .flatten();
            let Some(text) = text else {
                return;
            };
            let stats = cx
                .background_executor()
                .spawn(async move { compute_text_stats(&text) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.stats_generation != generation {
                    return;
                }
                this.stats = stats;
                cx.emit(TabSessionEvent::TitleOrStatusChanged);
                cx.notify();
            });
        }));
    }

    fn schedule_markdown_live(&mut self, cx: &mut Context<Self>) {
        self.md_live_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.editor.is_some() {
                    this.start_markdown_parse(cx);
                }
            });
        }));
    }

    fn schedule_draft(&mut self, cx: &mut Context<Self>) {
        self.draft_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(800))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.write_draft_now(cx);
            });
        }));
    }

    /// Writes the current buffer to the draft store when dirty or untitled.
    pub fn write_draft_now(&mut self, cx: &mut Context<Self>) {
        let Some(text) = self.draft_text(cx) else {
            return;
        };
        let store = self.session_store.clone();
        let id = self.tab_id.clone();
        cx.background_executor()
            .spawn(async move {
                if let Err(err) = store.write_draft(&id, &text) {
                    tracing::warn!("Failed to write draft {id}: {err}");
                }
            })
            .detach();
    }

    /// Synchronous flush used while the process is closing.
    pub fn write_draft_sync(&self, cx: &App) {
        let Some(text) = self.draft_text(cx) else {
            return;
        };
        if let Err(err) = self.session_store.write_draft(&self.tab_id, &text) {
            tracing::warn!("Failed to flush draft {}: {err}", self.tab_id);
        }
    }

    pub fn draft_text(&self, cx: &App) -> Option<String> {
        if !self.dirty && !self.is_untitled {
            return None;
        }
        self.editor_text(cx)
    }

    pub fn persisted_tab(&self, cx: &App) -> Option<PersistedTab> {
        let (active_line, active_col) = if let Some(editor) = &self.editor {
            editor.read(cx).cursor_position(cx)
        } else {
            (self.text_viewport.read(cx).active_line(), 0)
        };
        let kind = if self.is_untitled {
            PersistedTabKind::Untitled {
                title: self.doc.file_name().to_owned(),
            }
        } else {
            PersistedTabKind::File {
                path: self.doc.path().to_path_buf(),
                baseline: self.baseline.clone(),
            }
        };
        let view_mode = if self.doc.is_markdown() {
            Some(match self.view_mode {
                MarkdownViewMode::Source => DefaultMdMode::Source,
                MarkdownViewMode::Preview => DefaultMdMode::Preview,
                MarkdownViewMode::Split => DefaultMdMode::Split,
            })
        } else {
            None
        };
        Some(PersistedTab {
            id: self.tab_id.clone(),
            kind,
            dirty: self.dirty,
            encoding: self.doc.encoding(),
            line_ending: self.doc.line_ending(),
            active_line,
            active_col,
            view_mode,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_restored_state(
        &mut self,
        draft: Option<&str>,
        dirty: bool,
        baseline: Option<DiskBaseline>,
        conflict: Option<DiskConflictStatus>,
        line_ending: LineEnding,
        view_mode: Option<MarkdownViewMode>,
        active_line: usize,
        active_col: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let (Some(editor), Some(draft)) = (&self.editor, draft) {
            editor.update(cx, |editor, cx| {
                editor.set_text_silent(draft, window, cx);
            });
        }
        self.doc.set_line_ending(line_ending);
        self.dirty = dirty;
        self.baseline = baseline;
        self.disk_conflict = conflict;
        self.refresh_stats(cx);
        if self.git_base_text.is_some() {
            self.recompute_git_gutter(cx);
        }
        if let Some(mode) = view_mode
            && self.doc.is_markdown()
        {
            self.set_view_mode(mode, cx);
        }
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| {
                editor.jump_to_line(active_line, window, cx);
                let _ = active_col;
            });
        }
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
        cx.notify();
    }

    pub fn open_editor_search(
        &mut self,
        replace_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(search) = self.editor_search.clone() else {
            return false;
        };
        let initial = self
            .editor
            .as_ref()
            .and_then(|editor| editor.read(cx).selected_text(cx));
        search.update(cx, |search, cx| {
            search.open(initial, replace_mode, window, cx);
        });
        cx.notify();
        true
    }

    pub fn close_editor_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(search) = self.editor_search.clone() else {
            return false;
        };
        if !search.read(cx).is_visible() {
            return false;
        }
        search.update(cx, |search, cx| search.close(window, cx));
        true
    }

    pub fn editor_search_visible(&self, cx: &App) -> bool {
        self.editor_search
            .as_ref()
            .is_some_and(|search| search.read(cx).is_visible())
    }

    pub fn next_editor_match(&mut self, cx: &mut Context<Self>) {
        if let Some(search) = &self.editor_search {
            search.update(cx, |search, cx| search.next_match(cx));
        }
    }

    pub fn prev_editor_match(&mut self, cx: &mut Context<Self>) {
        if let Some(search) = &self.editor_search {
            search.update(cx, |search, cx| search.prev_match(cx));
        }
    }

    pub fn copy_editor_selection(&mut self, cx: &mut Context<Self>) {
        let Some(text) = self
            .editor
            .as_ref()
            .and_then(|editor| editor.read(cx).selected_text(cx))
        else {
            return;
        };
        let chars = text.chars().count();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        cx.emit(TabSessionEvent::CopyFeedback {
            chars,
            capped: false,
        });
    }

    pub fn select_all_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| {
                editor.state().update(cx, |state, cx| {
                    state.select_all(window, cx);
                });
            });
        }
    }

    /// Applies a hunk restore from a diff tab as one undoable edit.
    pub fn apply_diff_revert(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else {
            return;
        };
        editor.update(cx, |editor, cx| {
            editor.replace_text_undoable(&text, window, cx);
        });
        self.mark_dirty(cx);
        self.refresh_stats_debounced(cx);
        self.schedule_draft(cx);
        if self.doc.is_markdown() && self.view_mode != MarkdownViewMode::Source {
            self.schedule_markdown_live(cx);
        }
        if self.git_base_text.is_some() {
            self.recompute_git_gutter(cx);
        }
        cx.emit(TabSessionEvent::SessionDirty);
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
        cx.notify();
    }

    pub fn set_git_base_text(&mut self, base: Option<Arc<String>>, cx: &mut Context<Self>) {
        if self.git_base_text == base {
            return;
        }
        self.git_base_text = base;
        if self.git_base_text.is_none() {
            self.git_gutter_task = None;
            self.git_gutter_generation = self.git_gutter_generation.wrapping_add(1);
            if let Some(editor) = &self.editor {
                editor.update(cx, |editor, cx| {
                    editor.set_git_gutter_marks(Vec::new(), cx);
                });
            }
            return;
        }
        self.recompute_git_gutter(cx);
    }

    pub fn recompute_git_gutter(&mut self, cx: &mut Context<Self>) {
        let (Some(editor), Some(base)) = (&self.editor, &self.git_base_text) else {
            return;
        };
        let current = normalize_to_lf(&editor.read(cx).current_text(cx));
        let base = Arc::clone(base);
        self.git_gutter_generation = self.git_gutter_generation.wrapping_add(1);
        let generation = self.git_gutter_generation;
        self.git_gutter_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let marks = cx
                .background_executor()
                .spawn(async move { crate::git::compute_gutter_marks(&base, &current) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.git_gutter_generation != generation {
                    return;
                }
                if let Some(editor) = &this.editor {
                    editor.update(cx, |editor, cx| {
                        editor.set_git_gutter_marks(marks, cx);
                    });
                }
            });
        }));
    }

    pub fn refresh_git_gutter_theme(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| {
                editor.reapply_git_gutter_colors(cx);
            });
        }
    }

    /// Discards the buffer back to the saved disk text.
    pub fn reset_to_saved(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else {
            return;
        };
        editor.update(cx, |editor, cx| {
            editor.set_text_silent(&normalize_to_lf(&text), window, cx);
        });
        self.session_store.remove_draft(&self.tab_id);
        self.dirty = false;
        self.disk_conflict = None;
        self.externally_modified = false;
        self.refresh_stats(cx);
        if self.doc.is_markdown() {
            self.start_markdown_parse(cx);
        }
        if self.git_base_text.is_some() {
            self.recompute_git_gutter(cx);
        }
        cx.emit(TabSessionEvent::SessionDirty);
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
        cx.notify();
    }

    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.editor.is_none() {
            return false;
        }
        if self.is_untitled || self.doc.path().as_os_str().is_empty() {
            cx.emit(TabSessionEvent::SaveAsRequested);
            return false;
        }
        if self.disk_conflict.is_some() {
            cx.emit(TabSessionEvent::SaveConflict);
            return false;
        }
        self.start_save(self.doc.path().to_path_buf(), false, window, cx);
        true
    }

    pub fn save_overwriting_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_none() || self.doc.path().as_os_str().is_empty() {
            return;
        }
        self.start_save(self.doc.path().to_path_buf(), true, window, cx);
    }

    pub fn save_to_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_none() {
            return;
        }
        self.start_save(path, true, window, cx);
    }

    fn start_save(
        &mut self,
        path: PathBuf,
        replace_existing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(raw_text) = self.editor_text(cx) else {
            return;
        };
        let text = apply_save_hygiene(
            &raw_text,
            self.trim_trailing_whitespace,
            self.ensure_final_newline,
        );
        if text != raw_text {
            if let Some(editor) = &self.editor {
                editor.update(cx, |editor, cx| {
                    editor.set_text_silent_preserving_cursor(&text, window, cx);
                });
            }
            self.refresh_stats(cx);
            if self.doc.is_markdown() && self.view_mode != MarkdownViewMode::Source {
                self.schedule_markdown_live(cx);
            }
        }
        let encoding = self.doc.encoding();
        let line_ending = self.doc.line_ending();
        self.save_generation = self.save_generation.wrapping_add(1);
        let generation = self.save_generation;
        if !replace_existing {
            self.disk_conflict = None;
        }

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let (bytes, unmappable) = encode_for_save(&text, encoding, line_ending);
                    atomic_write_file(&path, &bytes)?;
                    let doc = Document::open(&path)?;
                    let baseline = DiskBaseline::capture(&path)?;
                    let highlighter = Arc::new(ViewportHighlighter::for_document(&doc));
                    let stamp = read_file_stamp(doc.path(), doc.file_size());
                    Ok::<_, anyhow::Error>((doc, highlighter, baseline, stamp, unmappable))
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                if this.save_generation != generation {
                    return;
                }
                match result {
                    Ok((doc, highlighter, baseline, stamp, unmappable)) => {
                        this.session_store.remove_draft(&this.tab_id);
                        this.is_untitled = false;
                        this.dirty = false;
                        this.disk_conflict = None;
                        this.externally_modified = false;
                        this.baseline = Some(baseline);
                        this.last_mtime = stamp.0;
                        this.last_len = stamp.1;
                        this.doc = Arc::clone(&doc);
                        this.highlighter = Arc::clone(&highlighter);
                        this.text_viewport.update(cx, |viewport, cx| {
                            viewport.set_document(Arc::clone(&doc), Arc::clone(&highlighter), cx);
                        });
                        this.search_bar.update(cx, |search, cx| {
                            search.set_document(Arc::clone(&doc), cx);
                        });
                        if let Some(editor) = &this.editor {
                            let language = language_for_path(this.doc.path());
                            editor.update(cx, |editor, cx| {
                                editor.set_language(language, cx);
                            });
                        }
                        if this.doc.is_markdown() {
                            this.start_markdown_parse(cx);
                        }
                        this.refresh_table_state(cx);
                        let path = this.doc.path().to_path_buf();
                        cx.emit(TabSessionEvent::SaveCompleted { path, unmappable });
                        cx.emit(TabSessionEvent::SessionDirty);
                        cx.emit(TabSessionEvent::TitleOrStatusChanged);
                        cx.notify();
                    }
                    Err(err) => {
                        cx.emit(TabSessionEvent::SaveFailed(err.to_string()));
                        cx.emit(TabSessionEvent::TitleOrStatusChanged);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Replaces the buffer with the current disk contents without keeping undo.
    pub fn discard_and_reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_none() || self.doc.path().as_os_str().is_empty() {
            return;
        }
        let path = self.doc.path().to_path_buf();
        let max_bytes = self.edit_max_bytes as usize;
        self.reload_generation = self.reload_generation.wrapping_add(1);
        let generation = self.reload_generation;
        cx.spawn_in(window, async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let doc = Document::open(&path)?;
                    let text = doc.full_text_if_within(max_bytes);
                    let baseline = DiskBaseline::capture(&path)?;
                    let highlighter = Arc::new(ViewportHighlighter::for_document(&doc));
                    let stamp = read_file_stamp(doc.path(), doc.file_size());
                    Ok::<_, anyhow::Error>((doc, text, baseline, highlighter, stamp))
                })
                .await;

            let _ = this.update_in(cx, |this, window, cx| {
                if this.reload_generation != generation {
                    return;
                }
                match loaded {
                    Ok((doc, text, baseline, highlighter, stamp)) => {
                        if let Some(editor) = &this.editor
                            && let Some(text) = text.as_deref()
                        {
                            let normalized = normalize_to_lf(text);
                            this.opened_text = (!this.is_untitled
                                && normalized.len() <= crate::engine::diff::MAX_DIFF_BYTES)
                                .then(|| Arc::from(normalized.as_str()));
                            editor.update(cx, |editor, cx| {
                                editor.set_text_silent(&normalized, window, cx);
                            });
                        }
                        this.session_store.remove_draft(&this.tab_id);
                        this.doc = Arc::clone(&doc);
                        this.highlighter = Arc::clone(&highlighter);
                        this.baseline = Some(baseline);
                        this.last_mtime = stamp.0;
                        this.last_len = stamp.1;
                        this.dirty = false;
                        this.disk_conflict = None;
                        this.externally_modified = false;
                        this.refresh_stats(cx);
                        this.text_viewport.update(cx, |viewport, cx| {
                            viewport.set_document(Arc::clone(&doc), highlighter.clone(), cx);
                        });
                        this.search_bar.update(cx, |search, cx| {
                            search.set_document(Arc::clone(&doc), cx);
                        });
                        if this.doc.is_markdown() {
                            this.start_markdown_parse(cx);
                        }
                        if this.git_base_text.is_some() {
                            this.recompute_git_gutter(cx);
                        }
                        cx.emit(TabSessionEvent::SessionDirty);
                        cx.emit(TabSessionEvent::TitleOrStatusChanged);
                        cx.notify();
                    }
                    Err(err) => {
                        cx.emit(TabSessionEvent::ReloadFailed(err.to_string()));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn check_conflict_in_background(
        &mut self,
        new_mtime: Option<SystemTime>,
        cx: &mut Context<Self>,
    ) {
        if self.conflict_check_pending {
            return;
        }
        let (Some(path), Some(baseline)) = (
            (!self.doc.path().as_os_str().is_empty()).then(|| self.doc.path().to_path_buf()),
            self.baseline.clone(),
        ) else {
            return;
        };
        self.conflict_check_pending = true;
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move { SessionStore::check_disk_conflict(&path, &baseline) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.conflict_check_pending = false;
                match status {
                    DiskConflictStatus::Unchanged => {
                        this.last_mtime = new_mtime;
                        this.externally_modified = false;
                        this.disk_conflict = None;
                    }
                    other => {
                        this.disk_conflict = Some(other);
                        this.externally_modified = true;
                    }
                }
                cx.emit(TabSessionEvent::SessionDirty);
                cx.emit(TabSessionEvent::TitleOrStatusChanged);
                cx.notify();
            });
        })
        .detach();
    }
}
