//! Shortcuts and data section: shortcut grid, config path, recent files, reset.

use gpui::{
    AnyElement, ClipboardItem, Context, IntoElement, ParentElement, Styled, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_kit_assets::IconName as LucideIcon;

use crate::i18n::{Strings, strings};

use super::super::SettingsModal;
use super::super::state::SettingsState;
use super::super::widgets::settings_card;

pub(super) fn render(
    state: &SettingsState,
    s: &Strings,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let shortcuts = [
        ("Ctrl+O", s.shortcut_open_file),
        ("Ctrl+Shift+O", s.open_folder),
        ("Ctrl+P", s.shortcut_quick_open),
        ("Ctrl+Shift+P", s.shortcut_command_palette),
        ("Ctrl+F / F3", s.shortcut_search),
        ("Ctrl+G", s.shortcut_goto_line),
        ("Ctrl+1 / 2 / 3", s.shortcut_modes),
        ("Alt+Z", s.shortcut_wrap),
        ("Ctrl+B", s.shortcut_sidebar),
        ("Ctrl+=", s.zoom_in),
        ("Ctrl+-", s.zoom_out),
        ("Ctrl+0", s.zoom_reset),
        ("Ctrl+,", s.shortcut_settings),
        ("F5", s.reload_file),
    ];
    let mid = shortcuts.len().div_ceil(2);
    let (left_col, right_col) = shortcuts.split_at(mid);
    let mono_font = cx.theme().mono_font_family.clone();

    let render_col = |items: &[(&'static str, &'static str)]| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .children(items.iter().enumerate().map(|(ix, &(keys, desc))| {
                div()
                    .when(ix > 0, |d| {
                        d.border_t_1().border_color(colors.border.opacity(0.4))
                    })
                    .py_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .text_size(px(12.0))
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
                            .px_2()
                            .py_0p5()
                            .rounded_md()
                            .bg(colors.muted.opacity(0.75))
                            .border_1()
                            .border_color(colors.border.opacity(0.75))
                            .font_family(mono_font.clone())
                            .text_size(px(10.5))
                            .text_color(colors.foreground)
                            .child(keys),
                    )
            }))
    };

    let shortcuts_card = settings_card(
        Some(s.shortcuts_title),
        &colors,
        vec![
            div()
                .px_4()
                .py_2()
                .flex()
                .gap_6()
                .child(render_col(left_col))
                .child(div().w(px(1.0)).bg(colors.border.opacity(0.45)))
                .child(render_col(right_col))
                .into_any_element(),
        ],
    );

    let config_path_row = div()
        .px_4()
        .py_3p5()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(colors.foreground)
                .child(s.settings_config_path),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px_3()
                        .py_1p5()
                        .rounded_lg()
                        .border_1()
                        .border_color(colors.border.opacity(0.75))
                        .bg(colors.muted.opacity(0.4))
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_size(px(11.5))
                        .text_color(colors.muted_foreground)
                        .truncate()
                        .child(state.config_path.display().to_string()),
                )
                .child(
                    Button::new("set-copy-cfg-path")
                        .small()
                        .outline()
                        .icon(LucideIcon::Copy)
                        .tooltip(s.settings_copy_path)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let path = this.state.config_path.display().to_string();
                            cx.write_to_clipboard(ClipboardItem::new_string(path));
                            let copied = strings(this.state.config.locale).copied;
                            this.show_feedback(copied, cx);
                        })),
                )
                .child(
                    Button::new("set-open-cfg-dir")
                        .small()
                        .outline()
                        .icon(LucideIcon::FolderOpen)
                        .tooltip(s.settings_open_config_dir)
                        .on_click(cx.listener(|this, _, _, _| {
                            if let Some(parent) = this.state.config_path.parent() {
                                let _ = open::that(parent);
                            }
                        })),
                ),
        )
        .into_any_element();

    let data_actions_row = div()
        .px_4()
        .py_3()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            Button::new("set-clear-recent")
                .small()
                .outline()
                .icon(LucideIcon::Trash)
                .label(s.clear_recent)
                .on_click(cx.listener(|this, _, _, cx| this.clear_recent(cx))),
        )
        .child(
            Button::new("set-reset-defaults")
                .small()
                .danger()
                .icon(LucideIcon::RotateCcw)
                .label(if state.confirm_reset {
                    s.settings_confirm_reset
                } else {
                    s.settings_reset_defaults
                })
                .on_click(cx.listener(|this, _, _, cx| this.confirm_reset_defaults(cx))),
        )
        .into_any_element();

    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(shortcuts_card)
        .child(settings_card(
            Some(s.settings_grp_config_data),
            &colors,
            vec![config_path_row, data_actions_row],
        ))
        .into_any_element()
}
