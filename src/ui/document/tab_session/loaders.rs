//! Markdown and CSV preview load state machines.

use super::*;

impl TabSession {
    pub(super) fn refresh_table_state(&mut self, cx: &mut Context<Self>) {
        self.table_generation = self.table_generation.wrapping_add(1);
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
    pub(super) fn start_table_parse(&mut self, cx: &mut Context<Self>) {
        self.table_generation = self.table_generation.wrapping_add(1);
        let generation = self.table_generation;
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
                if this.table_generation != generation {
                    return;
                }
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
        #[derive(Clone, Copy)]
        enum MdParseError {
            Internal,
            ExceedsCap,
        }

        self.md_generation = self.md_generation.wrapping_add(1);
        let generation = self.md_generation;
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
                                Err(_) => Err(MdParseError::Internal),
                            }
                        }
                        None => Err(MdParseError::ExceedsCap),
                    }
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                if this.md_generation != generation {
                    return;
                }
                match parsed {
                    Ok(md_doc) => {
                        this.markdown_view.update(cx, |mv, cx| {
                            mv.set_document(Arc::clone(&md_doc), base_dir, cx);
                        });
                        this.md_state = MarkdownLoadState::Ready(md_doc);
                    }
                    Err(err) => {
                        let s = strings(this.locale);
                        let msg = match err {
                            MdParseError::Internal => s.md_err_parser_internal,
                            MdParseError::ExceedsCap => s.md_err_exceeds_cap,
                        };
                        this.md_state = MarkdownLoadState::Error(msg.to_string());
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

    pub(super) fn apply_pending_anchor(&mut self, cx: &mut Context<Self>) {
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
}
