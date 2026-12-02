//! Bottom status bar rendering and active tab metadata snapshot.

use super::*;

#[derive(Clone, Copy)]
pub(super) struct ActiveTabMeta {
    pub mode: MarkdownViewMode,
    pub line: usize,
    pub total_lines: usize,
    pub file_size: u64,
    pub enc: TextEncoding,
    pub indexed_ok: bool,
    pub progress: f32,
    pub wrap_capped: bool,
    pub auto_reload: bool,
    pub externally_modified: bool,
    pub is_md: bool,
    pub lang_name: &'static str,
    pub is_table: bool,
    pub table_available: bool,
    pub table_visible: bool,
    pub is_json: bool,
    pub json_pretty_available: bool,
    pub json_pretty_visible: bool,
    pub is_svg: bool,
    pub image_preview_visible: bool,
    pub image_dimensions: Option<(u32, u32)>,
    pub bookmark_count: usize,
    pub line_ending: LineEnding,
    pub stats: TextStats,
    pub is_editable: bool,
    pub read_only_huge: bool,
    pub dirty: bool,
    pub changed_since_open: bool,
    pub is_untitled: bool,
}

impl GmtextApp {
    pub(super) fn active_tab_meta(&self, cx: &App) -> Option<ActiveTabMeta> {
        self.active_session().map(|tab| {
            let sess = tab.read(cx);
            let doc = sess.document();
            let bookmark_count = self.bookmarks.borrow().count(doc.path());
            ActiveTabMeta {
                mode: sess.view_mode(),
                line: sess.active_line(cx),
                total_lines: sess.displayed_total_lines(cx),
                file_size: doc.file_size(),
                enc: doc.encoding(),
                indexed_ok: doc.is_indexing_complete(),
                progress: doc.indexing_progress(),
                wrap_capped: sess.is_wrap_capped(cx),
                auto_reload: sess.is_auto_reload(),
                externally_modified: sess.is_externally_modified(),
                is_md: doc.is_markdown(),
                lang_name: sess.language_name(),
                is_table: sess.is_table(),
                table_available: sess.table_available(),
                table_visible: sess.table_visible(),
                is_json: sess.is_json(),
                json_pretty_available: sess.json_pretty_available(),
                json_pretty_visible: sess.json_pretty_visible(),
                is_svg: sess.is_svg_file(),
                image_preview_visible: sess.image_preview_visible(),
                image_dimensions: sess.image_dimensions(cx),
                bookmark_count,
                line_ending: sess.line_ending(),
                stats: sess.stats(),
                is_editable: sess.is_editable(),
                read_only_huge: sess.is_read_only_huge(),
                dirty: sess.is_dirty(),
                changed_since_open: sess.changed_since_open(cx),
                is_untitled: sess.is_untitled(),
            }
        })
    }

    pub(super) fn render_status_bar(
        &self,
        active_meta: Option<&ActiveTabMeta>,
        cx: &mut Context<Self>,
    ) -> StatusBar {
        let s = strings(self.config.locale);
        let colors = cx.theme().colors;
        let style = active_style_spec(cx);
        let mono_font = cx.theme().mono_font_family.clone();
        let mut status_bar = StatusBar::new();

        if let Some(meta) = active_meta {
            if meta.image_preview_visible {
                status_bar = status_bar.left(
                    div()
                        .px_1p5()
                        .text_color(colors.muted_foreground)
                        .child(s.mode_image),
                );
                if meta.externally_modified {
                    status_bar = status_bar.left(
                        Button::new("sb-ext-modified")
                            .xsmall()
                            .outline()
                            .rounded(px(style.control_radius))
                            .cursor_pointer()
                            .icon(LucideIcon::RefreshCw)
                            .label(s.status_file_changed)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.act_reload(&ReloadFile, window, cx);
                            })),
                    );
                }
                if let Some((w, h)) = meta.image_dimensions {
                    status_bar = status_bar.right(
                        div()
                            .px_1p5()
                            .text_color(colors.muted_foreground)
                            .child(format!("{w} × {h}")),
                    );
                }
                status_bar = status_bar
                    .right(
                        div()
                            .px_1p5()
                            .text_color(colors.muted_foreground)
                            .child(format_file_size(meta.file_size)),
                    )
                    .right(
                        div()
                            .px_1p5()
                            .text_color(colors.muted_foreground)
                            .child(s.mode_image),
                    );
                return status_bar;
            }

            let total_lines = meta.total_lines;
            let pos_text = format!(
                "{} {} / {} {}",
                s.status_line_col,
                meta.line + 1,
                total_lines,
                s.status_lines
            );
            status_bar = status_bar.left(
                Button::new("sb-goto-line")
                    .xsmall()
                    .ghost()
                    .rounded(px(style.control_radius))
                    .when(style.mono_eyebrow, |b| b.font_family(mono_font.clone()))
                    .cursor_pointer()
                    .label(pos_text)
                    .tooltip(s.status_goto_tip)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.goto_modal
                            .update(cx, |gm, cx| gm.open(total_lines, window, cx));
                    })),
            );

            if meta.is_editable {
                status_bar = status_bar.left(
                    div()
                        .px_1p5()
                        .text_size(px(11.5))
                        .text_color(colors.muted_foreground)
                        .when(style.mono_eyebrow, |d| d.font_family(mono_font.clone()))
                        .child(format!(
                            "{} {} · {} {}",
                            meta.stats.words, s.status_words, meta.stats.chars, s.status_chars
                        )),
                );
            }
            if !meta.indexed_ok {
                status_bar = status_bar.left(format!(
                    "{}: {:.0}%",
                    s.indexing_label,
                    meta.progress * 100.0
                ));
            }
            if self.loading_path.is_some() {
                status_bar = status_bar.left(
                    div()
                        .px_1p5()
                        .text_color(colors.primary)
                        .child(s.status_loading_file),
                );
            }
            if meta.externally_modified {
                status_bar = status_bar.left(
                    Button::new("sb-ext-modified")
                        .xsmall()
                        .outline()
                        .rounded(px(style.control_radius))
                        .cursor_pointer()
                        .icon(LucideIcon::RefreshCw)
                        .label(s.status_file_changed)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.act_reload(&ReloadFile, window, cx);
                        })),
                );
            }

            let mode_label = if meta.is_table && meta.table_visible {
                s.mode_table
            } else if meta.is_json && meta.json_pretty_available {
                if meta.json_pretty_visible {
                    s.mode_json_pretty
                } else {
                    s.mode_json_raw
                }
            } else {
                match meta.mode {
                    MarkdownViewMode::Source => s.mode_source,
                    MarkdownViewMode::Preview => s.mode_preview,
                    MarkdownViewMode::Split => s.mode_split,
                }
            };
            if meta.is_editable {
                status_bar = status_bar.right(
                    Button::new("sb-line-ending")
                        .xsmall()
                        .ghost()
                        .rounded(px(style.control_radius))
                        .when(style.mono_eyebrow, |b| b.font_family(mono_font.clone()))
                        .cursor_pointer()
                        .label(meta.line_ending.display_name())
                        .tooltip(s.editor_line_ending_tip)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(tab) = this.active_session().cloned() {
                                tab.update(cx, |sess, cx| sess.toggle_line_ending(cx));
                            }
                        })),
                );
            }
            if meta.is_editable || meta.read_only_huge {
                status_bar = status_bar.right(
                    div()
                        .px_1p5()
                        .text_size(px(11.5))
                        .text_color(colors.muted_foreground)
                        .when(style.mono_eyebrow, |d| d.font_family(mono_font.clone()))
                        .child(if meta.is_editable {
                            s.editor_status_editable
                        } else {
                            s.editor_status_readonly
                        }),
                );
            }
            status_bar = status_bar
                .right(
                    Button::new("sb-bookmarks")
                        .xsmall()
                        .rounded(px(style.control_radius))
                        .cursor_pointer()
                        .with_variant(if meta.bookmark_count > 0 {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .icon(LucideIcon::Bookmark)
                        .label(meta.bookmark_count.to_string())
                        .tooltip(s.status_bookmarks_tip)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.config.sidebar_open = true;
                            this.save_config();
                            this.sidebar.update(cx, |sb, cx| sb.open_bookmarks_tab(cx));
                            cx.notify();
                        })),
                )
                .right(
                    div()
                        .px_1p5()
                        .text_color(colors.muted_foreground)
                        .when(style.mono_eyebrow, |d| d.font_family(mono_font.clone()))
                        .child(format_file_size(meta.file_size)),
                )
                .right(
                    Button::new("sb-tail")
                        .xsmall()
                        .rounded(px(style.control_radius))
                        .when(style.mono_eyebrow, |b| b.font_family(mono_font.clone()))
                        .cursor_pointer()
                        .with_variant(if meta.auto_reload {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .label(if meta.auto_reload {
                            s.status_tail_on
                        } else {
                            s.status_tail_off
                        })
                        .tooltip(s.status_tail_tip)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(tab) = this.active_session().cloned() {
                                tab.update(cx, |sess, cx| sess.toggle_auto_reload(cx));
                            }
                        })),
                )
                .right(
                    Button::new("sb-language")
                        .xsmall()
                        .rounded(px(style.control_radius))
                        .when(style.mono_eyebrow, |b| b.font_family(mono_font.clone()))
                        .cursor_pointer()
                        .with_variant(if self.language_picker_open {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .label(meta.lang_name)
                        .tooltip(s.status_language_tip)
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.language_picker_open {
                                this.language_picker_open = false;
                                cx.notify();
                            } else {
                                this.open_language_picker(window, cx);
                            }
                        })),
                )
                .right(
                    Button::new("sb-encoding")
                        .xsmall()
                        .rounded(px(style.control_radius))
                        .when(style.mono_eyebrow, |b| b.font_family(mono_font.clone()))
                        .cursor_pointer()
                        .with_variant(if self.encoding_picker_open {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .label(meta.enc.display_name())
                        .tooltip(s.status_encoding_tip)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.language_picker_open = false;
                            this.encoding_picker_open = !this.encoding_picker_open;
                            if this.encoding_picker_open {
                                this.focus_handle.focus(window, cx);
                            }
                            cx.notify();
                        })),
                )
                .right(
                    Button::new("sb-wrap")
                        .xsmall()
                        .ghost()
                        .rounded(px(style.control_radius))
                        .when(style.mono_eyebrow, |b| b.font_family(mono_font.clone()))
                        .cursor_pointer()
                        .label(if meta.wrap_capped {
                            s.status_wrap_capped
                        } else if self.config.word_wrap {
                            s.status_wrap_on
                        } else {
                            s.status_wrap_off
                        })
                        .tooltip(s.toggle_wrap)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.config.word_wrap = !this.config.word_wrap;
                            this.save_config();
                            this.apply_preferences_to_all(window, cx);
                        })),
                )
                .right(
                    Button::new("sb-font-size")
                        .xsmall()
                        .ghost()
                        .rounded(px(style.control_radius))
                        .when(style.mono_eyebrow, |b| b.font_family(mono_font.clone()))
                        .cursor_pointer()
                        .label(format!("{}px", self.config.font_size.round() as i32))
                        .tooltip(s.open_settings)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_settings(window, cx);
                        })),
                );
            if meta.is_md || meta.is_table || (meta.is_json && meta.json_pretty_available) {
                status_bar = status_bar.right(
                    div()
                        .px_1p5()
                        .text_color(colors.muted_foreground)
                        .when(style.mono_eyebrow, |d| d.font_family(mono_font.clone()))
                        .child(mode_label),
                );
            }
        } else if let Some(diff_entity) = self.active_diff().cloned() {
            let summary = diff_entity.read(cx).summary();
            let diff_c = crate::ui::styles::diff_colors(&style, &colors);
            if summary.loading {
                status_bar = status_bar.left(
                    div()
                        .px_1p5()
                        .text_color(colors.muted_foreground)
                        .child(s.editor_diff_loading),
                );
            } else {
                status_bar = status_bar
                    .left(
                        div()
                            .px_1p5()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .when(style.mono_eyebrow, |d| d.font_family(mono_font.clone()))
                            .child(
                                div()
                                    .text_color(diff_c.insert_fg)
                                    .child(format!("+{}", summary.added)),
                            )
                            .child(
                                div()
                                    .text_color(diff_c.delete_fg)
                                    .child(format!("-{}", summary.deleted)),
                            ),
                    )
                    .left(
                        div()
                            .px_1p5()
                            .text_color(colors.muted_foreground)
                            .when(style.mono_eyebrow, |d| d.font_family(mono_font.clone()))
                            .child(if summary.hunk_count > 0 {
                                format!(
                                    "{} {} / {}",
                                    s.editor_diff_hunk,
                                    summary.current_hunk + 1,
                                    summary.hunk_count
                                )
                            } else if summary.editing_inputs {
                                s.editor_diff_edit_inputs.to_owned()
                            } else {
                                s.editor_diff_no_changes.to_owned()
                            }),
                    );
            }
            status_bar = status_bar
                .right(
                    Button::new("sb-diff-wrap")
                        .xsmall()
                        .ghost()
                        .rounded(px(style.control_radius))
                        .when(style.mono_eyebrow, |b| b.font_family(mono_font.clone()))
                        .cursor_pointer()
                        .label(if summary.word_wrap {
                            s.status_wrap_on
                        } else {
                            s.status_wrap_off
                        })
                        .tooltip(s.editor_diff_word_wrap)
                        .on_click(cx.listener(move |_, _, _, cx| {
                            diff_entity.update(cx, |view, cx| view.toggle_word_wrap(cx));
                        })),
                )
                .right(
                    Button::new("sb-font-size")
                        .xsmall()
                        .ghost()
                        .rounded(px(style.control_radius))
                        .when(style.mono_eyebrow, |b| b.font_family(mono_font.clone()))
                        .cursor_pointer()
                        .label(format!("{}px", self.config.font_size.round() as i32))
                        .tooltip(s.open_settings)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_settings(window, cx);
                        })),
                )
                .right(
                    div()
                        .px_1p5()
                        .text_color(colors.muted_foreground)
                        .when(style.mono_eyebrow, |d| d.font_family(mono_font.clone()))
                        .child(match summary.layout {
                            crate::ui::document::diff_view::DiffLayoutMode::SideBySide => {
                                s.editor_diff_side_by_side
                            }
                            crate::ui::document::diff_view::DiffLayoutMode::Unified => {
                                s.editor_diff_unified
                            }
                        }),
                );
        } else {
            status_bar = status_bar.left(
                div()
                    .px_1p5()
                    .text_color(colors.muted_foreground)
                    .when(style.mono_eyebrow, |d| d.font_family(mono_font.clone()))
                    .child(if self.loading_path.is_some() {
                        s.status_loading_file
                    } else {
                        s.status_ready
                    }),
            );
            status_bar = status_bar.right(
                Button::new("sb-locale")
                    .xsmall()
                    .ghost()
                    .rounded(px(style.control_radius))
                    .when(style.mono_eyebrow, |b| b.font_family(mono_font.clone()))
                    .cursor_pointer()
                    .icon(LucideIcon::Globe)
                    .label(self.config.locale.display_name())
                    .tooltip(s.switch_language)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.config.locale = this.config.locale.next();
                        this.save_config();
                        this.apply_preferences_to_all(window, cx);
                    })),
            );
        }

        status_bar
    }
}
