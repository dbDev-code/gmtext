//! Hot-exit persistence, session restore and close confirmation.

use super::*;
use crate::ui::document::tab_session::TabSession;

impl GmtextApp {
    pub(super) fn tab_by_id(&self, cx: &App, tab_id: &str) -> Option<&Entity<TabSession>> {
        self.tabs
            .iter()
            .find(|entry| {
                entry
                    .session()
                    .is_some_and(|session| session.read(cx).tab_id() == tab_id)
            })
            .and_then(|entry| entry.session())
    }

    pub(super) fn all_tab_ids(&self, cx: &App) -> Vec<String> {
        self.tabs.iter().map(|entry| entry.tab_id(cx)).collect()
    }

    pub(super) fn any_dirty(&self, cx: &App) -> bool {
        self.tabs.iter().any(|entry| entry.is_dirty(cx))
    }

    pub(super) fn build_manifest(&self, cx: &App) -> SessionManifest {
        let mut tabs = Vec::new();
        for entry in &self.tabs {
            match &entry.content {
                TabContent::Document(session) => {
                    if let Some(tab) = session.read(cx).persisted_tab(cx) {
                        tabs.push(tab);
                    }
                }
                TabContent::Diff(view) => {
                    if !view.read(cx).is_git_diff() {
                        tabs.push(view.read(cx).persisted_tab());
                    }
                }
            }
        }
        SessionManifest {
            version: crate::session::SESSION_SCHEMA_VERSION,
            active_tab: self.active_tab,
            next_untitled_seq: self.next_untitled_seq,
            tabs,
        }
    }

    /// Blocking flush used at window close. The process is exiting, so a short
    /// synchronous write is safer than racing a background task.
    pub(super) fn persist_hot_exit_sync(&self, cx: &App) {
        for entry in &self.tabs {
            match &entry.content {
                TabContent::Document(session) => {
                    let session = session.read(cx);
                    if session.is_dirty() || session.is_untitled() {
                        session.write_draft_sync(cx);
                    }
                }
                TabContent::Diff(view) => {
                    if !view.read(cx).is_git_diff() {
                        view.read(cx).write_drafts(&self.session_store);
                    }
                }
            }
        }
        if let Err(err) = self.session_store.save_manifest(&self.build_manifest(cx)) {
            tracing::warn!("Failed to persist hot-exit manifest: {err}");
        }
    }

    /// Non-blocking manifest and Diff-draft flush for UI responsiveness.
    pub(super) fn persist_hot_exit_async(&self, cx: &App) {
        let store = self.session_store.clone();
        let manifest = self.build_manifest(cx);
        let mut diff_drafts = Vec::new();
        for entry in &self.tabs {
            if let TabContent::Diff(view) = &entry.content
                && !view.read(cx).is_git_diff()
            {
                let (lid, lbody, rid, rbody) = view.read(cx).draft_bodies();
                diff_drafts.push((lid, lbody));
                diff_drafts.push((rid, rbody));
            }
        }
        cx.background_executor()
            .spawn(async move {
                for (id, body) in diff_drafts {
                    if let Err(err) = store.write_draft(&id, &body) {
                        tracing::warn!("Failed to write diff draft {id}: {err}");
                    }
                }
                if let Err(err) = store.save_manifest(&manifest) {
                    tracing::warn!("Failed to flush hot-exit manifest: {err}");
                }
            })
            .detach();
    }

    /// Debounced manifest + draft flush while the user edits.
    pub(super) fn schedule_hot_exit(&mut self, cx: &mut Context<Self>) {
        if !self.config.hot_exit {
            return;
        }
        self.hot_exit_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(800))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.persist_hot_exit_async(cx);
                cx.notify();
            });
        }));
    }

    pub(super) fn request_close_ids(
        &mut self,
        tab_ids: Vec<String>,
        quit_after: bool,
        cx: &mut Context<Self>,
    ) {
        let dirty = tab_ids.iter().any(|id| {
            self.tab_by_id(cx, id)
                .is_some_and(|session| session.read(cx).is_dirty())
        });
        if !dirty {
            self.close_ids_now(&tab_ids, quit_after, cx);
            return;
        }
        self.pending_close = Some(PendingClose {
            tab_ids,
            quit_after,
            saving_id: None,
        });
        cx.notify();
    }

    pub(super) fn close_ids_now(
        &mut self,
        tab_ids: &[String],
        quit_after: bool,
        cx: &mut Context<Self>,
    ) {
        if tab_ids.is_empty() {
            if quit_after {
                cx.quit();
            }
            return;
        }
        if !tab_ids.is_empty() {
            let store = self.session_store.clone();
            let rm_ids = tab_ids.to_vec();
            cx.background_executor()
                .spawn(async move {
                    for id in &rm_ids {
                        store.remove_draft(id);
                        store.remove_draft(&format!("{id}-left"));
                        store.remove_draft(&format!("{id}-right"));
                    }
                })
                .detach();
        }
        let active_id = self
            .active_tab
            .and_then(|index| self.tabs.get(index))
            .map(|entry| entry.tab_id(cx));
        self.tabs
            .retain(|entry| !tab_ids.contains(&entry.tab_id(cx)));
        self.pending_close = None;
        self.close_after_save = None;
        if self.tabs.is_empty() {
            self.active_tab = None;
        } else if let Some(active_id) = active_id
            && let Some(index) = self
                .tabs
                .iter()
                .position(|entry| entry.tab_id(cx) == active_id)
        {
            self.active_tab = Some(index);
        } else if let Some(active) = self.active_tab {
            self.active_tab = Some(active.min(self.tabs.len() - 1));
        }
        if self.config.hot_exit {
            self.persist_hot_exit_async(cx);
        }
        self.sync_sidebar_toc(cx);
        cx.notify();
        if quit_after {
            cx.quit();
        }
    }

    pub(super) fn confirm_close_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_close.clone() else {
            return;
        };
        let Some(dirty_id) = pending
            .tab_ids
            .iter()
            .find(|id| {
                self.tab_by_id(cx, id)
                    .is_some_and(|session| session.read(cx).is_dirty())
            })
            .cloned()
        else {
            self.close_ids_now(&pending.tab_ids, pending.quit_after, cx);
            return;
        };
        let Some(tab) = self.tab_by_id(cx, &dirty_id).cloned() else {
            self.close_ids_now(&pending.tab_ids, pending.quit_after, cx);
            return;
        };
        self.pending_close = None;
        self.close_after_save = Some(PendingClose {
            tab_ids: pending.tab_ids,
            quit_after: pending.quit_after,
            saving_id: Some(dirty_id),
        });
        if tab.read(cx).is_untitled() {
            self.open_save_as_dialog(tab, window, cx);
        } else {
            tab.update(cx, |session, cx| {
                session.save(window, cx);
            });
        }
        cx.notify();
    }

    pub(super) fn confirm_close_discard(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_close.take() else {
            return;
        };
        for id in &pending.tab_ids {
            if let Some(tab) = self.tab_by_id(cx, id) {
                tab.update(cx, |session, _| session.discard_draft());
            }
        }
        self.close_ids_now(&pending.tab_ids, pending.quit_after, cx);
    }

    pub(super) fn confirm_close_cancel(&mut self, cx: &mut Context<Self>) {
        self.pending_close = None;
        self.close_after_save = None;
        cx.notify();
    }

    pub(super) fn finish_close_after_save(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.close_after_save.take() else {
            return;
        };
        let mut remaining = pending.tab_ids.clone();
        if let Some(saved_id) = pending.saving_id.as_ref() {
            remaining.retain(|id| id != saved_id);
            self.close_ids_now(std::slice::from_ref(saved_id), false, cx);
        }
        let dirty_remaining = remaining.iter().any(|id| {
            self.tab_by_id(cx, id)
                .is_some_and(|session| session.read(cx).is_dirty())
        });
        if dirty_remaining {
            self.pending_close = Some(PendingClose {
                tab_ids: remaining,
                quit_after: pending.quit_after,
                saving_id: None,
            });
            cx.notify();
        } else if !remaining.is_empty() {
            self.close_ids_now(&remaining, pending.quit_after, cx);
        } else if pending.quit_after {
            cx.quit();
        }
    }

    pub(super) fn restore_hot_exit_session(
        &mut self,
        manifest: SessionManifest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let store = self.session_store.clone();
        let target_active = manifest.active_tab;
        let next_untitled_seq = manifest.next_untitled_seq;
        cx.spawn_in(window, async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let mut out = Vec::new();
                    for persisted in manifest.tabs {
                        match persisted.kind.clone() {
                            PersistedTabKind::File { path, baseline } => {
                                let draft = if persisted.dirty {
                                    store.read_draft(&persisted.id).ok().flatten()
                                } else {
                                    None
                                };
                                match Document::open(&path) {
                                    Ok(doc) => {
                                        let stamp =
                                            crate::ui::document::tab_session::read_file_stamp(
                                                doc.path(),
                                                doc.file_size(),
                                            );
                                        let conflict = baseline.as_ref().map(|baseline| {
                                            SessionStore::check_disk_conflict(&path, baseline)
                                        });
                                        let highlighter =
                                            Arc::new(ViewportHighlighter::for_document(&doc));
                                        out.push(RestoredTab::Document {
                                            doc,
                                            highlighter,
                                            stamp,
                                            persisted,
                                            draft,
                                            conflict,
                                        });
                                    }
                                    Err(_) => {
                                        // Keep a dirty draft alive even if the file vanished.
                                        // Saving later recreates the original path.
                                        let Some(draft) = draft else {
                                            continue;
                                        };
                                        let doc = Document::from_bytes(
                                            path.clone(),
                                            draft.as_bytes().to_vec(),
                                        );
                                        doc.set_encoding(persisted.encoding);
                                        let stamp = (None, doc.file_size());
                                        let highlighter =
                                            Arc::new(ViewportHighlighter::for_document(&doc));
                                        out.push(RestoredTab::Document {
                                            doc,
                                            highlighter,
                                            stamp,
                                            persisted,
                                            draft: Some(draft),
                                            conflict: Some(DiskConflictStatus::DeletedOnDisk),
                                        });
                                    }
                                }
                            }
                            PersistedTabKind::Untitled { title } => {
                                let draft = store
                                    .read_draft(&persisted.id)
                                    .ok()
                                    .flatten()
                                    .unwrap_or_default();
                                let doc = Document::new_untitled(title, &draft);
                                let stamp = (None, doc.file_size());
                                let highlighter = Arc::new(ViewportHighlighter::for_document(&doc));
                                out.push(RestoredTab::Document {
                                    doc,
                                    highlighter,
                                    stamp,
                                    persisted,
                                    draft: Some(draft),
                                    conflict: None,
                                });
                            }
                            PersistedTabKind::Diff {
                                left_label,
                                right_label,
                                left_draft_id,
                                right_draft_id,
                                ..
                            } => {
                                let left_text = left_draft_id
                                    .and_then(|id| store.read_draft(&id).ok().flatten())
                                    .unwrap_or_default();
                                let right_text = right_draft_id
                                    .and_then(|id| store.read_draft(&id).ok().flatten())
                                    .unwrap_or_default();
                                out.push(RestoredTab::Diff {
                                    persisted,
                                    left_label,
                                    right_label,
                                    left_text,
                                    right_text,
                                });
                            }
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
                let mut active_ids = std::collections::HashSet::new();
                for restored in loaded {
                    match restored {
                        RestoredTab::Document {
                            doc,
                            highlighter,
                            stamp,
                            persisted,
                            draft,
                            conflict,
                        } => {
                            let is_untitled =
                                matches!(persisted.kind, PersistedTabKind::Untitled { .. });
                            let baseline = match &persisted.kind {
                                PersistedTabKind::File { baseline, .. } => baseline.clone(),
                                _ => None,
                            };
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
                            let mode = persisted.view_mode.map(|mode| match mode {
                                DefaultMdMode::Source => MarkdownViewMode::Source,
                                DefaultMdMode::Preview => MarkdownViewMode::Preview,
                                DefaultMdMode::Split => MarkdownViewMode::Split,
                            });
                            let dirty = if is_untitled {
                                draft.as_deref().is_some_and(|text| !text.is_empty())
                            } else {
                                draft.is_some() && persisted.dirty
                            };
                            session.update(cx, |session, cx| {
                                session.adopt_identity(persisted.id.clone(), baseline);
                                session.apply_restored_state(
                                    draft.as_deref(),
                                    dirty,
                                    match &persisted.kind {
                                        PersistedTabKind::File { baseline, .. } => baseline.clone(),
                                        _ => None,
                                    },
                                    conflict,
                                    persisted.line_ending,
                                    mode,
                                    persisted.active_line,
                                    persisted.active_col,
                                    window,
                                    cx,
                                );
                            });
                            active_ids.insert(persisted.id.clone());
                            let sub = cx.subscribe_in(&session, window, Self::on_tab_event);
                            this.tabs.push(TabEntry::document(session, sub));
                        }
                        RestoredTab::Diff {
                            persisted,
                            left_label,
                            right_label,
                            left_text,
                            right_text,
                        } => {
                            let (title, is_scratch) = match &persisted.kind {
                                PersistedTabKind::Diff {
                                    title, is_scratch, ..
                                } => (title.clone(), *is_scratch),
                                _ => (String::new(), false),
                            };
                            let diff_prefs = DiffPrefs::from_config(&this.config);
                            let view = if is_scratch {
                                cx.new(|cx| {
                                    DiffView::new_scratch_with_texts(
                                        title, left_text, right_text, diff_prefs, window, cx,
                                    )
                                })
                            } else {
                                cx.new(|cx| {
                                    DiffView::new_two_sources(
                                        title,
                                        left_label,
                                        right_label,
                                        left_text,
                                        right_text,
                                        diff_prefs,
                                        cx,
                                    )
                                })
                            };
                            let id = persisted.id.clone();
                            view.update(cx, |view, _| view.adopt_tab_id(id.clone()));
                            active_ids.insert(id.clone());
                            active_ids.insert(format!("{id}-left"));
                            active_ids.insert(format!("{id}-right"));
                            this.tabs.push(TabEntry::diff(view));
                        }
                    }
                }
                this.session_store.prune_orphan_drafts(&active_ids);
                this.next_untitled_seq = next_untitled_seq.max(1);
                if !this.tabs.is_empty() {
                    let index = target_active
                        .unwrap_or(0)
                        .min(this.tabs.len().saturating_sub(1));
                    this.active_tab = Some(index);
                    this.focus_active_tab(window, cx);
                    this.sync_sidebar_toc(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
