//! Welcome page displayed when no document tabs are open.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Datelike as _, Local, TimeZone as _, Timelike as _};
use gpui::{
    Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window, div, img,
    prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Icon;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_kit_assets::IconName as LucideIcon;

use crate::i18n::{Locale, strings};
use crate::ui::common::file_icons::file_icon_and_color;

/// Display entry for a recent file with cached size and last-opened/modified timestamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentFileEntry {
    pub path: PathBuf,
    pub size_bytes: Option<u64>,
    pub timestamp_secs: Option<u64>,
}

pub struct WelcomeProps<'a> {
    pub locale: Locale,
    pub recent_files: &'a [RecentFileEntry],
}

#[allow(clippy::too_many_arguments)]
pub fn render_welcome<V: 'static>(
    props: WelcomeProps<'_>,
    on_open_file: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    on_open_folder: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    on_open_settings: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    on_open_recent: impl Fn(&mut V, PathBuf, &mut Window, &mut Context<V>) + Clone + 'static,
    on_remove_recent: impl Fn(&mut V, PathBuf, &mut Window, &mut Context<V>) + Clone + 'static,
    on_clear_recent: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> impl IntoElement {
    let s = strings(props.locale);
    let colors = cx.theme().colors;

    let shortcuts = [
        ("Ctrl+O", s.shortcut_open_file),
        ("Ctrl+P", s.shortcut_quick_open),
        ("Ctrl+Shift+P", s.shortcut_command_palette),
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
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    img("brand/gmtext.png")
                                        .w(px(52.0))
                                        .h(px(52.0))
                                        .object_fit(gpui::ObjectFit::Contain)
                                        .rounded_lg()
                                        .flex_shrink_0(),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .flex()
                                                .items_baseline()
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
                                                        .text_size(px(12.0))
                                                        .text_color(colors.muted_foreground)
                                                        .child(format!(
                                                            "v{}",
                                                            env!("CARGO_PKG_VERSION")
                                                        )),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(14.0))
                                                .text_color(colors.muted_foreground)
                                                .child(s.welcome_subtitle),
                                        ),
                                ),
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
                                        .flex_shrink_0()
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
                                .child(
                                    div()
                                        .id("welcome-recent-scroll")
                                        .flex_1()
                                        .min_h_0()
                                        .max_h(px(260.0))
                                        .overflow_y_scroll()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .when(props.recent_files.is_empty(), |d| {
                                            d.child(
                                                div()
                                                    .py_6()
                                                    .text_size(px(12.5))
                                                    .text_color(colors.muted_foreground)
                                                    .child(s.no_recent_files),
                                            )
                                        })
                                        .children(props.recent_files.iter().enumerate().map(
                                    |(ix, entry)| {
                                        let path = &entry.path;
                                        let name: SharedString = path
                                            .file_name()
                                            .and_then(|n| n.to_str())
                                            .unwrap_or("file")
                                            .to_string()
                                            .into();
                                        let full: SharedString = path.display().to_string().into();
                                        let meta_label: SharedString = match (
                                            entry.size_bytes,
                                            entry.timestamp_secs,
                                        ) {
                                            (Some(sz), Some(ts)) => format!(
                                                "{} · {}",
                                                format_file_size(sz),
                                                format_recent_time(ts, props.locale)
                                            )
                                            .into(),
                                            (Some(sz), None) => format_file_size(sz).into(),
                                            (None, _) => s.recent_missing.into(),
                                        };
                                        let is_missing = entry.size_bytes.is_none();
                                        let path_clone = path.clone();
                                        let remove_path = path.clone();
                                        let cb = on_open_recent.clone();
                                        let remove_cb = on_remove_recent.clone();
                                        let (icon_name, icon_color) =
                                            file_icon_and_color(path, cx.theme().is_dark());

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
                                            .items_center()
                                            .gap_2p5()
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_color(icon_color)
                                                    .child(Icon::new(icon_name).small()),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_col()
                                                    .gap_0p5()
                                                    .child(
                                                        div()
                                                            .text_size(px(12.5))
                                                            .font_weight(
                                                                gpui::FontWeight::MEDIUM,
                                                            )
                                                            .text_color(colors.foreground)
                                                            .truncate()
                                                            .child(name),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(11.0))
                                                            .text_color(
                                                                colors.muted_foreground.opacity(0.8),
                                                            )
                                                            .truncate()
                                                            .child(full),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .child(
                                                        div()
                                                            .text_size(px(11.0))
                                                            .line_height(px(20.0))
                                                            .text_color(if is_missing {
                                                                colors.danger
                                                            } else {
                                                                colors.muted_foreground
                                                            })
                                                            .child(meta_label),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(("recent-remove", ix))
                                                            .w(px(20.0))
                                                            .h(px(20.0))
                                                            .rounded_sm()
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .cursor_pointer()
                                                            .text_color(
                                                                colors
                                                                    .muted_foreground
                                                                    .opacity(0.55),
                                                            )
                                                            .hover(|st| {
                                                                st.bg(colors.danger.opacity(0.14))
                                                                    .text_color(colors.danger)
                                                            })
                                                            .on_mouse_down(
                                                                MouseButton::Left,
                                                                |_, _, cx| {
                                                                    cx.stop_propagation();
                                                                },
                                                            )
                                                            .on_click(cx.listener(
                                                                move |this, _, window, cx| {
                                                                    cx.stop_propagation();
                                                                    remove_cb(
                                                                        this,
                                                                        remove_path.clone(),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            ))
                                                            .child(
                                                                Icon::new(LucideIcon::Close)
                                                                    .xsmall(),
                                                            ),
                                                    ),
                                            )
                                    },
                                )),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .mt_auto()
                                        .pt_2p5()
                                        .border_t_1()
                                        .border_color(colors.border.opacity(0.6))
                                        .text_size(px(11.5))
                                        .text_color(colors.muted_foreground.opacity(0.8))
                                        .text_center()
                                        .child(s.welcome_drop_hint),
                                ),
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

pub fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_recent_time(unix_secs: u64, locale: Locale) -> String {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(unix_secs);
    let s = strings(locale);
    format_recent_time_with_now(unix_secs, now_secs, s)
}

fn format_recent_time_with_now(unix_secs: u64, now_secs: u64, s: &crate::i18n::Strings) -> String {
    if now_secs >= unix_secs {
        let diff = now_secs - unix_secs;
        if diff < 60 {
            return s.time_just_now.to_string();
        }
        if diff < 3600 {
            return format!("{} {}", diff / 60, s.time_minutes_ago);
        }
    }

    let Some(dt) = Local.timestamp_opt(unix_secs as i64, 0).single() else {
        return String::new();
    };
    let Some(now_dt) = Local.timestamp_opt(now_secs as i64, 0).single() else {
        return format!(
            "{:02}-{:02} {:02}:{:02}",
            dt.month(),
            dt.day(),
            dt.hour(),
            dt.minute()
        );
    };

    let dt_date = dt.date_naive();
    let now_date = now_dt.date_naive();
    if dt_date == now_date {
        format!("{} {:02}:{:02}", s.time_today, dt.hour(), dt.minute())
    } else if now_date.pred_opt() == Some(dt_date) {
        format!("{} {:02}:{:02}", s.time_yesterday, dt.hour(), dt.minute())
    } else if dt.year() == now_dt.year() {
        format!(
            "{:02}-{:02} {:02}:{:02}",
            dt.month(),
            dt.day(),
            dt.hour(),
            dt.minute()
        )
    } else {
        format!("{}-{:02}-{:02}", dt.year(), dt.month(), dt.day())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_time_formats_relative_and_calendar_dates() {
        let s = strings(Locale::ZhCn);
        let now = 1_795_880_000u64;
        assert_eq!(
            format_recent_time_with_now(now - 10, now, s),
            s.time_just_now
        );
        assert_eq!(
            format_recent_time_with_now(now - 300, now, s),
            format!("5 {}", s.time_minutes_ago)
        );
        let older = format_recent_time_with_now(now - 86_400 * 10, now, s);
        assert!(older.contains('-'));
    }
}
