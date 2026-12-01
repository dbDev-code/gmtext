//! Welcome page displayed when no document tabs are open.

use std::path::{Path, PathBuf};
use std::rc::Rc;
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
use crate::ui::styles::{active_style_spec, card_shadows, eyebrow_label};

const MOD_KEY: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Ctrl"
};

/// Display entry for a recent file with cached size and last-opened/modified timestamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentFileEntry {
    pub path: PathBuf,
    pub size_bytes: Option<u64>,
    pub timestamp_secs: Option<u64>,
    pub metadata_loaded: bool,
}

pub struct WelcomeProps<'a> {
    pub locale: Locale,
    pub recent_files: &'a [RecentFileEntry],
    pub recent_folder: Option<&'a Path>,
    pub saved_session_count: usize,
}

pub type WelcomeAction<V> = Box<dyn Fn(&mut V, &mut Window, &mut Context<V>) + 'static>;
pub type WelcomePathAction<V> = Rc<dyn Fn(&mut V, PathBuf, &mut Window, &mut Context<V>) + 'static>;

pub struct WelcomeHandlers<V: 'static> {
    pub on_open_file: WelcomeAction<V>,
    pub on_open_folder: WelcomeAction<V>,
    pub on_open_recent_folder: WelcomePathAction<V>,
    pub on_restore_session: WelcomeAction<V>,
    pub on_open_recent: WelcomePathAction<V>,
    pub on_remove_recent: WelcomePathAction<V>,
    pub on_clear_recent: WelcomeAction<V>,
}

pub fn render_welcome<V: 'static>(
    props: WelcomeProps<'_>,
    handlers: WelcomeHandlers<V>,
    cx: &mut Context<V>,
) -> impl IntoElement {
    let s = strings(props.locale);
    let colors = cx.theme().colors;
    let is_dark = cx.theme().is_dark();
    let style = active_style_spec(cx);

    let shortcuts: [(String, &'static str); 10] = [
        (format!("{MOD_KEY}+O"), s.shortcut_open_file),
        (format!("{MOD_KEY}+P"), s.shortcut_quick_open),
        (format!("{MOD_KEY}+Shift+P"), s.shortcut_command_palette),
        (format!("{MOD_KEY}+F"), s.shortcut_search),
        (format!("{MOD_KEY}+G"), s.shortcut_goto_line),
        (format!("F2 / {MOD_KEY}+F2"), s.shortcut_bookmark),
        (format!("{MOD_KEY}+1 / 2 / 3"), s.shortcut_modes),
        ("Alt+Z".to_string(), s.shortcut_wrap),
        (format!("{MOD_KEY}+B"), s.shortcut_sidebar),
        (format!("{MOD_KEY}+,"), s.shortcut_settings),
    ];

    let recent_folder_info = props.recent_folder.map(|folder| {
        let name = folder
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| folder.display().to_string());
        (folder.to_path_buf(), name)
    });

    let WelcomeHandlers {
        on_open_file,
        on_open_folder,
        on_open_recent_folder,
        on_restore_session,
        on_open_recent,
        on_remove_recent,
        on_clear_recent,
    } = handlers;

    div()
        .id("welcome-screen")
        .size_full()
        .overflow_y_scroll()
        .bg(colors.background)
        .flex()
        .items_center()
        .justify_center()
        .p_6()
        .child(
            div()
                .w_full()
                .max_w(px(860.0))
                .flex()
                .flex_col()
                .gap_5()
                // Header
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3p5()
                        .child(
                            img("brand/gmtext.png")
                                .w(px(48.0))
                                .h(px(48.0))
                                .object_fit(gpui::ObjectFit::Contain)
                                .rounded(px(style.card_radius))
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
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_size(px(26.0))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(colors.foreground)
                                                .child(s.welcome_title),
                                        )
                                        .child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded(px(style.badge_radius))
                                                .when(style.wireframe_badges, |d| {
                                                    d.bg(gpui::transparent_black())
                                                        .border_1()
                                                        .border_color(colors.border)
                                                        .text_color(colors.foreground)
                                                })
                                                .when(!style.wireframe_badges, |d| {
                                                    d.bg(colors.muted)
                                                        .border_1()
                                                        .border_color(colors.border)
                                                        .text_color(colors.muted_foreground)
                                                })
                                                .text_size(px(11.0))
                                                .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .text_color(colors.muted_foreground)
                                        .child(s.welcome_subtitle),
                                ),
                        ),
                )
                // Primary actions
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("welcome-open-file")
                                .when(style.cta_outlined, |b| {
                                    b.outline()
                                        .bg(gpui::transparent_black())
                                        .border_color(colors.foreground)
                                        .text_color(colors.foreground)
                                })
                                .when(!style.cta_outlined, |b| b.primary())
                                .rounded(px(style.cta_radius))
                                .cursor_pointer()
                                .icon(LucideIcon::FileText)
                                .label(s.open_file)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    on_open_file(this, window, cx);
                                })),
                        )
                        .child(
                            Button::new("welcome-open-folder")
                                .outline()
                                .rounded(px(style.control_radius))
                                .when(style.secondary_outline_ink, |b| {
                                    b.bg(colors.popover)
                                        .border_color(colors.foreground.opacity(0.75))
                                })
                                .cursor_pointer()
                                .icon(LucideIcon::FolderOpen)
                                .label(s.open_folder)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    on_open_folder(this, window, cx);
                                })),
                        )
                        .when_some(recent_folder_info, |d, (folder_path, folder_name)| {
                            d.child(
                                Button::new("welcome-reopen-folder")
                                    .outline()
                                    .rounded(px(style.control_radius))
                                    .when(style.secondary_outline_ink, |b| {
                                        b.bg(colors.popover)
                                            .border_color(colors.foreground.opacity(0.75))
                                    })
                                    .cursor_pointer()
                                    .icon(LucideIcon::Folder)
                                    .label(format!("{}: {}", s.welcome_reopen_folder, folder_name))
                                    .tooltip(folder_path.display().to_string())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        on_open_recent_folder(
                                            this,
                                            folder_path.clone(),
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                        })
                        .when(props.saved_session_count > 0, |d| {
                            d.child(
                                Button::new("welcome-restore-session")
                                    .outline()
                                    .rounded(px(style.control_radius))
                                    .when(style.secondary_outline_ink, |b| {
                                        b.bg(colors.popover)
                                            .border_color(colors.foreground.opacity(0.75))
                                    })
                                    .cursor_pointer()
                                    .icon(LucideIcon::FileClock)
                                    .label(format!(
                                        "{} ({})",
                                        s.welcome_restore_session, props.saved_session_count
                                    ))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        on_restore_session(this, window, cx);
                                    })),
                            )
                        }),
                )
                // Recent files (protagonist) + Shortcuts (compact rail)
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_stretch()
                        .gap_5()
                        // Recent files card
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .p_4()
                                .rounded(px(style.card_radius))
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.popover)
                                .when(style.enable_shadow, |d| d.shadow(card_shadows(&style)))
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
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_size(px(if style.mono_eyebrow {
                                                            11.5
                                                        } else {
                                                            13.0
                                                        }))
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .text_color(colors.foreground)
                                                        .when(style.mono_eyebrow, |d| {
                                                            d.font_family(
                                                                cx.theme()
                                                                    .mono_font_family
                                                                    .clone(),
                                                            )
                                                        })
                                                        .child(eyebrow_label(s.recent_files, &style)),
                                                )
                                                .when(!props.recent_files.is_empty(), |d| {
                                                    d.child(
                                                        div()
                                                            .px_1p5()
                                                            .py_0p5()
                                                            .rounded_full()
                                                            .bg(colors.muted)
                                                            .text_size(px(10.5))
                                                            .text_color(colors.muted_foreground)
                                                            .child(
                                                                props.recent_files.len().to_string(),
                                                            ),
                                                    )
                                                }),
                                        )
                                        .when(!props.recent_files.is_empty(), |d| {
                                            d.child(
                                                Button::new("welcome-clear-recent")
                                                    .xsmall()
                                                    .ghost()
                                                    .cursor_pointer()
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
                                        .max_h(px(300.0))
                                        .overflow_y_scroll()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .when(props.recent_files.is_empty(), |d| {
                                            d.child(
                                                div()
                                                    .py_8()
                                                    .text_size(px(12.5))
                                                    .text_color(colors.muted_foreground)
                                                    .text_center()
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
                                        let parent_dir: SharedString = path
                                            .parent()
                                            .map(|p| p.display().to_string())
                                            .unwrap_or_default()
                                            .into();
                                        let full_tip: SharedString =
                                            path.display().to_string().into();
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
                                            (None, Some(ts)) if !entry.metadata_loaded => {
                                                format_recent_time(ts, props.locale).into()
                                            }
                                            (None, _) if !entry.metadata_loaded => "".into(),
                                            (None, _) => s.recent_missing.into(),
                                        };
                                        let is_missing =
                                            entry.metadata_loaded && entry.size_bytes.is_none();
                                        let path_clone = path.clone();
                                        let remove_path = path.clone();
                                        let cb = on_open_recent.clone();
                                        let remove_cb = on_remove_recent.clone();
                                        let (icon_name, icon_color) =
                                            file_icon_and_color(path, is_dark);

                                        div()
                                            .id(("recent-item", ix))
                                            .px_2p5()
                                            .py_2()
                                            .rounded(px(style.control_radius))
                                            .cursor_pointer()
                                            .hover(|st| st.bg(colors.list_hover))
                                            .tooltip(move |window, cx| {
                                                gpui_component::tooltip::Tooltip::new(
                                                    full_tip.clone(),
                                                )
                                                .build(window, cx)
                                            })
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cb(this, path_clone.clone(), window, cx);
                                            }))
                                            .flex()
                                            .items_center()
                                            .gap_2p5()
                                            .child(
                                                div()
                                                    .w(px(28.0))
                                                    .h(px(28.0))
                                                    .rounded(px((style.control_radius - 1.0).max(3.0)))
                                                    .bg(icon_color.opacity(0.12))
                                                    .flex_shrink_0()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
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
                                                            .child(parent_dir),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .when(!meta_label.is_empty(), |d| {
                                                        d.child(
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
                                                    })
                                                    .child(
                                                        div()
                                                            .id(("recent-remove", ix))
                                                            .w(px(20.0))
                                                            .h(px(20.0))
                                                            .rounded(px((style.control_radius - 2.0).max(2.0)))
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
                                        .px_3()
                                        .py_2()
                                        .rounded(px(style.control_radius))
                                        .bg(colors.muted)
                                        .border_1()
                                        .border_color(colors.border)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap_1p5()
                                        .text_size(px(11.5))
                                        .text_color(colors.muted_foreground)
                                        .child(Icon::new(LucideIcon::FilePlus).xsmall())
                                        .child(s.welcome_drop_hint),
                                ),
                        )
                        // Compact shortcuts rail
                        .child(
                            div()
                                .w(px(272.0))
                                .flex_shrink_0()
                                .p_4()
                                .rounded(px(style.card_radius))
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.popover)
                                .when(style.enable_shadow, |d| d.shadow(card_shadows(&style)))
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .child(
                                    div()
                                        .pb_1()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .text_size(px(if style.mono_eyebrow {
                                            11.5
                                        } else {
                                            13.0
                                        }))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(colors.foreground)
                                        .when(style.mono_eyebrow, |d| {
                                            d.font_family(
                                                cx.theme().mono_font_family.clone(),
                                            )
                                        })
                                        .child(Icon::new(LucideIcon::Keyboard).xsmall())
                                        .child(eyebrow_label(s.shortcuts_title, &style)),
                                )
                                .children(shortcuts.into_iter().map(|(keys, desc)| {
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .py_0p5()
                                        .text_size(px(11.5))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_color(colors.muted_foreground)
                                                .child(desc),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded(px((style.control_radius - 2.0).max(3.0)))
                                                .bg(colors.muted)
                                                .border_1()
                                                .border_color(colors.border)
                                                .text_size(px(10.5))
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
