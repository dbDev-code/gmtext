//! Git repository polling, Git diff tab orchestration, gutter diff base loading,
//! and stage / unstage / discard / hunk-revert actions.

use gmtext::git::{
    GitChangeKind, GitFileChange, GitFileDiffPayload, GitRepoStatus, discard_file, load_file_diff,
    load_head_text_for_gutter, load_repo_snapshot, stage_all, stage_file, unstage_all,
    unstage_file, write_reverted_file_atomic,
};

use super::*;

impl GmtextApp {
    pub(super) fn start_git_poller(&mut self, cx: &mut Context<Self>) {
        self.git_poll_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let keep_going = this
                    .update(cx, |app, cx| {
                        if !app.git_refresh_in_flight && app.git_probe_folder(cx).is_some() {
                            app.refresh_git_status(cx);
                        }
                    })
                    .is_ok();
                if !keep_going {
                    break;
                }
            }
        }));
    }

    fn git_probe_folder(&self, cx: &App) -> Option<PathBuf> {
        if let Some(folder) = &self.config.recent_folder
            && folder.is_dir()
        {
            return Some(folder.clone());
        }
        self.active_session()
            .map(|s| s.read(cx))
            .filter(|s| !s.is_untitled())
            .and_then(|s| s.document().path().parent().map(Path::to_path_buf))
    }

    fn known_repo_root(&self) -> Option<&Path> {
        match &self.git_status {
            GitRepoStatus::Ready(snap) => Some(snap.repo_root.as_path()),
            _ => None,
        }
    }

    pub(super) fn refresh_git_status(&mut self, cx: &mut Context<Self>) {
        if self.git_refresh_in_flight {
            return;
        }
        let Some(probe) = self.git_probe_folder(cx) else {
            if self.git_status != GitRepoStatus::NotInRepo {
                self.git_status = GitRepoStatus::NotInRepo;
                self.sidebar
                    .update(cx, |sb, cx| sb.set_git_status(GitRepoStatus::NotInRepo, cx));
            }
            return;
        };
        self.git_refresh_in_flight = true;
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move { load_repo_snapshot(&probe) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.git_refresh_in_flight = false;
                let changed = this.git_status != status;
                if changed {
                    this.git_status = status.clone();
                    this.sidebar
                        .update(cx, |sb, cx| sb.set_git_status(status, cx));
                }
                this.refresh_active_tab_git_gutter(cx);
                this.refresh_active_git_diff_silent(cx);
            });
        })
        .detach();
    }

    pub(super) fn refresh_active_tab_git_gutter(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.active_session().cloned() else {
            return;
        };
        let (path, editable_disk) = {
            let s = session.read(cx);
            (
                s.document().path().to_path_buf(),
                s.is_editable() && !s.is_untitled() && s.document().path().is_file(),
            )
        };
        if !editable_disk {
            return;
        }
        let known_root = self.known_repo_root().map(Path::to_path_buf);
        cx.spawn(async move |this, cx| {
            let base = cx
                .background_executor()
                .spawn(async move { load_head_text_for_gutter(&path, known_root.as_deref()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.active_session() == Some(&session) {
                    session.update(cx, |sess, cx| {
                        sess.set_git_base_text(base.map(Arc::new), cx);
                    });
                }
            });
        })
        .detach();
    }

    pub(super) fn refresh_git_gutters_for_theme(&self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            if let Some(session) = tab.session() {
                session.update(cx, |sess, cx| sess.refresh_git_gutter_theme(cx));
            }
        }
    }

    pub(super) fn open_git_diff(
        &mut self,
        file: GitFileChange,
        pinned: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repo_root) = self.known_repo_root().map(Path::to_path_buf) else {
            return;
        };
        let rel = file.rel_path.clone();
        let section = file.section;
        let kind = file.kind;
        let orig = file.orig_path.clone();
        let root_bg = repo_root.clone();

        cx.spawn_in(window, async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(
                    async move { load_file_diff(&root_bg, &rel, section, kind, orig.as_deref()) },
                )
                .await;
            let _ = this.update_in(cx, |this, window, cx| match loaded {
                Ok(payload) => {
                    this.apply_loaded_git_diff(repo_root, file, payload, pinned, window, cx);
                }
                Err(err) => {
                    let prefix = strings(this.config.locale).editor_diff_error;
                    this.set_toast(format!("{prefix}: {err}"), true, cx);
                }
            });
        })
        .detach();
    }

    fn apply_loaded_git_diff(
        &mut self,
        repo_root: PathBuf,
        file: GitFileChange,
        payload: GitFileDiffPayload,
        pinned: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = GitDiffTarget {
            repo_root: repo_root.clone(),
            rel_path: file.rel_path.clone(),
            abs_path: file.abs_path.clone(),
            section: file.section,
            kind: file.kind,
            orig_path: file.orig_path,
            can_revert_hunk: payload.can_revert_hunk,
        };

        if let Some(existing_ix) = self.tabs.iter().position(|entry| {
            entry.diff_view().is_some_and(|v| {
                v.read(cx)
                    .matches_git_target(&repo_root, &file.rel_path, file.section)
            })
        }) {
            if let Some(view) = self.tabs[existing_ix].diff_view().cloned() {
                let keep_preview = !pinned && view.read(cx).is_preview();
                view.update(cx, |v, cx| {
                    v.set_git_diff(target, payload, keep_preview, true, cx);
                    v.focus(window, cx);
                });
            }
            self.active_tab = Some(existing_ix);
            self.clear_popups();
            self.sync_sidebar_toc(cx);
            cx.notify();
            return;
        }

        if !pinned
            && let Some(preview_ix) = self.tabs.iter().position(|entry| {
                entry
                    .diff_view()
                    .is_some_and(|v| v.read(cx).is_git_diff() && v.read(cx).is_preview())
            })
            && let Some(view) = self.tabs[preview_ix].diff_view().cloned()
        {
            view.update(cx, |v, cx| {
                v.set_git_diff(target, payload, true, false, cx);
                v.focus(window, cx);
            });
            self.active_tab = Some(preview_ix);
            self.clear_popups();
            self.sync_sidebar_toc(cx);
            cx.notify();
            return;
        }

        let prefs = DiffPrefs::from_config(&self.config);
        let view = cx.new(|cx| DiffView::new_git_diff(target, payload, !pinned, prefs, cx));
        let sub = cx.subscribe_in(&view, window, Self::on_diff_event);
        view.update(cx, |v, cx| v.focus(window, cx));
        self.tabs.push(TabEntry::diff_with_sub(view, sub));
        self.active_tab = Some(self.tabs.len() - 1);
        self.clear_popups();
        self.sync_sidebar_toc(cx);
        cx.notify();
    }

    pub(super) fn refresh_active_git_diff_silent(&mut self, cx: &mut Context<Self>) {
        let Some(diff) = self.active_diff().cloned() else {
            return;
        };
        let Some(target) = diff.read(cx).git_target().cloned() else {
            return;
        };
        let target_bg = target.clone();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    load_file_diff(
                        &target_bg.repo_root,
                        &target_bg.rel_path,
                        target_bg.section,
                        target_bg.kind,
                        target_bg.orig_path.as_deref(),
                    )
                })
                .await;
            let _ = this.update(cx, |_this, cx| {
                if let Ok(mut payload) = loaded {
                    let mut updated_target = target;
                    updated_target.can_revert_hunk = payload.can_revert_hunk;
                    let preview = diff.read(cx).is_preview();
                    payload.left_label = payload.left_label.clone();
                    diff.update(cx, |v, cx| {
                        v.set_git_diff(updated_target, payload, preview, true, cx);
                    });
                }
            });
        })
        .detach();
    }

    pub(super) fn stage_git_file(
        &mut self,
        repo_root: PathBuf,
        rel_path: String,
        cx: &mut Context<Self>,
    ) {
        self.run_git_write_action(move || stage_file(&repo_root, &rel_path), None, cx);
    }

    pub(super) fn unstage_git_file(
        &mut self,
        repo_root: PathBuf,
        rel_path: String,
        cx: &mut Context<Self>,
    ) {
        self.run_git_write_action(move || unstage_file(&repo_root, &rel_path), None, cx);
    }

    pub(super) fn stage_all_git(&mut self, repo_root: PathBuf, cx: &mut Context<Self>) {
        self.run_git_write_action(move || stage_all(&repo_root), None, cx);
    }

    pub(super) fn unstage_all_git(&mut self, repo_root: PathBuf, cx: &mut Context<Self>) {
        self.run_git_write_action(move || unstage_all(&repo_root), None, cx);
    }

    pub(super) fn discard_git_file(
        &mut self,
        repo_root: PathBuf,
        rel_path: String,
        kind: GitChangeKind,
        cx: &mut Context<Self>,
    ) {
        let abs = gmtext::pathnorm::normalize_lexical(&repo_root.join(&rel_path));
        self.run_git_write_action(
            move || discard_file(&repo_root, &rel_path, kind),
            Some(abs),
            cx,
        );
    }

    fn run_git_write_action(
        &mut self,
        op: impl FnOnce() -> anyhow::Result<()> + Send + 'static,
        reload_path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { op() }).await;
            let _ = this.update(cx, |this, cx| {
                if let Err(err) = res {
                    let prefix = strings(this.config.locale).git_action_failed;
                    this.set_toast(format!("{prefix}: {err}"), true, cx);
                    return;
                }
                if let Some(target_path) = reload_path {
                    let key = gmtext::git::badge_path_key(&target_path);
                    for tab in &this.tabs {
                        if let Some(session) = tab.session() {
                            let s = session.read(cx);
                            if !s.is_dirty()
                                && gmtext::git::badge_path_key(s.document().path()) == key
                                && target_path.is_file()
                            {
                                let session = session.clone();
                                session.update(cx, |sess, cx| {
                                    let _ = sess.reload_from_disk(cx);
                                });
                            }
                        }
                    }
                }
                this.refresh_git_status(cx);
            });
        })
        .detach();
    }

    pub(super) fn on_diff_event(
        &mut self,
        _diff: &Entity<DiffView>,
        ev: &DiffViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            DiffViewEvent::OpenSourceFile { path, line } => {
                self.open_file_path_at_line(path, *line, window, cx);
            }
            DiffViewEvent::PinRequested => {
                cx.notify();
            }
            DiffViewEvent::RevertGitHunk { abs_path, new_text } => {
                let key = gmtext::git::badge_path_key(abs_path);
                let open_session = self
                    .tabs
                    .iter()
                    .filter_map(|t| t.session())
                    .find(|sess| {
                        let s = sess.read(cx);
                        s.is_editable() && gmtext::git::badge_path_key(s.document().path()) == key
                    })
                    .cloned();

                if let Some(session) = open_session {
                    let was_dirty = session.read(cx).is_dirty();
                    let new_text = new_text.clone();
                    session.update(cx, |sess, cx| {
                        sess.apply_diff_revert(new_text, window, cx);
                        if !was_dirty {
                            let _ = sess.save(window, cx);
                        }
                    });
                    self.refresh_git_status(cx);
                    return;
                }

                let path_bg = abs_path.clone();
                let text_bg = new_text.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { write_reverted_file_atomic(&path_bg, &text_bg) })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        if let Err(err) = res {
                            let prefix = strings(this.config.locale).git_action_failed;
                            this.set_toast(format!("{prefix}: {err}"), true, cx);
                            return;
                        }
                        this.refresh_git_status(cx);
                    });
                })
                .detach();
            }
        }
    }

    fn clear_popups(&mut self) {
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.tab_context_menu = None;
        self.viewport_context_menu = None;
    }
}
