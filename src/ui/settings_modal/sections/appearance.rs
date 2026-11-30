//! Appearance section: theme mode and miniature color-scheme cards.

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_kit_assets::IconName as LucideIcon;

use crate::config::{ColorScheme, ThemePreference};
use crate::i18n::Strings;

use super::super::SettingsModal;
use super::super::state::SettingsState;
use super::super::widgets::{
    card_inline_row, card_stacked_row, segment_item, segmented_track, settings_card,
};

struct SchemePreview {
    scheme: ColorScheme,
    label: &'static str,
    bg: gpui::Hsla,
    sidebar: gpui::Hsla,
    bar: gpui::Hsla,
    border: gpui::Hsla,
    accent: gpui::Hsla,
    line_a: gpui::Hsla,
    line_b: gpui::Hsla,
}

fn scheme_previews(is_dark: bool, s: &Strings) -> [SchemePreview; 3] {
    if is_dark {
        [
            SchemePreview {
                scheme: ColorScheme::Charcoal,
                label: s.scheme_charcoal,
                bg: gpui::rgb(0x181a1f).into(),
                sidebar: gpui::rgb(0x13151a).into(),
                bar: gpui::rgb(0x121419).into(),
                border: gpui::rgb(0x2c313d).into(),
                accent: gpui::rgb(0x6c9ef8).into(),
                line_a: gpui::rgb(0x8f96a6).into(),
                line_b: gpui::rgb(0x525a6a).into(),
            },
            SchemePreview {
                scheme: ColorScheme::Midnight,
                label: s.scheme_midnight,
                bg: gpui::rgb(0x131722).into(),
                sidebar: gpui::rgb(0x0e121b).into(),
                bar: gpui::rgb(0x0d1018).into(),
                border: gpui::rgb(0x28324a).into(),
                accent: gpui::rgb(0x7c8cf8).into(),
                line_a: gpui::rgb(0x8794b0).into(),
                line_b: gpui::rgb(0x4c5875).into(),
            },
            SchemePreview {
                scheme: ColorScheme::Paper,
                label: s.scheme_paper,
                bg: gpui::rgb(0x1c1a18).into(),
                sidebar: gpui::rgb(0x161412).into(),
                bar: gpui::rgb(0x151311).into(),
                border: gpui::rgb(0x36302a).into(),
                accent: gpui::rgb(0xd99b52).into(),
                line_a: gpui::rgb(0xa4998c).into(),
                line_b: gpui::rgb(0x5d544a).into(),
            },
        ]
    } else {
        [
            SchemePreview {
                scheme: ColorScheme::Charcoal,
                label: s.scheme_charcoal,
                bg: gpui::rgb(0xffffff).into(),
                sidebar: gpui::rgb(0xf5f6f8).into(),
                bar: gpui::rgb(0xf0f2f5).into(),
                border: gpui::rgb(0xdfe3ea).into(),
                accent: gpui::rgb(0x2563eb).into(),
                line_a: gpui::rgb(0x616977).into(),
                line_b: gpui::rgb(0xcbd5e1).into(),
            },
            SchemePreview {
                scheme: ColorScheme::Midnight,
                label: s.scheme_midnight,
                bg: gpui::rgb(0xf8fafc).into(),
                sidebar: gpui::rgb(0xf1f5f9).into(),
                bar: gpui::rgb(0xedf2f7).into(),
                border: gpui::rgb(0xdbe3ee).into(),
                accent: gpui::rgb(0x4f46e5).into(),
                line_a: gpui::rgb(0x64748b).into(),
                line_b: gpui::rgb(0xcbd5e1).into(),
            },
            SchemePreview {
                scheme: ColorScheme::Paper,
                label: s.scheme_paper,
                bg: gpui::rgb(0xfaf7f0).into(),
                sidebar: gpui::rgb(0xf2ede2).into(),
                bar: gpui::rgb(0xece6d9).into(),
                border: gpui::rgb(0xdcd3c0).into(),
                accent: gpui::rgb(0xb45309).into(),
                line_a: gpui::rgb(0x73685a).into(),
                line_b: gpui::rgb(0xd6ccb8).into(),
            },
        ]
    }
}

pub(super) fn render(
    state: &SettingsState,
    s: &Strings,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let is_dark = cx.theme().is_dark();

    let themes = [
        (ThemePreference::Dark, s.theme_dark, LucideIcon::Moon),
        (ThemePreference::Light, s.theme_light, LucideIcon::Sun),
        (
            ThemePreference::System,
            s.theme_system,
            LucideIcon::SlidersHorizontal,
        ),
    ];

    let theme_control = segmented_track(
        &colors,
        themes.into_iter().enumerate().map(|(ix, (pref, lbl, ic))| {
            let active = state.config.theme_mode == pref;
            segment_item(
                ("seg-theme", ix),
                lbl,
                Some(ic),
                active,
                is_dark,
                &colors,
                cx.listener(move |this, _, _, cx| {
                    this.commit(cx, |cfg| cfg.theme_mode = pref);
                }),
            )
        }),
    );

    let previews = scheme_previews(is_dark, s);
    let scheme_cards = div()
        .flex()
        .gap_3()
        .children(previews.into_iter().enumerate().map(|(ix, pv)| {
            let active = state.config.color_scheme == pv.scheme;
            let scheme = pv.scheme;
            div()
                .id(("set-scheme", ix))
                .flex_1()
                .min_w_0()
                .p_2()
                .rounded_lg()
                .cursor_pointer()
                .border_1()
                .border_color(if active {
                    colors.primary
                } else {
                    colors.border.opacity(0.8)
                })
                .bg(if active {
                    colors.primary.opacity(0.08)
                } else {
                    colors.muted.opacity(0.32)
                })
                .hover(|st| st.border_color(colors.primary.opacity(0.65)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.commit(cx, |cfg| cfg.color_scheme = scheme);
                }))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .h(px(58.0))
                        .w_full()
                        .rounded(px(6.0))
                        .overflow_hidden()
                        .border_1()
                        .border_color(pv.border)
                        .bg(pv.bg)
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .h(px(12.0))
                                .px_1p5()
                                .rounded_tl(px(5.0))
                                .rounded_tr(px(5.0))
                                .bg(pv.bar)
                                .border_b_1()
                                .border_color(pv.border)
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(div().w(px(4.0)).h(px(4.0)).rounded_full().bg(pv.accent))
                                .child(div().w(px(14.0)).h(px(3.0)).rounded_full().bg(pv.line_b)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .child(
                                    div()
                                        .w(px(28.0))
                                        .h_full()
                                        .rounded_bl(px(5.0))
                                        .bg(pv.sidebar)
                                        .border_r_1()
                                        .border_color(pv.border)
                                        .p_1()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .h(px(2.5))
                                                .rounded_full()
                                                .bg(pv.line_a.opacity(0.5)),
                                        )
                                        .child(
                                            div()
                                                .h(px(2.5))
                                                .w(px(14.0))
                                                .rounded_full()
                                                .bg(pv.line_b),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .p_1p5()
                                        .flex()
                                        .flex_col()
                                        .justify_center()
                                        .gap_1()
                                        .child(
                                            div()
                                                .h(px(3.0))
                                                .w(px(52.0))
                                                .rounded_full()
                                                .bg(pv.accent),
                                        )
                                        .child(
                                            div()
                                                .h(px(3.0))
                                                .w(px(76.0))
                                                .rounded_full()
                                                .bg(pv.line_a.opacity(0.65)),
                                        )
                                        .child(
                                            div()
                                                .h(px(3.0))
                                                .w(px(42.0))
                                                .rounded_full()
                                                .bg(pv.line_b),
                                        ),
                                ),
                        ),
                )
                .child(
                    div()
                        .px_0p5()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(if active {
                                    gpui::FontWeight::SEMIBOLD
                                } else {
                                    gpui::FontWeight::MEDIUM
                                })
                                .text_color(if active {
                                    colors.primary
                                } else {
                                    colors.foreground
                                })
                                .child(pv.label),
                        )
                        .when(active, |d| {
                            d.child(
                                div()
                                    .w(px(16.0))
                                    .h(px(16.0))
                                    .rounded_full()
                                    .bg(colors.primary)
                                    .text_color(colors.primary_foreground)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(gpui_component::Icon::new(LucideIcon::Check).xsmall()),
                            )
                        }),
                )
        }));

    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(settings_card(
            None,
            &colors,
            vec![
                card_inline_row(
                    s.settings_theme_mode,
                    s.settings_theme_mode_desc,
                    &colors,
                    theme_control,
                ),
                card_stacked_row(
                    s.settings_color_scheme,
                    s.settings_color_scheme_desc,
                    &colors,
                    scheme_cards,
                ),
            ],
        ))
        .into_any_element()
}
