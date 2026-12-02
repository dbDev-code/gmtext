//! Tab session rendering: binary guard, Markdown status banners, viewports, and search bar.

use gpui::{
    Context, IntoElement, ParentElement, Render, Styled, Window, div, prelude::FluentBuilder as _,
    px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Icon;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_kit_assets::IconName as LucideIcon;

use super::*;
use crate::ui::document::split_view::render_split_view_with;
use crate::ui::styles::{active_style_spec, card_shadows};

impl Render for TabSession {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = strings(self.locale);
        let colors = cx.theme().colors;
        let style = active_style_spec(cx);

        if self.is_image_file && self.image_preview_visible {
            return self.image_view.clone().into_any_element();
        }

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
                        .rounded(px(style.card_radius))
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.popover)
                        .when(style.enable_shadow, |d| d.shadow(card_shadows(&style)))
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
                                    "{} ({})",
                                    self.doc.file_name(),
                                    crate::ui::shell::welcome::format_file_size(
                                        self.doc.file_size()
                                    )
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
                                    .rounded(px(style.control_radius))
                                    .when(style.secondary_outline_ink, |b| {
                                        b.border_color(colors.foreground.opacity(0.75))
                                    })
                                    .cursor_pointer()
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
        let json_error = self.json_format_error().map(ToOwned::to_owned);
        let conflict = self.disk_conflict;
        let read_only_huge = self.is_read_only_huge();

        let source_view: gpui::AnyElement = if self.json_pretty_visible {
            self.text_viewport.clone().into_any_element()
        } else if let Some(editor) = &self.editor {
            editor.clone().into_any_element()
        } else {
            self.text_viewport.clone().into_any_element()
        };
        let body: gpui::AnyElement = if self.is_table() && self.table_visible {
            self.table_view.clone().into_any_element()
        } else {
            match self.view_mode {
                MarkdownViewMode::Source => source_view,
                MarkdownViewMode::Preview => self.markdown_view.clone().into_any_element(),
                MarkdownViewMode::Split => render_split_view_with(
                    ("split-pane", cx.entity_id().as_u64()),
                    source_view,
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
            .when_some(conflict, |d, status| {
                let (status_text, show_diff_btn) = match status {
                    DiskConflictStatus::ModifiedOnDisk => (s.editor_conflict_body, true),
                    DiskConflictStatus::DeletedOnDisk => (s.editor_conflict_deleted_body, false),
                    DiskConflictStatus::Unchanged => ("", false),
                };
                d.child(
                    div()
                        .w_full()
                        .px_4()
                        .py_2()
                        .bg(colors.warning.opacity(0.16))
                        .border_b_1()
                        .border_color(colors.warning.opacity(0.45))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .text_color(colors.warning)
                                        .child(Icon::new(LucideIcon::TriangleAlert).small()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(colors.foreground)
                                                .child(s.editor_conflict_title),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(colors.muted_foreground)
                                                .child(status_text),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_shrink_0()
                                .items_center()
                                .gap_2()
                                .when(show_diff_btn, |row| {
                                    row.child(
                                        Button::new("conflict-diff")
                                            .small()
                                            .outline()
                                            .rounded(px(style.control_radius))
                                            .when(style.secondary_outline_ink, |b| {
                                                b.border_color(colors.foreground.opacity(0.75))
                                            })
                                            .cursor_pointer()
                                            .label(s.editor_conflict_view_diff)
                                            .on_click(cx.listener(|_, _, _, cx| {
                                                cx.emit(TabSessionEvent::CompareWithSavedRequested);
                                            })),
                                    )
                                })
                                .child(
                                    Button::new("conflict-overwrite")
                                        .small()
                                        .outline()
                                        .rounded(px(style.control_radius))
                                        .border_color(colors.danger.opacity(0.75))
                                        .text_color(colors.danger)
                                        .cursor_pointer()
                                        .label(s.editor_conflict_overwrite)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.save_overwriting_disk(window, cx);
                                        })),
                                )
                                .when(show_diff_btn, |row| {
                                    row.child(
                                        Button::new("conflict-reload")
                                            .small()
                                            .ghost()
                                            .rounded(px(style.control_radius))
                                            .cursor_pointer()
                                            .label(s.editor_conflict_reload)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.discard_and_reload(window, cx);
                                            })),
                                    )
                                }),
                        ),
                )
            })
            .when(read_only_huge, |d| {
                d.child(
                    div()
                        .w_full()
                        .px_4()
                        .py_2()
                        .bg(colors.info.opacity(0.12))
                        .border_b_1()
                        .border_color(colors.info.opacity(0.35))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(colors.info)
                                .child(Icon::new(LucideIcon::Info).small()),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(colors.foreground)
                                .child(s.editor_readonly_banner),
                        ),
                )
            })
            .when(show_huge_banner, |d| {
                d.child(
                    div()
                        .w_full()
                        .px_4()
                        .py_2()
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
                                .small()
                                .when(style.cta_outlined, |b| {
                                    b.outline()
                                        .bg(gpui::transparent_black())
                                        .border_color(colors.foreground)
                                        .text_color(colors.foreground)
                                })
                                .when(!style.cta_outlined, |b| b.primary())
                                .rounded(px(style.cta_radius))
                                .cursor_pointer()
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
            .when_some(json_error, |d, err| {
                d.child(
                    div()
                        .w_full()
                        .px_4()
                        .py_1()
                        .bg(colors.danger.opacity(0.14))
                        .border_b_1()
                        .border_color(colors.danger.opacity(0.4))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(colors.danger)
                                .child(format!("{}: {}", s.json_format_error, err)),
                        )
                        .child(
                            Button::new("dismiss-json-error")
                                .xsmall()
                                .ghost()
                                .rounded(px(style.control_radius))
                                .cursor_pointer()
                                .icon(LucideIcon::Close)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.dismiss_json_error(cx);
                                })),
                        ),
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
                    })
                    .when(self.editor_search_visible(cx), |d| {
                        if let Some(search) = &self.editor_search {
                            d.child(div().absolute().top_3().right_5().child(search.clone()))
                        } else {
                            d
                        }
                    }),
            )
            .into_any_element()
    }
}
