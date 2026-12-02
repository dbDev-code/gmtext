//! Reading section: syntax-colored live type specimen, typography presets, wrap, and line numbers.

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_kit_assets::IconName as LucideIcon;

use crate::config::{
    DEFAULT_FONT_SIZE, DefaultDiffLayout, DefaultLineEnding, MAX_FONT_SIZE, MIN_FONT_SIZE,
};
use crate::i18n::Strings;
use crate::ui::styles::active_style_spec;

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
    let spec = active_style_spec(cx);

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

    let kw_color: gpui::Hsla = if is_dark {
        gpui::rgb(0xc678dd).into()
    } else {
        gpui::rgb(0x9333ea).into()
    };
    let fn_color: gpui::Hsla = colors.primary;
    let ty_color: gpui::Hsla = if is_dark {
        gpui::rgb(0xe5c07b).into()
    } else {
        gpui::rgb(0xb45309).into()
    };
    let comment_color: gpui::Hsla = if is_dark {
        gpui::rgb(0x7ec699).into()
    } else {
        gpui::rgb(0x15803d).into()
    };

    let code_row = |num: &'static str, active: bool, tokens: Vec<(gpui::Hsla, &'static str)>| {
        div()
            .px_3p5()
            .when(active, |d| {
                d.bg(colors.primary.opacity(if is_dark { 0.1 } else { 0.06 }))
            })
            .flex()
            .items_center()
            .gap_3()
            .when(state.config.show_line_numbers, |d| {
                d.child(
                    div()
                        .w(px(22.0))
                        .text_right()
                        .text_size(px((preview_fs * 0.85).max(10.5)))
                        .text_color(if active {
                            colors.primary
                        } else {
                            colors.muted_foreground.opacity(0.65)
                        })
                        .child(num),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .flex()
                    .items_center()
                    .children(
                        tokens
                            .into_iter()
                            .map(|(c, txt)| div().text_color(c).child(txt)),
                    ),
            )
    };

    let specimen_card = div()
        .rounded(px(spec.card_radius))
        .border_1()
        .border_color(colors.border.opacity(0.75))
        .bg(colors.popover)
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .px_3p5()
                .py_2()
                .border_b_1()
                .border_color(colors.border.opacity(0.45))
                .bg(colors.muted.opacity(0.35))
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(colors.muted_foreground)
                                .child(s.settings_live_preview),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px((spec.control_radius - 2.0).max(2.0)))
                                .bg(colors.background)
                                .border_1()
                                .border_color(colors.border.opacity(0.6))
                                .text_size(px(10.0))
                                .text_color(colors.muted_foreground)
                                .child(if state.config.word_wrap {
                                    s.status_wrap_on
                                } else {
                                    s.status_wrap_off
                                }),
                        ),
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
                .py_2p5()
                .bg(colors.background)
                .font_family(preview_font)
                .text_size(px(preview_fs))
                .line_height(preview_lh)
                .flex()
                .flex_col()
                .child(code_row(
                    "1",
                    false,
                    vec![
                        (kw_color, "fn "),
                        (fn_color, "open_mmap"),
                        (colors.foreground, "(path: &"),
                        (ty_color, "Path"),
                        (colors.foreground, ") -> "),
                        (ty_color, "Result"),
                        (colors.foreground, "<"),
                        (ty_color, "Document"),
                        (colors.foreground, "> {"),
                    ],
                ))
                .child(code_row(
                    "2",
                    true,
                    vec![(
                        comment_color,
                        "    // Fast native editing, diff, and zero-copy GB-scale viewing",
                    )],
                ))
                .child(code_row(
                    "3",
                    false,
                    vec![
                        (colors.foreground, "    "),
                        (ty_color, "Document"),
                        (colors.foreground, "::"),
                        (fn_color, "open_fast"),
                        (colors.foreground, "(path)"),
                    ],
                )),
        );

    let size_presets = [12.0f32, 14.0, 16.0, 18.0, 20.0];
    let font_size_controls = div()
        .flex()
        .items_center()
        .gap_2()
        .child(div().flex().items_center().gap_1().children(
            size_presets.into_iter().enumerate().map(|(ix, sz)| {
                let active = (state.config.font_size - sz).abs() < 0.25;
                div()
                    .id(("preset-fs", ix))
                    .px_2()
                    .py_1()
                    .rounded(px((spec.control_radius - 1.0).max(3.0)))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if active {
                        colors.primary
                    } else {
                        colors.border.opacity(0.65)
                    })
                    .bg(if active {
                        colors.primary.opacity(0.12)
                    } else {
                        colors.muted.opacity(0.35)
                    })
                    .when(!active, |d| d.hover(|st| st.bg(colors.list_hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.commit(cx, |cfg| cfg.font_size = sz);
                    }))
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(px(11.0))
                    .font_weight(if active {
                        gpui::FontWeight::SEMIBOLD
                    } else {
                        gpui::FontWeight::NORMAL
                    })
                    .text_color(if active {
                        colors.primary
                    } else {
                        colors.muted_foreground
                    })
                    .child(format!("{}", sz as i32))
            }),
        ))
        .when(
            (state.config.font_size - DEFAULT_FONT_SIZE).abs() > 0.1,
            |d| {
                d.child(
                    Button::new("set-fs-reset")
                        .xsmall()
                        .ghost()
                        .cursor_pointer()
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
                .rounded(px(spec.control_radius))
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
                        .cursor_pointer()
                        .icon(LucideIcon::Minus)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.commit(cx, |cfg| {
                                cfg.font_size = (cfg.font_size - 1.0).max(MIN_FONT_SIZE);
                            });
                        })),
                )
                .child(
                    div()
                        .min_w(px(48.0))
                        .text_center()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_color(colors.foreground)
                        .child(format!("{} px", state.config.font_size.round() as i32)),
                )
                .child(
                    Button::new("set-fs-inc")
                        .xsmall()
                        .ghost()
                        .cursor_pointer()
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
        &spec,
        line_heights.into_iter().enumerate().map(|(ix, (lh, lbl))| {
            let active = (state.config.line_height - lh).abs() < 0.05;
            segment_item(
                ("seg-lh", ix),
                lbl,
                None,
                active,
                is_dark,
                &colors,
                &spec,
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
                    .rounded(px(spec.badge_radius))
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
                    .when_some(val, |d, fam| d.font_family(fam))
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

    let tab_sizes = [2u8, 4, 8];
    let tab_size_control = segmented_track(
        &colors,
        &spec,
        tab_sizes.into_iter().enumerate().map(|(ix, size)| {
            let active = state.config.tab_size == size;
            segment_item(
                ("seg-tab-size", ix),
                size.to_string(),
                None,
                active,
                is_dark,
                &colors,
                &spec,
                cx.listener(move |this, _, _, cx| {
                    this.commit(cx, |cfg| cfg.tab_size = size);
                }),
            )
        }),
    );

    let line_endings = [
        (DefaultLineEnding::Auto, s.settings_eol_auto),
        (DefaultLineEnding::Lf, "LF"),
        (DefaultLineEnding::CrLf, "CRLF"),
    ];
    let line_ending_control = segmented_track(
        &colors,
        &spec,
        line_endings
            .into_iter()
            .enumerate()
            .map(|(ix, (eol, lbl))| {
                let active = state.config.default_line_ending == eol;
                segment_item(
                    ("seg-default-eol", ix),
                    lbl,
                    None,
                    active,
                    is_dark,
                    &colors,
                    &spec,
                    cx.listener(move |this, _, _, cx| {
                        this.commit(cx, |cfg| cfg.default_line_ending = eol);
                    }),
                )
            }),
    );

    let diff_layouts = [
        (DefaultDiffLayout::SideBySide, s.editor_diff_side_by_side),
        (DefaultDiffLayout::Unified, s.editor_diff_unified),
    ];
    let diff_layout_control = segmented_track(
        &colors,
        &spec,
        diff_layouts
            .into_iter()
            .enumerate()
            .map(|(ix, (layout, lbl))| {
                let active = state.config.default_diff_layout == layout;
                segment_item(
                    ("seg-diff-layout", ix),
                    lbl,
                    None,
                    active,
                    is_dark,
                    &colors,
                    &spec,
                    cx.listener(move |this, _, _, cx| {
                        this.commit(cx, |cfg| cfg.default_diff_layout = layout);
                    }),
                )
            }),
    );

    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(specimen_card)
        .child(settings_card(
            Some(s.settings_grp_typography),
            &colors,
            &spec,
            vec![
                card_inline_row(
                    Some(LucideIcon::Type),
                    s.settings_font_size,
                    s.settings_font_size_desc,
                    &colors,
                    &spec,
                    font_size_controls,
                ),
                card_inline_row(
                    Some(LucideIcon::SlidersHorizontal),
                    s.settings_line_height,
                    s.settings_line_height_desc,
                    &colors,
                    &spec,
                    lh_control,
                ),
                card_stacked_row(
                    Some(LucideIcon::Code),
                    s.settings_mono_font,
                    s.settings_mono_font_desc,
                    &colors,
                    &spec,
                    font_chips,
                ),
            ],
        ))
        .child(settings_card(
            Some(s.settings_grp_view_display),
            &colors,
            &spec,
            vec![
                card_switch_row(
                    "set-word-wrap",
                    Some(LucideIcon::TextWrap),
                    s.settings_word_wrap,
                    s.settings_word_wrap_desc,
                    state.config.word_wrap,
                    &colors,
                    &spec,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.commit(cx, |cfg| cfg.word_wrap = *checked);
                    }),
                ),
                card_switch_row(
                    "set-line-numbers",
                    Some(LucideIcon::ListOrdered),
                    s.settings_line_numbers,
                    s.settings_line_numbers_desc,
                    state.config.show_line_numbers,
                    &colors,
                    &spec,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.commit(cx, |cfg| cfg.show_line_numbers = *checked);
                    }),
                ),
            ],
        ))
        .child(settings_card(
            Some(s.settings_grp_editing_saving),
            &colors,
            &spec,
            vec![
                card_switch_row(
                    "set-auto-close",
                    Some(LucideIcon::Code),
                    s.settings_auto_close,
                    s.settings_auto_close_desc,
                    state.config.auto_close_brackets,
                    &colors,
                    &spec,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.commit(cx, |cfg| cfg.auto_close_brackets = *checked);
                    }),
                ),
                card_switch_row(
                    "set-insert-spaces",
                    Some(LucideIcon::ListOrdered),
                    s.settings_insert_spaces,
                    s.settings_insert_spaces_desc,
                    state.config.insert_spaces,
                    &colors,
                    &spec,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.commit(cx, |cfg| cfg.insert_spaces = *checked);
                    }),
                ),
                card_inline_row(
                    Some(LucideIcon::SlidersHorizontal),
                    s.settings_tab_size,
                    s.settings_tab_size_desc,
                    &colors,
                    &spec,
                    tab_size_control,
                ),
                card_inline_row(
                    Some(LucideIcon::FileCog),
                    s.settings_default_line_ending,
                    s.settings_default_line_ending_desc,
                    &colors,
                    &spec,
                    line_ending_control,
                ),
                card_switch_row(
                    "set-trim-trailing-ws",
                    Some(LucideIcon::Scissors),
                    s.settings_trim_trailing_ws,
                    s.settings_trim_trailing_ws_desc,
                    state.config.trim_trailing_whitespace,
                    &colors,
                    &spec,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.commit(cx, |cfg| cfg.trim_trailing_whitespace = *checked);
                    }),
                ),
                card_switch_row(
                    "set-ensure-final-nl",
                    Some(LucideIcon::Check),
                    s.settings_ensure_final_nl,
                    s.settings_ensure_final_nl_desc,
                    state.config.ensure_final_newline,
                    &colors,
                    &spec,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.commit(cx, |cfg| cfg.ensure_final_newline = *checked);
                    }),
                ),
            ],
        ))
        .child(settings_card(
            Some(s.settings_grp_diff),
            &colors,
            &spec,
            vec![card_inline_row(
                Some(LucideIcon::GitCompareArrows),
                s.settings_default_diff_layout,
                s.settings_default_diff_layout_desc,
                &colors,
                &spec,
                diff_layout_control,
            )],
        ))
        .into_any_element()
}
