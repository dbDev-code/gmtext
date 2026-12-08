//! Tab lifecycle, file opening, dialogs and child-view events.

use super::*;

impl GmtextApp {
    pub fn open_file_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.open_file_path_at_inner(path, None, None, window, cx);
    }

    pub fn open_file_path_at(
        &mut self,
        path: &Path,
        fragment: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_file_path_at_inner(path, fragment, None, window, cx);
    }

    pub fn open_file_path_at_line(
        &mut self,
        path: &Path,
        zero_based_line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_file_path_at_inner(path, None, zero_based_line, window, cx);
    }

    fn open_file_path_at_inner(
        &mut self,
        path: &Path,
        fragment: Option<String>,
        jump_line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = gmtext::pathnorm::normalize_user_path(path);
        if let Some(existing_ix) = self.tabs.iter().position(|t| {
            t.session()
                .is_some_and(|session| session.read(cx).document().path() == path)
        }) {
            self.active_tab = Some(existing_ix);
            self.encoding_picker_open = false;
            self.language_picker_open = false;
            self.tab_context_menu = None;
            self.viewport_context_menu = None;
            if let Some(session) = self.tabs[existing_ix].session() {
                if let Some(fragment) = fragment.clone() {
                    session.update(cx, |sess, cx| sess.reveal_anchor(&fragment, cx));
                } else if let Some(line) = jump_line {
                    session.update(cx, |sess, cx| sess.jump_to_line(line, window, cx));
                }
            }
            self.sync_sidebar_toc(cx);
            cx.notify();
            return;
        }

        let target = path;
        self.loading_path = Some(target.clone());
        cx.notify();

        let target_bg = target.clone();
        let fragment_bg = fragment.clone();
        cx.spawn_in(window, async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let doc = Document::open(&target_bg)?;
                    let stamp = crate::ui::document::tab_session::read_file_stamp(
                        doc.path(),
                        doc.file_size(),
                    );
                    let highlighter = Arc::new(ViewportHighlighter::for_document(&doc));
                    Ok::<_, anyhow::Error>((doc, highlighter, stamp))
                })
                .await;

            let _ = this.update_in(cx, |this, window, cx| {
                if this.loading_path.as_ref() == Some(&target) {
                    this.loading_path = None;
                }
                if let Some(existing_ix) = this.tabs.iter().position(|t| {
                    t.session()
                        .is_some_and(|session| session.read(cx).document().path() == target)
                }) {
                    this.active_tab = Some(existing_ix);
                    this.encoding_picker_open = false;
                    this.language_picker_open = false;
                    this.tab_context_menu = None;
                    this.viewport_context_menu = None;
                    if let Some(session) = this.tabs[existing_ix].session() {
                        if let Some(fragment) = fragment_bg.clone() {
                            session.update(cx, |sess, cx| {
                                sess.reveal_anchor(&fragment, cx);
                            });
                        } else if let Some(line) = jump_line {
                            session.update(cx, |sess, cx| sess.jump_to_line(line, window, cx));
                        }
                    }
                    this.sync_sidebar_toc(cx);
                    cx.notify();
                    return;
                }

                match res {
                    Ok((doc, highlighter, stamp)) => {
                        let prefs = ViewerPrefs::from_config(&this.config);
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
                        if let Some(fragment) = fragment_bg.clone() {
                            session.update(cx, |sess, cx| sess.reveal_anchor(&fragment, cx));
                        } else if let Some(line) = jump_line {
                            session.update(cx, |sess, cx| sess.jump_to_line(line, window, cx));
                        } else {
                            session.update(cx, |session, cx| session.focus_editor(window, cx));
                        }
                        let sub = cx.subscribe_in(&session, window, Self::on_tab_event);
                        this.tabs.push(TabEntry::document(session, sub));
                        this.active_tab = Some(this.tabs.len() - 1);
                        this.encoding_picker_open = false;
                        this.language_picker_open = false;
                        this.tab_context_menu = None;
                        this.viewport_context_menu = None;

                        this.config.push_recent_file(target);
                        this.refresh_recent_entries(cx);
                        this.save_config();
                        if this.config.hot_exit {
                            this.persist_hot_exit_async(cx);
                        }
                        this.sync_sidebar_toc(cx);
                        cx.notify();
                    }
                    Err(err) => {
                        let prefix = strings(this.config.locale).err_open_failed;
                        this.set_toast(format!("{prefix}: {err}"), true, cx);
                    }
                }
            });
        })
        .detach();
    }

    pub fn open_folder_path(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.config.recent_folder = Some(folder.clone());
        self.config.sidebar_open = true;
        self.save_config();
        self.command_palette
            .update(cx, |cp, cx| cp.set_root_folder(Some(folder.clone()), cx));
        self.sidebar.update(cx, |sb, cx| {
            sb.set_folder(folder, cx);
        });
        self.refresh_git_status(cx);
        cx.notify();
    }

    pub(super) fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from == to || from >= self.tabs.len() || to >= self.tabs.len() {
            return;
        }
        let entry = self.tabs.remove(from);
        self.tabs.insert(to, entry);
        self.active_tab = reorder_tab_index(self.active_tab, from, to);
        self.tab_context_menu = None;
        self.viewport_context_menu = None;
        cx.notify();
    }

    pub(super) fn close_tab_at(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.tabs.get(idx) else {
            return;
        };
        let tab_id = entry.tab_id(cx);
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.tab_context_menu = None;
        self.viewport_context_menu = None;
        self.request_close_ids(vec![tab_id], false, cx);
    }

    pub(super) fn close_other_tabs(&mut self, keep_idx: usize, cx: &mut Context<Self>) {
        if keep_idx >= self.tabs.len() {
            return;
        }
        let keep_id = self.tabs[keep_idx].tab_id(cx);
        let ids = self
            .tabs
            .iter()
            .map(|entry| entry.tab_id(cx))
            .filter(|id| id != &keep_id)
            .collect();
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.tab_context_menu = None;
        self.viewport_context_menu = None;
        self.request_close_ids(ids, false, cx);
    }

    pub(super) fn close_all_tabs(&mut self, cx: &mut Context<Self>) {
        let ids = self.all_tab_ids(cx);
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.tab_context_menu = None;
        self.viewport_context_menu = None;
        self.request_close_ids(ids, false, cx);
    }

    pub(super) fn apply_preferences_to_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prefs = ViewerPrefs::from_config(&self.config);

        let diff_prefs = DiffPrefs::from_config(&self.config);
        for tab in &self.tabs {
            match &tab.content {
                TabContent::Document(session) => {
                    session.update(cx, |sess, cx| {
                        sess.apply_preferences(prefs, window, cx);
                    });
                }
                TabContent::Diff(view) => {
                    view.update(cx, |view, cx| view.set_preferences(diff_prefs, window, cx));
                }
            }
        }
        self.sidebar
            .update(cx, |sb, cx| sb.set_locale(prefs.locale, window, cx));
        self.goto_modal
            .update(cx, |gm, cx| gm.set_locale(prefs.locale, window, cx));
        self.command_palette
            .update(cx, |cp, cx| cp.set_locale(prefs.locale, window, cx));
        let lang_ph = strings(prefs.locale).language_picker_placeholder;
        self.language_filter_input
            .update(cx, |inp, cx| inp.set_placeholder(lang_ph, window, cx));
        self.settings_modal
            .update(cx, |sm, cx| sm.sync_config(self.config.clone(), window, cx));
        cx.notify();
    }

    /// Non-blocking native file picker using GPUI's platform prompt.
    pub(super) fn open_file_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(strings(self.config.locale).open_file.into()),
        });

        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    for p in paths {
                        if p.is_file() {
                            this.open_file_path(&p, window, cx);
                        }
                    }
                });
            }
        })
        .detach();
    }

    /// Non-blocking native folder picker using GPUI's platform prompt.
    pub(super) fn open_folder_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(strings(self.config.locale).open_folder.into()),
        });

        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update_in(cx, |this, _window, cx| {
                    if let Some(folder) = paths.into_iter().next()
                        && folder.is_dir()
                    {
                        this.open_folder_path(folder, cx);
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.viewport_context_menu = None;
        self.tab_context_menu = None;
        self.settings_modal
            .update(cx, |sm, cx| sm.open(self.config.clone(), window, cx));
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(super) fn open_palette(
        &mut self,
        command_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.viewport_context_menu = None;
        self.tab_context_menu = None;
        let open_tabs: Vec<PathBuf> = self
            .tabs
            .iter()
            .filter_map(|t| t.session())
            .map(|session| session.read(cx).document().path().to_path_buf())
            .collect();
        let recent = self.config.recent_files.clone();
        let folder = self.config.recent_folder.clone();
        let has_active = self.active_tab.is_some();
        self.command_palette.update(cx, |cp, cx| {
            cp.open(
                command_mode,
                has_active,
                open_tabs,
                recent,
                folder,
                window,
                cx,
            );
        });
        cx.notify();
    }

    pub(super) fn open_language_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab.is_none() {
            return;
        }
        self.encoding_picker_open = false;
        self.viewport_context_menu = None;
        self.tab_context_menu = None;
        self.language_picker_open = true;
        self.language_filter_input.update(cx, |inp, cx| {
            inp.set_value("", window, cx);
        });
        let fh = self.language_filter_input.read(cx).focus_handle(cx);
        fh.focus(window, cx);
        cx.notify();
    }

    pub(super) fn on_sidebar_event(
        &mut self,
        _sidebar: &Entity<Sidebar>,
        ev: &SidebarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            SidebarEvent::OpenFile(path) => self.open_file_path(path, window, cx),
            SidebarEvent::OpenFolderRequested => self.open_folder_dialog(window, cx),
            SidebarEvent::JumpToToc(item) => {
                if let Some(tab) = self.active_session().cloned() {
                    tab.update(cx, |sess, cx| sess.jump_to_toc(item, window, cx));
                }
            }
            SidebarEvent::JumpToBookmark(line) => {
                if let Some(tab) = self.active_session().cloned() {
                    tab.update(cx, |sess, cx| sess.jump_to_line(*line, window, cx));
                }
            }
            SidebarEvent::RemoveBookmark(line) => {
                if let Some(tab) = self.active_session().cloned() {
                    let path = tab.read(cx).document().path().to_path_buf();
                    self.bookmarks.borrow_mut().remove(&path, *line);
                    tab.update(cx, |sess, cx| sess.notify_bookmarks_changed(cx));
                    self.sync_sidebar_toc(cx);
                    cx.notify();
                }
            }
            SidebarEvent::ClearBookmarks => {
                if let Some(tab) = self.active_session().cloned() {
                    let path = tab.read(cx).document().path().to_path_buf();
                    self.bookmarks.borrow_mut().clear_file(&path);
                    tab.update(cx, |sess, cx| sess.notify_bookmarks_changed(cx));
                    self.sync_sidebar_toc(cx);
                    cx.notify();
                }
            }
            SidebarEvent::UpdateBookmarkNote { line, note } => {
                if let Some(tab) = self.active_session().cloned() {
                    let path = tab.read(cx).document().path().to_path_buf();
                    self.bookmarks
                        .borrow_mut()
                        .set_note(&path, *line, note.clone());
                    tab.update(cx, |sess, cx| sess.notify_bookmarks_changed(cx));
                    self.sync_sidebar_toc(cx);
                    cx.notify();
                }
            }
            SidebarEvent::OpenGitDiff { file, pinned } => {
                self.open_git_diff(file.clone(), *pinned, window, cx);
            }
            SidebarEvent::StageFile {
                repo_root,
                rel_path,
            } => {
                self.stage_git_file(repo_root.clone(), rel_path.clone(), cx);
            }
            SidebarEvent::UnstageFile {
                repo_root,
                rel_path,
            } => {
                self.unstage_git_file(repo_root.clone(), rel_path.clone(), cx);
            }
            SidebarEvent::StageAll { repo_root } => {
                self.stage_all_git(repo_root.clone(), cx);
            }
            SidebarEvent::UnstageAll { repo_root } => {
                self.unstage_all_git(repo_root.clone(), cx);
            }
            SidebarEvent::DiscardFile {
                repo_root,
                rel_path,
                kind,
            } => {
                self.discard_git_file(repo_root.clone(), rel_path.clone(), *kind, window, cx);
            }
            SidebarEvent::RefreshGitRequested => {
                self.refresh_git_status(cx);
            }
        }
    }

    pub(super) fn on_goto_event(
        &mut self,
        _modal: &Entity<GotoLineModal>,
        ev: &GotoLineEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let GotoLineEvent::JumpToLine(line) = ev
            && let Some(tab) = self.active_session().cloned()
        {
            tab.update(cx, |sess, cx| sess.jump_to_line(*line, window, cx));
        }
        self.focus_handle.focus(window, cx);
    }

    pub(super) fn on_settings_event(
        &mut self,
        _modal: &Entity<SettingsModal>,
        ev: &SettingsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            SettingsEvent::ConfigChanged(new_cfg) => {
                let theme_changed = self.config.theme_mode != new_cfg.theme_mode
                    || self.config.ui_style != new_cfg.ui_style
                    || self.config.mono_font_family != new_cfg.mono_font_family
                    || self.config.ui_font_family != new_cfg.ui_font_family;
                self.config = (**new_cfg).clone();
                self.save_config();
                if theme_changed {
                    apply_style(
                        self.config.theme_mode,
                        self.config.ui_style,
                        self.config.mono_font_family.as_deref(),
                        self.config.ui_font_family.as_deref(),
                        Some(window),
                        cx,
                    );
                    self.refresh_git_gutters_for_theme(cx);
                }
                self.apply_preferences_to_all(window, cx);
            }
            SettingsEvent::ClearRecentFiles => {
                self.config.clear_recent_files();
                self.refresh_recent_entries(cx);
                self.save_config();
                cx.notify();
            }
            SettingsEvent::ResetDefaults => {
                self.config.reset_defaults();
                self.save_config();
                apply_style(
                    self.config.theme_mode,
                    self.config.ui_style,
                    self.config.mono_font_family.as_deref(),
                    self.config.ui_font_family.as_deref(),
                    Some(window),
                    cx,
                );
                self.refresh_git_gutters_for_theme(cx);
                self.apply_preferences_to_all(window, cx);
            }
            SettingsEvent::CheckForUpdates => {
                self.start_manual_update_check(cx);
            }
            SettingsEvent::StartUpdate => {
                self.start_online_update(cx);
            }
            SettingsEvent::CancelUpdate => {
                self.cancel_online_update(cx);
            }
            SettingsEvent::RestartToApplyUpdate => {
                self.restart_to_apply_update(window, cx);
            }
            SettingsEvent::Closed => {
                self.focus_handle.focus(window, cx);
                cx.notify();
            }
        }
    }

    pub(super) fn on_tab_event(
        &mut self,
        tab: &Entity<TabSession>,
        ev: &TabSessionEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            TabSessionEvent::TitleOrStatusChanged => {
                if self.active_session() == Some(tab) {
                    self.sync_sidebar_toc(cx);
                }
                cx.notify();
            }
            TabSessionEvent::ReloadFailed(err) => {
                let prefix = strings(self.config.locale).err_open_failed;
                self.set_toast(format!("{prefix}: {err}"), true, cx);
            }
            TabSessionEvent::CopyFeedback { chars, capped } => {
                let s = strings(self.config.locale);
                let msg = if *capped {
                    s.status_copy_capped.to_string()
                } else {
                    format!("{} ({chars})", s.status_copied_chars)
                };
                self.set_toast(msg, *capped, cx);
            }
            TabSessionEvent::OpenLocalFile { path, fragment } => {
                self.open_file_path_at(path, fragment.clone(), window, cx);
            }
            TabSessionEvent::OpenLocalDirectory(path) => {
                self.open_folder_path(path.clone(), cx);
            }
            TabSessionEvent::LocalLinkMissing(path) => {
                let prefix = strings(self.config.locale).err_link_missing;
                self.set_toast(format!("{prefix}: {}", path.display()), true, cx);
            }
            TabSessionEvent::OpenImageLightbox {
                path,
                title,
                external_url,
            } => {
                self.lightbox = Some((path.clone(), title.clone(), external_url.clone()));
                self.focus_handle.focus(window, cx);
                cx.notify();
            }
            TabSessionEvent::OpenMermaidLightbox { diagram, source } => {
                let vp = window.viewport_size();
                let modal_w = (f32::from(vp.width) * 0.90).max(400.0);
                let modal_h = (f32::from(vp.height) * 0.78).max(300.0);
                let (dw, dh) = diagram.size();
                let fit = ((modal_w - 56.0) / dw.max(1.0))
                    .min((modal_h - 56.0) / dh.max(1.0))
                    .clamp(0.35, 1.15);
                let pan_x = (modal_w - dw * fit) * 0.5;
                let pan_y = (modal_h - dh * fit) * 0.5;
                self.mermaid_lightbox = Some(MermaidLightboxState {
                    diagram: Arc::clone(diagram),
                    source: source.clone(),
                    zoom: fit,
                    pan: point(px(pan_x), px(pan_y)),
                    dragging: false,
                    drag_start: Point::default(),
                    pan_start: Point::default(),
                    frame_bounds: Rc::new(Cell::new(None)),
                });
                self.focus_handle.focus(window, cx);
                cx.notify();
            }
            TabSessionEvent::ContextMenu {
                position,
                has_selection,
            } => {
                self.tab_context_menu = None;
                self.encoding_picker_open = false;
                self.language_picker_open = false;
                self.viewport_context_menu = Some((*position, *has_selection));
                self.focus_handle.focus(window, cx);
                cx.notify();
            }
            TabSessionEvent::SaveAsRequested => {
                self.open_save_as_dialog(tab.clone(), window, cx);
            }
            TabSessionEvent::SaveCompleted { path, unmappable } => {
                let s = strings(self.config.locale);
                self.config.push_recent_file(path.clone());
                self.refresh_recent_entries(cx);
                self.save_config();
                for entry in &self.tabs {
                    if let Some(view) = entry.diff_view()
                        && view.read(cx).targets_session(tab)
                    {
                        view.update(cx, |view, cx| view.refresh_compare(cx));
                    }
                }
                if *unmappable {
                    self.set_toast(s.editor_save_unmappable, true, cx);
                } else {
                    self.set_toast(format!("{}: {}", s.editor_saved, path.display()), false, cx);
                }
                self.finish_close_after_save(cx);
                self.refresh_git_status(cx);
                cx.notify();
            }
            TabSessionEvent::SaveFailed(err) => {
                let s = strings(self.config.locale);
                self.close_after_save = None;
                self.set_toast(format!("{}: {err}", s.editor_save_failed), true, cx);
            }
            TabSessionEvent::SaveConflict => {
                let s = strings(self.config.locale);
                self.close_after_save = None;
                self.set_toast(s.editor_conflict_body, true, cx);
            }
            TabSessionEvent::SessionDirty => {
                self.schedule_hot_exit(cx);
                cx.notify();
            }
            TabSessionEvent::CompareWithSavedRequested => {
                self.open_compare_with_saved(tab.clone(), window, cx);
            }
        }
    }

    pub(super) fn on_palette_event(
        &mut self,
        _palette: &Entity<CommandPaletteModal>,
        ev: &PaletteEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            PaletteEvent::OpenFile(path) => {
                self.open_file_path(path, window, cx);
            }
            PaletteEvent::RunCommand(cmd) => match cmd {
                PaletteCommand::OpenFile => self.open_file_dialog(window, cx),
                PaletteCommand::OpenFolder => self.open_folder_dialog(window, cx),
                PaletteCommand::ToggleSidebar => {
                    self.act_toggle_sidebar(&ToggleSidebar, window, cx);
                }
                PaletteCommand::ToggleWordWrap => {
                    self.act_toggle_wrap(&ToggleWordWrap, window, cx);
                }
                PaletteCommand::ToggleLineNumbers => {
                    self.act_toggle_line_numbers(&ToggleLineNumbers, window, cx);
                }
                PaletteCommand::ModeSource => self.set_active_mode(MarkdownViewMode::Source, cx),
                PaletteCommand::ModePreview => self.set_active_mode(MarkdownViewMode::Preview, cx),
                PaletteCommand::ModeSplit => self.set_active_mode(MarkdownViewMode::Split, cx),
                PaletteCommand::ToggleBookmark => {
                    self.act_toggle_bookmark(&ToggleBookmark, window, cx)
                }
                PaletteCommand::CycleTheme => self.act_cycle_theme(&CycleTheme, window, cx),
                PaletteCommand::SetUiStyle(style) => self.set_ui_style(*style, window, cx),
                PaletteCommand::CycleLocale => self.act_cycle_locale(&CycleLocale, window, cx),
                PaletteCommand::ReloadFile => self.act_reload(&ReloadFile, window, cx),
                PaletteCommand::ToggleTail => {
                    if let Some(tab) = self.active_session().cloned() {
                        tab.update(cx, |sess, cx| sess.toggle_auto_reload(cx));
                    }
                }
                PaletteCommand::OpenGotoLine => {
                    self.act_goto_line(&OpenGotoLine, window, cx);
                }
                PaletteCommand::OpenSettings => self.open_settings(window, cx),
                PaletteCommand::ShowGitChanges => {
                    self.config.sidebar_open = true;
                    self.save_config();
                    self.sidebar
                        .update(cx, |sb, cx| sb.set_active_tab(SidebarTab::Git, cx));
                    self.refresh_git_status(cx);
                    cx.notify();
                }
                PaletteCommand::RefreshGitStatus => {
                    self.refresh_git_status(cx);
                }
                PaletteCommand::CheckForUpdates => {
                    self.open_settings_section(SettingsSection::About, window, cx);
                    if matches!(
                        self.update_state,
                        gmtext::updater::UpdateUiState::Idle
                            | gmtext::updater::UpdateUiState::UpToDate
                            | gmtext::updater::UpdateUiState::Failed(_)
                    ) {
                        self.start_manual_update_check(cx);
                    }
                }
                PaletteCommand::OpenLanguagePicker => self.open_language_picker(window, cx),
                PaletteCommand::OpenEncodingPicker => {
                    if self.active_tab.is_some() {
                        self.language_picker_open = false;
                        self.encoding_picker_open = true;
                        self.focus_handle.focus(window, cx);
                        cx.notify();
                    }
                }
                PaletteCommand::ZoomIn => self.act_zoom_in(&ZoomIn, window, cx),
                PaletteCommand::ZoomOut => self.act_zoom_out(&ZoomOut, window, cx),
                PaletteCommand::ZoomReset => self.act_zoom_reset(&ZoomReset, window, cx),
                PaletteCommand::CloseTab => self.act_close_tab(&CloseTab, window, cx),
                PaletteCommand::CloseAllTabs => self.close_all_tabs(cx),
                PaletteCommand::NewTab => self.new_untitled_tab(window, cx),
                PaletteCommand::SaveFile => self.act_save(&SaveFile, window, cx),
                PaletteCommand::SaveFileAs => self.act_save_as(&SaveFileAs, window, cx),
                PaletteCommand::ToggleReplace => {
                    self.act_toggle_replace(&ToggleReplace, window, cx)
                }
                PaletteCommand::CompareWithSaved => {
                    self.act_compare_with_saved(&CompareWithSaved, window, cx)
                }
                PaletteCommand::NewDiffTab => self.open_scratch_diff_tab(window, cx),
                PaletteCommand::CompareClipboard => self.open_clipboard_diff(window, cx),
                PaletteCommand::CompareTwoFiles => self.open_two_file_diff_dialog(window, cx),
            },
            PaletteEvent::Closed => {
                self.focus_handle.focus(window, cx);
                cx.notify();
            }
        }
    }

    pub(super) fn on_language_filter_event(
        &mut self,
        _state: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.language_picker_open {
            return;
        }
        match event {
            InputEvent::Change => {
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let needle = self
                    .language_filter_input
                    .read(cx)
                    .value()
                    .trim()
                    .to_ascii_lowercase();
                if let Some(first_lang) = ViewportHighlighter::available_languages()
                    .iter()
                    .find(|lang| needle.is_empty() || lang.to_ascii_lowercase().contains(&needle))
                    .map(String::as_str)
                    && let Some(tab) = self.active_session().cloned()
                {
                    tab.update(cx, |sess, cx| sess.set_language(first_lang, cx));
                }
                self.language_picker_open = false;
                self.focus_handle.focus(window, cx);
                cx.notify();
            }
            _ => {}
        }
    }

    pub(super) fn handle_drop_paths(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for p in paths.paths() {
            if p.is_dir() {
                self.open_folder_path(p.clone(), cx);
            } else if p.is_file() {
                self.open_file_path(p, window, cx);
            }
        }
    }
}

pub(super) fn reorder_tab_index(active: Option<usize>, from: usize, to: usize) -> Option<usize> {
    let cur = active?;
    if from == to {
        return Some(cur);
    }
    Some(if cur == from {
        to
    } else if from < to && cur > from && cur <= to {
        cur - 1
    } else if from > to && cur >= to && cur < from {
        cur + 1
    } else {
        cur
    })
}

pub(super) fn should_reorder_tab(
    from_ix: usize,
    target_ix: usize,
    cursor_x: f32,
    target_left: f32,
    target_width: f32,
) -> bool {
    if from_ix == target_ix || target_width <= 0.0 {
        return false;
    }
    let ratio = (cursor_x - target_left) / target_width;
    if target_ix == from_ix + 1 {
        ratio >= 0.55
    } else if from_ix == target_ix + 1 {
        ratio <= 0.45
    } else {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{reorder_tab_index, should_reorder_tab};

    #[test]
    fn reorder_tab_index_tracks_active_tab_in_all_directions() {
        assert_eq!(reorder_tab_index(None, 0, 2), None);
        assert_eq!(reorder_tab_index(Some(1), 1, 1), Some(1));
        assert_eq!(reorder_tab_index(Some(1), 1, 3), Some(3));
        assert_eq!(reorder_tab_index(Some(2), 0, 3), Some(1));
        assert_eq!(reorder_tab_index(Some(3), 0, 3), Some(2));
        assert_eq!(reorder_tab_index(Some(0), 1, 3), Some(0));
        assert_eq!(reorder_tab_index(Some(1), 3, 1), Some(2));
        assert_eq!(reorder_tab_index(Some(2), 3, 0), Some(3));
        assert_eq!(reorder_tab_index(Some(3), 3, 0), Some(0));
    }

    #[test]
    fn should_reorder_tab_applies_midpoint_hysteresis() {
        // Adjacent right neighbor: must cross 55% of target width.
        assert!(!should_reorder_tab(0, 1, 150.0, 100.0, 100.0));
        assert!(should_reorder_tab(0, 1, 156.0, 100.0, 100.0));

        // Adjacent left neighbor: must cross below 45% of target width.
        assert!(!should_reorder_tab(2, 1, 150.0, 100.0, 100.0));
        assert!(should_reorder_tab(2, 1, 144.0, 100.0, 100.0));

        // Non-adjacent fast drag triggers immediately.
        assert!(should_reorder_tab(0, 2, 205.0, 200.0, 100.0));
        assert!(!should_reorder_tab(1, 1, 150.0, 100.0, 100.0));
    }
}
