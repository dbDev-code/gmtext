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
        let buffer_text = self.editor_text(cx);
        cx.spawn(async move |this, cx| {
            let parsed = cx
                .background_executor()
                .spawn(async move {
                    let text = buffer_text.or_else(|| doc.full_text_if_within(128 * 1024 * 1024));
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
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| {
                editor.move_to_line(item.source_line, cx);
            });
        } else {
            self.text_viewport.update(cx, |tv, cx| {
                tv.scroll_to_line(item.source_line, ScrollStrategy::Top, true, None, cx);
            });
        }
        self.markdown_view.update(cx, |mv, cx| {
            mv.scroll_to_block(item.block_idx, cx);
        });
    }

    pub fn is_svg_file(&self) -> bool {
        self.is_svg_file
    }

    pub fn image_preview_visible(&self) -> bool {
        self.is_image_file && self.image_preview_visible
    }

    pub fn image_dimensions(&self, cx: &App) -> Option<(u32, u32)> {
        self.image_view.read(cx).dimensions()
    }

    pub fn set_image_preview_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if !self.is_image_file || self.image_preview_visible == visible {
            return;
        }
        self.image_preview_visible = visible;
        if !visible {
            self.force_open_binary = true;
        }
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
        cx.notify();
    }

    pub(super) fn start_image_inspect(&mut self, cx: &mut Context<Self>) {
        self.image_generation = self.image_generation.wrapping_add(1);
        let generation = self.image_generation;
        let path = self.doc.path().to_path_buf();
        self.image_view.update(cx, |iv, cx| {
            iv.set_status(crate::markdown::StandaloneImageStatus::Loading, cx);
        });
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move { inspect_standalone_image(&path) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.image_generation != generation {
                    return;
                }
                this.image_view
                    .update(cx, |iv, cx| iv.set_status(status, cx));
                cx.emit(TabSessionEvent::TitleOrStatusChanged);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn is_json(&self) -> bool {
        self.json_state_kind_is_json()
    }

    fn json_state_kind_is_json(&self) -> bool {
        !matches!(self.json_state, JsonPrettyState::NotJson)
    }

    pub fn json_pretty_available(&self) -> bool {
        !matches!(
            self.json_state,
            JsonPrettyState::NotJson | JsonPrettyState::TooLarge
        )
    }

    pub fn json_pretty_visible(&self) -> bool {
        self.json_pretty_visible
    }

    pub fn json_format_error(&self) -> Option<&str> {
        match &self.json_state {
            JsonPrettyState::Error(msg) => Some(msg.as_str()),
            _ => None,
        }
    }

    pub fn dismiss_json_error(&mut self, cx: &mut Context<Self>) {
        if matches!(self.json_state, JsonPrettyState::Error(_)) {
            self.json_state = initial_json_state(&self.doc);
            cx.notify();
        }
    }

    pub fn set_json_pretty(&mut self, pretty: bool, cx: &mut Context<Self>) {
        if !self.json_pretty_available() {
            return;
        }
        if !pretty {
            let was_pretty = self.json_pretty_visible;
            self.json_generation = self.json_generation.wrapping_add(1);
            self.json_pretty_visible = false;
            if matches!(
                self.json_state,
                JsonPrettyState::Error(_) | JsonPrettyState::Formatting
            ) {
                self.json_state = JsonPrettyState::Raw;
            }
            if was_pretty {
                self.swap_text_document(Arc::clone(&self.doc), cx);
            } else {
                cx.notify();
            }
            cx.emit(TabSessionEvent::TitleOrStatusChanged);
            return;
        }

        if let JsonPrettyState::Pretty(pretty_doc) = &self.json_state {
            if !self.json_pretty_visible {
                let target = Arc::clone(pretty_doc);
                self.json_pretty_visible = true;
                self.swap_text_document(target, cx);
                cx.emit(TabSessionEvent::TitleOrStatusChanged);
            }
            return;
        }

        self.json_generation = self.json_generation.wrapping_add(1);
        let generation = self.json_generation;
        self.json_state = JsonPrettyState::Formatting;
        let doc = Arc::clone(&self.doc);
        cx.emit(TabSessionEvent::TitleOrStatusChanged);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let Some(raw) = doc.full_text_if_within(MAX_JSON_PRETTY_BYTES) else {
                        return Err(None);
                    };
                    match pretty_format_json(&raw) {
                        Ok(formatted) => Ok(Document::from_bytes(
                            doc.path().to_path_buf(),
                            formatted.into_bytes(),
                        )),
                        Err(err) => Err(Some(err.to_string())),
                    }
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                if this.json_generation != generation {
                    return;
                }
                match result {
                    Ok(pretty_doc) => {
                        this.json_state = JsonPrettyState::Pretty(Arc::clone(&pretty_doc));
                        this.json_pretty_visible = true;
                        this.swap_text_document(pretty_doc, cx);
                    }
                    Err(None) => {
                        this.json_state = JsonPrettyState::TooLarge;
                        this.json_pretty_visible = false;
                    }
                    Err(Some(err)) => {
                        this.json_state = JsonPrettyState::Error(err);
                        this.json_pretty_visible = false;
                    }
                }
                cx.emit(TabSessionEvent::TitleOrStatusChanged);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn swap_text_document(&mut self, target: Arc<Document>, cx: &mut Context<Self>) {
        self.text_viewport.update(cx, |tv, cx| {
            tv.set_document(Arc::clone(&target), Arc::clone(&self.highlighter), cx);
        });
        self.search_bar.update(cx, |sb, cx| {
            sb.set_document(target, cx);
        });
    }
}

pub(super) fn initial_json_state(doc: &Document) -> JsonPrettyState {
    if !is_json_path(doc.path()) {
        JsonPrettyState::NotJson
    } else if doc.file_size() > MAX_JSON_PRETTY_BYTES as u64 {
        JsonPrettyState::TooLarge
    } else {
        JsonPrettyState::Raw
    }
}
