//! Appearance section: visual theme mode cards, color-scheme previews, and UI font.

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
use super::super::widgets::{card_stacked_row, settings_card};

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

fn mini_window_thumb(
    bg: gpui::Hsla,
    bar: gpui::Hsla,
    sidebar: gpui::Hsla,
    border: gpui::Hsla,
    accent: gpui::Hsla,
    line: gpui::Hsla,
    split_light_half: bool,
) -> gpui::Div {
    let left_half = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(bg)
        .flex()
        .flex_col()
        .child(
            div()
                .h(px(12.0))
                .px_1p5()
                .bg(bar)
                .border_b_1()
                .border_color(border)
                .flex()
                .items_center()
                .gap_1()
                .child(div().w(px(4.0)).h(px(4.0)).rounded_full().bg(accent))
                .child(div().w(px(16.0)).h(px(3.0)).rounded_full().bg(line)),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .child(
                    div()
                        .w(px(26.0))
                        .h_full()
                        .bg(sidebar)
                        .border_r_1()
                        .border_color(border)
                        .p_1()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().h(px(2.5)).rounded_full().bg(line))
                        .child(div().h(px(2.5)).w(px(14.0)).rounded_full().bg(line)),
                )
                .child(
                    div()
                        .flex_1()
                        .p_1p5()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap_1()
                        .child(div().h(px(3.0)).w(px(40.0)).rounded_full().bg(accent))
                        .child(div().h(px(3.0)).w(px(54.0)).rounded_full().bg(line)),
                ),
        );

    let mut frame = div()
        .h(px(56.0))
        .w_full()
        .rounded(px(7.0))
        .overflow_hidden()
        .border_1()
        .border_color(border)
        .flex()
        .child(left_half);

    if split_light_half {
        let l_bg: gpui::Hsla = gpui::rgb(0xffffff).into();
        let l_bar: gpui::Hsla = gpui::rgb(0xf0f2f5).into();
        let l_border: gpui::Hsla = gpui::rgb(0xdfe3ea).into();
        let l_accent: gpui::Hsla = gpui::rgb(0x2563eb).into();
        let l_line: gpui::Hsla = gpui::rgb(0xcbd5e1).into();
        frame = frame.child(
            div()
                .flex_1()
                .h_full()
                .bg(l_bg)
                .border_l_1()
                .border_color(l_border)
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(px(12.0))
                        .px_1p5()
                        .bg(l_bar)
                        .border_b_1()
                        .border_color(l_border)
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().w(px(12.0)).h(px(3.0)).rounded_full().bg(l_line)),
                )
                .child(
                    div()
                        .flex_1()
                        .p_1p5()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap_1()
                        .child(div().h(px(3.0)).w(px(32.0)).rounded_full().bg(l_accent))
                        .child(div().h(px(3.0)).w(px(44.0)).rounded_full().bg(l_line)),
                ),
        );
    }

    frame
}

pub(super) fn render(
    state: &SettingsState,
    s: &Strings,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let is_dark = cx.theme().is_dark();

    let themes = [
        (
            ThemePreference::Dark,
            s.theme_dark,
            LucideIcon::Moon,
            false,
            false,
        ),
        (
            ThemePreference::Light,
            s.theme_light,
            LucideIcon::Sun,
            true,
            false,
        ),
        (
            ThemePreference::System,
            s.theme_system,
            LucideIcon::SlidersHorizontal,
            false,
            true,
        ),
    ];

    let theme_cards = div()
        .flex()
        .gap_3()
        .children(themes.into_iter().enumerate().map(
            |(ix, (pref, lbl, ic, light_thumb, split_thumb))| {
                let active = state.config.theme_mode == pref;
                let preview = if light_thumb {
                    mini_window_thumb(
                        gpui::rgb(0xffffff).into(),
                        gpui::rgb(0xf0f2f5).into(),
                        gpui::rgb(0xf5f6f8).into(),
                        gpui::rgb(0xdfe3ea).into(),
                        gpui::rgb(0x2563eb).into(),
                        gpui::rgb(0xcbd5e1).into(),
                        false,
                    )
                } else {
                    mini_window_thumb(
                        gpui::rgb(0x181a1f).into(),
                        gpui::rgb(0x121419).into(),
                        gpui::rgb(0x13151a).into(),
                        gpui::rgb(0x2c313d).into(),
                        gpui::rgb(0x6c9ef8).into(),
                        gpui::rgb(0x525a6a).into(),
                        split_thumb,
                    )
                };
                div()
                    .id(("card-theme", ix))
                    .flex_1()
                    .min_w_0()
                    .p_2p5()
                    .rounded_xl()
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
                        colors.muted.opacity(0.28)
                    })
                    .hover(|st| st.border_color(colors.primary.opacity(0.65)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.commit(cx, |cfg| cfg.theme_mode = pref);
                    }))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(preview)
                    .child(
                        div()
                            .px_0p5()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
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
                                    .child(gpui_component::Icon::new(ic).xsmall())
                                    .child(lbl),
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
                                        .child(
                                            gpui_component::Icon::new(LucideIcon::Check).xsmall(),
                                        ),
                                )
                            }),
                    )
            },
        ));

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
                .p_2p5()
                .rounded_xl()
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
                    colors.muted.opacity(0.28)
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
                        .h(px(70.0))
                        .w_full()
                        .rounded(px(7.0))
                        .overflow_hidden()
                        .border_1()
                        .border_color(pv.border)
                        .bg(pv.bg)
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .h(px(14.0))
                                .px_1p5()
                                .bg(pv.bar)
                                .border_b_1()
                                .border_color(pv.border)
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(div().w(px(4.5)).h(px(4.5)).rounded_full().bg(pv.accent))
                                .child(div().w(px(4.5)).h(px(4.5)).rounded_full().bg(pv.line_b))
                                .child(
                                    div()
                                        .ml_1()
                                        .px_1()
                                        .h(px(8.0))
                                        .w(px(28.0))
                                        .rounded_sm()
                                        .bg(pv.bg),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .child(
                                    div()
                                        .w(px(30.0))
                                        .h_full()
                                        .bg(pv.sidebar)
                                        .border_r_1()
                                        .border_color(pv.border)
                                        .p_1p5()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .h(px(2.5))
                                                .rounded_full()
                                                .bg(pv.line_a.opacity(0.55)),
                                        )
                                        .child(
                                            div()
                                                .h(px(2.5))
                                                .w(px(16.0))
                                                .rounded_full()
                                                .bg(pv.line_b),
                                        )
                                        .child(
                                            div()
                                                .h(px(2.5))
                                                .w(px(12.0))
                                                .rounded_full()
                                                .bg(pv.line_b),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .p_2()
                                        .flex()
                                        .flex_col()
                                        .justify_center()
                                        .gap_1()
                                        .child(
                                            div()
                                                .h(px(3.5))
                                                .w(px(58.0))
                                                .rounded_full()
                                                .bg(pv.accent),
                                        )
                                        .child(
                                            div()
                                                .h(px(3.0))
                                                .w(px(84.0))
                                                .rounded_full()
                                                .bg(pv.line_a.opacity(0.65)),
                                        )
                                        .child(
                                            div()
                                                .h(px(3.0))
                                                .w(px(52.0))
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
                                .flex()
                                .items_center()
                                .gap_1p5()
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
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_0p5()
                                        .child(
                                            div()
                                                .w(px(7.0))
                                                .h(px(7.0))
                                                .rounded_full()
                                                .bg(pv.bg)
                                                .border_1()
                                                .border_color(pv.border),
                                        )
                                        .child(
                                            div()
                                                .w(px(7.0))
                                                .h(px(7.0))
                                                .rounded_full()
                                                .bg(pv.accent),
                                        ),
                                ),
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

    let ui_font_presets: &[(&str, Option<&str>)] = &[
        (s.settings_font_system_default, None),
        ("Segoe UI", Some("Segoe UI")),
        ("Microsoft YaHei UI", Some("Microsoft YaHei UI")),
        ("PingFang SC", Some("PingFang SC")),
        ("Noto Sans SC", Some("Noto Sans SC")),
    ];
    let ui_font_chips = div().flex().flex_wrap().items_center().gap_2().children(
        ui_font_presets
            .iter()
            .enumerate()
            .map(|(ix, &(label, val))| {
                let active = state.config.ui_font_family.as_deref() == val;
                let val_owned = val.map(ToOwned::to_owned);
                div()
                    .id(("chip-ui-font", ix))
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
                        this.commit(cx, |cfg| cfg.ui_font_family = val_owned.clone());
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
            }),
    );

    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(settings_card(
            None,
            &colors,
            vec![
                card_stacked_row(
                    Some(LucideIcon::Sun),
                    s.settings_theme_mode,
                    s.settings_theme_mode_desc,
                    &colors,
                    theme_cards,
                ),
                card_stacked_row(
                    Some(LucideIcon::Palette),
                    s.settings_color_scheme,
                    s.settings_color_scheme_desc,
                    &colors,
                    scheme_cards,
                ),
            ],
        ))
        .child(settings_card(
            None,
            &colors,
            vec![card_stacked_row(
                Some(LucideIcon::Type),
                s.settings_ui_font,
                s.settings_ui_font_desc,
                &colors,
                ui_font_chips,
            )],
        ))
        .into_any_element()
}
