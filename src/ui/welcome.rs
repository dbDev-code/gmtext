//! Welcome page displayed when no document tabs are open.

use std::path::PathBuf;

use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_kit_assets::IconName as LucideIcon;

use crate::i18n::{Locale, strings};

pub struct WelcomeProps<'a> {
    pub locale: Locale,
    pub recent_files: &'a [PathBuf],
}

pub fn render_welcome<V: 'static>(
    props: WelcomeProps<'_>,
    on_open_file: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    on_open_folder: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    on_open_settings: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    on_open_recent: impl Fn(&mut V, PathBuf, &mut Window, &mut Context<V>) + Clone + 'static,
    on_clear_recent: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> impl IntoElement {
    let s = strings(props.locale);
    let colors = cx.theme().colors;

    let shortcuts = [
        ("Ctrl+O", s.shortcut_open_file),
        ("Ctrl+F", s.shortcut_search),
        ("Ctrl+G", s.shortcut_goto_line),
        ("Ctrl+1 / 2 / 3", s.shortcut_modes),
        ("Alt+Z", s.shortcut_wrap),
        ("Ctrl+B", s.shortcut_sidebar),
        ("Ctrl+,", s.shortcut_settings),
    ];

    div()
        .id("welcome-screen")
        .size_full()
        .overflow_y_scroll()
        .bg(colors.background)
        .flex()
        .items_center()
        .justify_center()
        .p_8()
        .child(
            div()
                .w_full()
                .max_w(px(780.0))
                .flex()
                .flex_col()
                .gap_6()
                // Header
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(28.0))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(colors.foreground)
                                .child(s.welcome_title),
                        )
                        .child(
                            div()
                                .text_size(px(14.0))
                                .text_color(colors.muted_foreground)
                                .child(s.welcome_subtitle),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(colors.muted_foreground)
                                .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(colors.muted_foreground.opacity(0.85))
                                .child(s.welcome_drop_hint),
                        ),
                )
                // Primary actions
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .child(
                            Button::new("welcome-open-file")
                                .primary()
                                .icon(LucideIcon::FileText)
                                .label(s.open_file)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    on_open_file(this, window, cx);
                                })),
                        )
                        .child(
                            Button::new("welcome-open-folder")
                                .outline()
                                .icon(LucideIcon::FolderOpen)
                                .label(s.open_folder)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    on_open_folder(this, window, cx);
                                })),
                        )
                        .child(
                            Button::new("welcome-open-settings")
                                .ghost()
                                .icon(LucideIcon::Settings)
                                .label(s.settings_title)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    on_open_settings(this, window, cx);
                                })),
                        ),
                )
                // Recent files + Shortcuts two-column grid
                .child(
                    div()
                        .w_full()
                        .flex()
                        .gap_5()
                        // Recent files
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .p_4()
                                .rounded_lg()
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.muted.opacity(0.32))
                                .flex()
                                .flex_col()
                                .gap_2p5()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(colors.foreground)
                                                .child(s.recent_files),
                                        )
                                        .when(!props.recent_files.is_empty(), |d| {
                                            d.child(
                                                Button::new("welcome-clear-recent")
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(LucideIcon::Trash)
                                                    .label(s.clear_recent)
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            on_clear_recent(this, window, cx);
                                                        },
                                                    )),
                                            )
                                        }),
                                )
                                .when(props.recent_files.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .py_6()
                                            .text_size(px(12.5))
                                            .text_color(colors.muted_foreground)
                                            .child(s.no_recent_files),
                                    )
                                })
                                .children(props.recent_files.iter().take(8).enumerate().map(
                                    |(ix, path)| {
                                        let name: SharedString = path
                                            .file_name()
                                            .and_then(|n| n.to_str())
                                            .unwrap_or("file")
                                            .to_string()
                                            .into();
                                        let full: SharedString = path.display().to_string().into();
                                        let path_clone = path.clone();
                                        let cb = on_open_recent.clone();

                                        div()
                                            .id(("recent-item", ix))
                                            .px_2p5()
                                            .py_1p5()
                                            .rounded_md()
                                            .cursor_pointer()
                                            .hover(|st| st.bg(colors.list_hover))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cb(this, path_clone.clone(), window, cx);
                                            }))
                                            .flex()
                                            .flex_col()
                                            .gap_0p5()
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .text_color(colors.foreground)
                                                    .truncate()
                                                    .child(name),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(colors.muted_foreground)
                                                    .truncate()
                                                    .child(full),
                                            )
                                    },
                                )),
                        )
                        // Shortcuts card
                        .child(
                            div()
                                .w(px(290.0))
                                .flex_shrink_0()
                                .p_4()
                                .rounded_lg()
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.muted.opacity(0.32))
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(colors.foreground)
                                        .child(s.shortcuts_title),
                                )
                                .children(shortcuts.into_iter().map(|(keys, desc)| {
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .py_0p5()
                                        .text_size(px(12.0))
                                        .child(
                                            div().text_color(colors.muted_foreground).child(desc),
                                        )
                                        .child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded_sm()
                                                .bg(colors.muted)
                                                .border_1()
                                                .border_color(colors.border)
                                                .text_size(px(11.0))
                                                .font_family(cx.theme().mono_font_family.clone())
                                                .text_color(colors.foreground)
                                                .child(keys),
                                        )
                                })),
                        ),
                ),
        )
}
