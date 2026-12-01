//! Default file-opener list and Windows association actions.
//!
//! The grouped extension list is pure data: status rows are bucketed into
//! Text and Configs, empty buckets are omitted, and row order inside a bucket
//! follows the integration snapshot. Registration, removal, and the Explorer
//! context-menu toggle update [`super::SettingsState`] and leave GPUI notify
//! to the caller.

use std::path::Path;

use gpui::{
    AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Disableable as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_kit_assets::IconName as LucideIcon;

use crate::file_assoc::{ExtensionStatus, query_integration_status};
use crate::i18n::{Strings, strings};
use crate::ui::styles::active_style_spec;

use super::SettingsModal;
use super::state::SettingsState;
use super::widgets::{card_switch_row, settings_card};

/// One non-empty bucket in the default-opener list.
pub(super) struct ExtensionGroup<'a> {
    pub(super) label: &'static str,
    pub(super) rows: Vec<&'a ExtensionStatus>,
}

/// Extension buckets shown in the default-opener list, top to bottom.
pub(super) fn extension_groups(s: &Strings) -> [(&'static str, &'static [&'static str]); 2] {
    [
        (s.assoc_group_text, &[".txt", ".log", ".md"]),
        (s.assoc_group_configs, &[".json", ".toml", ".yaml"]),
    ]
}

/// Bucket `extensions` into `groups`, preserving snapshot order inside each bucket.
///
/// Groups with no matching extensions are dropped so the list does not render
/// an empty header or a divider for them.
pub(super) fn group_extension_rows<'a>(
    extensions: &'a [ExtensionStatus],
    groups: &[(&'static str, &'static [&'static str])],
) -> Vec<ExtensionGroup<'a>> {
    let mut grouped = Vec::new();
    for &(label, exts) in groups {
        let rows: Vec<_> = extensions
            .iter()
            .filter(|ext| exts.contains(&ext.ext))
            .collect();
        if !rows.is_empty() {
            grouped.push(ExtensionGroup { label, rows });
        }
    }
    grouped
}

pub(super) fn load_status(state: &mut SettingsState) {
    state.integration_status = query_integration_status();
}

/// Re-read integration state. Returns whether the snapshot changed.
pub(super) fn reload_status_if_changed(state: &mut SettingsState) -> bool {
    let next = query_integration_status();
    if next != state.integration_status {
        state.integration_status = next;
        true
    } else {
        false
    }
}

fn apply_register(state: &mut SettingsState, open_system_settings: bool) {
    let s = strings(state.config.locale);
    let result = match std::env::current_exe() {
        Ok(exe) => crate::file_assoc::register_file_associations(&exe),
        Err(err) => Err(err.into()),
    };
    match result {
        Ok(()) => {
            state.feedback = Some(s.assoc_feedback_registered.into());
            if open_system_settings && let Err(err) = crate::file_assoc::open_windows_default_apps()
            {
                tracing::warn!("Failed to open Windows default apps settings: {err}");
            }
        }
        Err(err) => {
            tracing::warn!("Failed to register file associations: {err}");
            state.feedback = Some(s.assoc_feedback_failed.into());
        }
    }
    state.integration_status = query_integration_status();
}

fn apply_unregister(state: &mut SettingsState) {
    let s = strings(state.config.locale);
    match crate::file_assoc::unregister_file_associations() {
        Ok(()) => state.feedback = Some(s.assoc_feedback_unregistered.into()),
        Err(err) => {
            tracing::warn!("Failed to remove file associations: {err}");
            state.feedback = Some(s.assoc_feedback_failed.into());
        }
    }
    state.integration_status = query_integration_status();
}

fn apply_context_menu(state: &mut SettingsState, enabled: bool) {
    let s = strings(state.config.locale);
    let result = match std::env::current_exe() {
        Ok(exe) => {
            crate::file_assoc::set_context_menu_enabled(enabled, &exe, s.assoc_context_menu_label)
        }
        Err(err) => Err(err.into()),
    };
    match result {
        Ok(()) => {
            state.feedback = Some(
                if enabled {
                    s.assoc_feedback_ctx_enabled
                } else {
                    s.assoc_feedback_ctx_disabled
                }
                .into(),
            );
        }
        Err(err) => {
            tracing::warn!("Failed to toggle Explorer context menu: {err}");
            state.feedback = Some(s.assoc_feedback_failed.into());
        }
    }
    state.integration_status = query_integration_status();
}

fn apply_refresh(state: &mut SettingsState) {
    state.feedback = None;
    state.integration_status = query_integration_status();
}

pub(super) fn render(
    state: &SettingsState,
    s: &Strings,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let status = &state.integration_status;
    let is_dark = cx.theme().is_dark();
    let (status_text, status_color) = if status.registered {
        (s.assoc_status_registered, colors.success)
    } else {
        (s.assoc_status_unregistered, colors.muted_foreground)
    };

    let spec = active_style_spec(cx);
    let warnings = div()
        .flex()
        .flex_col()
        .gap_1p5()
        .when(status.path_mismatch, |d| {
            d.child(assoc_warning(
                s.assoc_path_mismatch_warn,
                &colors,
                spec.control_radius,
            ))
        })
        .when(status.is_debug_build_path, |d| {
            d.child(assoc_warning(
                s.assoc_debug_path_notice,
                &colors,
                spec.control_radius,
            ))
        });
    let has_warnings = status.path_mismatch || status.is_debug_build_path;

    let header = div()
        .px_4()
        .pt_3p5()
        .pb_1()
        .flex()
        .flex_col()
        .gap_0p5()
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(colors.foreground)
                .child(s.settings_file_assoc),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(colors.muted_foreground)
                .child(s.settings_file_assoc_desc),
        )
        .when(has_warnings, |d| d.child(div().pt_2().child(warnings)));

    let groups = group_extension_rows(&status.extensions, &extension_groups(s));
    let mut list = div().flex().flex_col().pt_1p5();
    let mut row_ix = 0usize;
    for (group_ix, group) in groups.iter().enumerate() {
        if group_ix > 0 {
            list = list.child(
                div()
                    .h(px(1.0))
                    .mx_4()
                    .my_1p5()
                    .bg(colors.border.opacity(0.45)),
            );
        }
        list = list.child(
            div()
                .px_4()
                .pt_1p5()
                .pb_1()
                .text_size(px(11.0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(colors.muted_foreground.opacity(0.85))
                .child(group.label),
        );
        for ext in &group.rows {
            list = list.child(render_assoc_row(row_ix, ext, s, &colors, is_dark, cx));
            row_ix += 1;
        }
    }

    let footer = div()
        .px_4()
        .py_2p5()
        .border_t_1()
        .border_color(colors.border.opacity(0.55))
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(status_color))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(status_color)
                        .child(status_text),
                ),
        )
        .child(div().flex_1())
        .when(status.path_mismatch, |d| {
            d.child(
                Button::new("assoc-update-path")
                    .small()
                    .outline()
                    .cursor_pointer()
                    .icon(LucideIcon::RefreshCw)
                    .label(s.assoc_update_path)
                    .on_click(cx.listener(|this, _, _, cx| {
                        apply_register(&mut this.state, false);
                        cx.notify();
                    })),
            )
        })
        .when(status.registered, |d| {
            d.child(
                Button::new("assoc-unregister")
                    .small()
                    .outline()
                    .cursor_pointer()
                    .icon(LucideIcon::Trash)
                    .label(s.assoc_unregister)
                    .on_click(cx.listener(|this, _, _, cx| {
                        apply_unregister(&mut this.state);
                        cx.notify();
                    })),
            )
        })
        .child(
            Button::new("assoc-refresh")
                .small()
                .ghost()
                .cursor_pointer()
                .icon(LucideIcon::RefreshCw)
                .tooltip(s.assoc_refresh)
                .on_click(cx.listener(|this, _, _, cx| {
                    apply_refresh(&mut this.state);
                    cx.notify();
                })),
        );

    let spec = active_style_spec(cx);
    settings_card(
        Some(s.settings_grp_system_integration),
        &colors,
        &spec,
        vec![
            div()
                .flex()
                .flex_col()
                .child(header)
                .child(list)
                .child(footer)
                .into_any_element(),
            card_switch_row(
                "assoc-context-menu",
                Some(LucideIcon::FolderOpen),
                s.settings_context_menu,
                s.settings_context_menu_desc,
                status.context_menu_enabled,
                &colors,
                &active_style_spec(cx),
                cx.listener(|this, checked: &bool, _, cx| {
                    apply_context_menu(&mut this.state, *checked);
                    cx.notify();
                }),
            ),
        ],
    )
    .into_any_element()
}

fn render_assoc_row(
    ix: usize,
    ext: &ExtensionStatus,
    s: &Strings,
    colors: &gpui_component::ThemeColor,
    is_dark: bool,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    let icon_path = format!("file{}", ext.ext);
    let (icon, accent) =
        crate::ui::common::file_icons::file_icon_and_color(Path::new(&icon_path), is_dark);
    let subtitle = row_subtitle(ext, s.assoc_status_other);
    let is_default = ext.is_default;

    let spec = active_style_spec(cx);

    div()
        .px_4()
        .py_2()
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .w(px(34.0))
                .h(px(34.0))
                .flex_shrink_0()
                .rounded(px(spec.control_radius))
                .bg(accent.opacity(0.14))
                .text_color(accent)
                .flex()
                .items_center()
                .justify_center()
                .child(gpui_component::Icon::new(icon).small()),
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
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(colors.foreground)
                        .child(assoc_type_label(ext.ext, s)),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(colors.muted_foreground)
                        .truncate()
                        .child(subtitle),
                ),
        )
        .child(if is_default {
            Button::new(("assoc-default-state", ix))
                .small()
                .disabled(true)
                .label(s.assoc_status_default)
                .into_any_element()
        } else {
            Button::new(("assoc-set-default", ix))
                .small()
                .cursor_pointer()
                .label(s.assoc_set_default)
                .tooltip(s.assoc_open_default_apps)
                .on_click(cx.listener(|this, _, _, cx| {
                    apply_register(&mut this.state, true);
                    cx.notify();
                }))
                .into_any_element()
        })
        .into_any_element()
}

fn row_subtitle(ext: &ExtensionStatus, other_label: &str) -> String {
    if ext.is_default {
        ext.ext.to_string()
    } else if let Some(handler) = ext.current_handler.as_deref() {
        format!("{} · {} {}", ext.ext, other_label, handler)
    } else {
        ext.ext.to_string()
    }
}

fn assoc_warning(
    text: &'static str,
    colors: &gpui_component::ThemeColor,
    radius: f32,
) -> AnyElement {
    div()
        .px_2p5()
        .py_1p5()
        .rounded(px(radius))
        .border_1()
        .border_color(colors.warning.opacity(0.35))
        .bg(colors.warning.opacity(0.12))
        .flex()
        .items_center()
        .gap_1p5()
        .text_size(px(11.0))
        .text_color(colors.warning)
        .child(gpui_component::Icon::new(LucideIcon::TriangleAlert).xsmall())
        .child(text)
        .into_any_element()
}

fn assoc_type_label(ext: &'static str, s: &Strings) -> &'static str {
    match ext {
        ".txt" => s.assoc_type_plain_text,
        ".log" => s.assoc_type_log,
        ".md" => s.assoc_type_markdown,
        ".json" => s.assoc_type_json,
        ".toml" => s.assoc_type_toml,
        ".yaml" => s.assoc_type_yaml,
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Locale;

    fn ext(name: &'static str, is_default: bool, handler: Option<&str>) -> ExtensionStatus {
        ExtensionStatus {
            ext: name,
            is_default,
            current_handler: handler.map(str::to_string),
        }
    }

    #[test]
    fn groups_follow_snapshot_order_and_skip_empty_buckets() {
        let s = strings(Locale::En);
        let extensions = vec![
            ext(".yaml", false, Some("Notepad")),
            ext(".txt", true, None),
            ext(".json", false, None),
            ext(".rs", false, None),
            ext(".md", false, None),
        ];

        let grouped = group_extension_rows(&extensions, &extension_groups(s));

        assert_eq!(grouped.len(), 2);
        assert_eq!(grouped[0].label, s.assoc_group_text);
        assert_eq!(
            grouped[0]
                .rows
                .iter()
                .map(|row| row.ext)
                .collect::<Vec<_>>(),
            vec![".txt", ".md"]
        );
        assert_eq!(grouped[1].label, s.assoc_group_configs);
        assert_eq!(
            grouped[1]
                .rows
                .iter()
                .map(|row| row.ext)
                .collect::<Vec<_>>(),
            vec![".yaml", ".json"]
        );
    }

    #[test]
    fn empty_snapshot_renders_no_groups() {
        let s = strings(Locale::En);
        let grouped = group_extension_rows(&[], &extension_groups(s));
        assert!(grouped.is_empty());
    }

    #[test]
    fn row_subtitle_names_the_other_handler_only_when_not_default() {
        let other = "Currently";
        assert_eq!(
            row_subtitle(&ext(".txt", true, Some("Gmtext")), other),
            ".txt"
        );
        assert_eq!(row_subtitle(&ext(".md", false, None), other), ".md");
        assert_eq!(
            row_subtitle(&ext(".json", false, Some("Code")), other),
            ".json · Currently Code"
        );
    }

    #[test]
    fn type_labels_use_catalog_copy_and_fall_back_to_the_extension() {
        let s = strings(Locale::En);
        assert_eq!(assoc_type_label(".txt", s), s.assoc_type_plain_text);
        assert_eq!(assoc_type_label(".log", s), s.assoc_type_log);
        assert_eq!(assoc_type_label(".md", s), s.assoc_type_markdown);
        assert_eq!(assoc_type_label(".json", s), s.assoc_type_json);
        assert_eq!(assoc_type_label(".toml", s), s.assoc_type_toml);
        assert_eq!(assoc_type_label(".yaml", s), s.assoc_type_yaml);
        assert_eq!(assoc_type_label(".rs", s), ".rs");
    }
}
