//! Reading section: live type specimen, typography, wrap, and line numbers.

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_kit_assets::IconName as LucideIcon;

use crate::config::{DEFAULT_FONT_SIZE, MAX_FONT_SIZE, MIN_FONT_SIZE};
use crate::i18n::Strings;

use super::super::SettingsModal;
use super::super::state::SettingsState;
use super::super::widgets::{
    card_inline_row, card_stacked_row, card_switch_row, segment_item, segmented_track,
    settings_card,
};

pub(super) fn render(
    state: &SettingsState,
    s: &Strings,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let is_dark = cx.theme().is_dark();

    let line_heights = [
        (1.35f32, s.settings_lh_compact),
        (1.55f32, s.settings_lh_comfortable),
        (1.80f32, s.settings_lh_relaxed),
    ];

    let preview_font: SharedString = state
        .config
        .mono_font_family
        .as_deref()
        .map(|f| SharedString::from(f.to_string()))
        .unwrap_or_else(|| cx.theme().mono_font_family.clone());
    let preview_fs = state.config.font_size;
    let preview_lh = px((preview_fs * state.config.line_height).round().max(18.0));

    let sample_lines = [
        ("1", "fn open_mmap(path: &Path) -> Result<Document> {"),
        ("2", "    // 秒开 GB 级大文件 · Zero-copy UTF-8 & CJK"),
        ("3", "    Document::open_fast(path)"),
    ];

    let specimen_card = div()
        .rounded(px(12.0))
        .border_1()
        .border_color(colors.border.opacity(0.8))
        .bg(colors.popover)
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .px_3p5()
                .py_2()
                .rounded_tl(px(11.0))
                .rounded_tr(px(11.0))
                .border_b_1()
                .border_color(colors.border.opacity(0.45))
                .bg(colors.muted.opacity(0.35))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(colors.muted_foreground)
                        .child(s.settings_live_preview),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_color(colors.muted_foreground)
                        .child(format!(
                            "{} · {} px · {:.2}×",
                            state
                                .config
                                .mono_font_family
                                .as_deref()
                                .unwrap_or(s.settings_font_system_default),
                            preview_fs.round() as i32,
                            state.config.line_height
                        )),
                ),
        )
        .child(
            div()
                .px_3p5()
                .py_2p5()
                .rounded_bl(px(11.0))
                .rounded_br(px(11.0))
                .bg(colors.background)
                .font_family(preview_font)
                .text_size(px(preview_fs))
                .line_height(preview_lh)
                .flex()
                .flex_col()
                .children(sample_lines.into_iter().map(|(num, code)| {
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .when(state.config.show_line_numbers, |d| {
                            d.child(
                                div()
                                    .w(px(22.0))
                                    .text_right()
                                    .text_size(px((preview_fs * 0.85).max(10.5)))
                                    .text_color(colors.muted_foreground.opacity(0.65))
                                    .child(num),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(colors.foreground)
                                .child(code),
                        )
                })),
        );

    let font_size_stepper = div()
        .flex()
        .items_center()
        .gap_1p5()
        .when(
            (state.config.font_size - DEFAULT_FONT_SIZE).abs() > 0.1,
            |d| {
                d.child(
                    Button::new("set-fs-reset")
                        .xsmall()
                        .ghost()
                        .icon(LucideIcon::RotateCcw)
                        .tooltip(s.zoom_reset)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.commit(cx, |cfg| cfg.font_size = DEFAULT_FONT_SIZE);
                        })),
                )
            },
        )
        .child(
            div()
                .p(px(2.0))
                .rounded_lg()
                .bg(colors.muted.opacity(0.72))
                .border_1()
                .border_color(colors.border.opacity(0.65))
                .flex()
                .items_center()
                .gap_1()
                .child(
                    Button::new("set-fs-dec")
                        .xsmall()
                        .ghost()
                        .icon(LucideIcon::Minus)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.commit(cx, |cfg| {
                                cfg.font_size = (cfg.font_size - 1.0).max(MIN_FONT_SIZE);
                            });
                        })),
                )
                .child(
                    div()
                        .min_w(px(52.0))
                        .text_center()
                        .text_size(px(12.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_color(colors.foreground)
                        .child(format!("{} px", state.config.font_size.round() as i32)),
                )
                .child(
                    Button::new("set-fs-inc")
                        .xsmall()
                        .ghost()
                        .icon(LucideIcon::Plus)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.commit(cx, |cfg| {
                                cfg.font_size = (cfg.font_size + 1.0).min(MAX_FONT_SIZE);
                            });
                        })),
                ),
        );

    let lh_control = segmented_track(
        &colors,
        line_heights.into_iter().enumerate().map(|(ix, (lh, lbl))| {
            let active = (state.config.line_height - lh).abs() < 0.05;
            segment_item(
                ("seg-lh", ix),
                lbl,
                None,
                active,
                is_dark,
                &colors,
                cx.listener(move |this, _, _, cx| {
                    this.commit(cx, |cfg| cfg.line_height = lh);
                }),
            )
        }),
    );

    let presets: &[(&str, Option<&str>)] = &[
        (s.settings_font_system_default, None),
        ("Consolas", Some("Consolas")),
        ("Cascadia Code", Some("Cascadia Code")),
        ("JetBrains Mono", Some("JetBrains Mono")),
        ("Fira Code", Some("Fira Code")),
        ("Sarasa Mono SC", Some("Sarasa Mono SC")),
    ];
    let font_chips =
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .children(presets.iter().enumerate().map(|(ix, &(label, val))| {
                let active = state.config.mono_font_family.as_deref() == val;
                let val_owned = val.map(ToOwned::to_owned);
                div()
                    .id(("chip-mono-font", ix))
                    .px_3()
                    .py_1p5()
                    .rounded_lg()
                    .cursor_pointer()
                    .border_1()
                    .border_color(if active {
                        colors.primary
                    } else {
                        colors.border.opacity(0.75)
                    })
                    .bg(if active {
                        colors.primary.opacity(0.13)
                    } else {
                        colors.muted.opacity(0.4)
                    })
                    .when(!active, |d| d.hover(|st| st.bg(colors.list_hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.commit(cx, |cfg| cfg.mono_font_family = val_owned.clone());
                    }))
                    .text_size(px(12.0))
                    .font_weight(if active {
                        gpui::FontWeight::SEMIBOLD
                    } else {
                        gpui::FontWeight::NORMAL
                    })
                    .text_color(if active {
                        colors.primary
                    } else {
                        colors.foreground
                    })
                    .child(label.to_string())
            }));

    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(specimen_card)
        .child(settings_card(
            Some(s.settings_grp_typography),
            &colors,
            vec![
                card_inline_row(
                    s.settings_font_size,
                    s.settings_font_size_desc,
                    &colors,
                    font_size_stepper,
                ),
                card_inline_row(
                    s.settings_line_height,
                    s.settings_line_height_desc,
                    &colors,
                    lh_control,
                ),
                card_stacked_row(
                    s.settings_mono_font,
                    s.settings_mono_font_desc,
                    &colors,
                    font_chips,
                ),
            ],
        ))
        .child(settings_card(
            Some(s.settings_grp_view_display),
            &colors,
            vec![
                card_switch_row(
                    "set-word-wrap",
                    s.settings_word_wrap,
                    s.settings_word_wrap_desc,
                    state.config.word_wrap,
                    &colors,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.commit(cx, |cfg| cfg.word_wrap = *checked);
                    }),
                ),
                card_switch_row(
                    "set-line-numbers",
                    s.settings_line_numbers,
                    s.settings_line_numbers_desc,
                    state.config.show_line_numbers,
                    &colors,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.commit(cx, |cfg| cfg.show_line_numbers = *checked);
                    }),
                ),
            ],
        ))
        .into_any_element()
}
