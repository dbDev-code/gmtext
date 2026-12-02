//! External-change detection and document reloading.

use super::*;

impl TabSession {
    pub fn on_external_metadata(
        &mut self,
        new_mtime: Option<SystemTime>,
        new_len: u64,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        if new_mtime == self.last_mtime && new_len == self.last_len {
            return Ok(());
        }
        if self.is_editable() {
            if self.is_dirty() {
                self.check_conflict_in_background(new_mtime, cx);
                self.externally_modified = true;
                cx.emit(TabSessionEvent::TitleOrStatusChanged);
                cx.notify();
                return Ok(());
            }
            // A clean editable buffer still belongs to the user: never replace
            // it implicitly. Surface the change and let F5 reload explicitly.
            self.externally_modified = true;
            cx.emit(TabSessionEvent::TitleOrStatusChanged);
            cx.notify();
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

    pub fn reload_from_disk(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        self.reload_from_disk_with_tail(false, true, cx)
    }

    /// Reopens the file on the background executor; the result is applied when it lands.
    pub(super) fn reload_from_disk_with_tail(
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

    pub(super) fn apply_reloaded_doc(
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
        self.json_generation = self.json_generation.wrapping_add(1);
        self.json_pretty_visible = false;
        self.json_state = super::loaders::initial_json_state(&new_doc);
        self.is_image_file = is_standalone_image_path(new_doc.path());
        self.is_svg_file = self.is_image_file && is_svg_path(new_doc.path());
        self.image_preview_visible = self.is_image_file;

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
                self.md_generation = self.md_generation.wrapping_add(1);
                self.md_state = MarkdownLoadState::DeferredHuge;
            } else {
                self.start_markdown_parse(cx);
            }
        } else {
            self.md_generation = self.md_generation.wrapping_add(1);
            self.md_state = MarkdownLoadState::NotMarkdown;
        }
        self.refresh_table_state(cx);
        if self.is_image_file {
            self.start_image_inspect(cx);
        }
        self.ensure_background_poll(cx);
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
        cx.notify();
    }
}
