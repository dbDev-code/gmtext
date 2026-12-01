//! Appearance section: theme mode cards, UI style previews, and UI font.

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_kit_assets::IconName as LucideIcon;

use crate::config::{ThemePreference, UiStyle};
use crate::i18n::Strings;
use crate::ui::styles::{StyleCardPreview, UiStyleSpec, style_spec};

use super::super::SettingsModal;
use super::super::state::SettingsState;
use super::super::widgets::{card_stacked_row, settings_card};

fn style_description(style: UiStyle, s: &Strings) -> &'static str {
    match style {
        UiStyle::Notion => s.style_notion_desc,
        UiStyle::Vercel => s.style_vercel_desc,
        UiStyle::Airbnb => s.style_airbnb_desc,
        UiStyle::SpaceX => s.style_spacex_desc,
    }
}

fn mini_window_thumb(
    primary_p: &StyleCardPreview,
    light_p: &StyleCardPreview,
    thumb_radius: f32,
    split_light_half: bool,
) -> gpui::Div {
    let left_half = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(primary_p.canvas)
        .flex()
        .flex_col()
        .child(
            div()
                .h(px(12.0))
                .px_1p5()
                .bg(primary_p.surface)
                .border_b_1()
                .border_color(primary_p.border)
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .w(px(4.0))
                        .h(px(4.0))
                        .rounded_full()
                        .bg(primary_p.primary),
                )
                .child(
                    div()
                        .w(px(16.0))
                        .h(px(3.0))
                        .rounded_full()
                        .bg(primary_p.muted),
                ),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .child(
                    div()
                        .w(px(26.0))
                        .h_full()
                        .bg(primary_p.surface)
                        .border_r_1()
                        .border_color(primary_p.border)
                        .p_1()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().h(px(2.5)).rounded_full().bg(primary_p.muted))
                        .child(
                            div()
                                .h(px(2.5))
                                .w(px(14.0))
                                .rounded_full()
                                .bg(primary_p.muted),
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
                                .w(px(40.0))
                                .rounded_full()
                                .bg(primary_p.primary),
                        )
                        .child(
                            div()
                                .h(px(3.0))
                                .w(px(54.0))
                                .rounded_full()
                                .bg(primary_p.muted),
                        ),
                ),
        );

    let mut frame = div()
        .h(px(56.0))
        .w_full()
        .rounded(px(thumb_radius))
        .overflow_hidden()
        .border_1()
        .border_color(primary_p.border)
        .flex()
        .child(left_half);

    if split_light_half {
        frame = frame.child(
            div()
                .flex_1()
                .h_full()
                .bg(light_p.canvas)
                .border_l_1()
                .border_color(light_p.border)
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(px(12.0))
                        .px_1p5()
                        .bg(light_p.surface)
                        .border_b_1()
                        .border_color(light_p.border)
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .w(px(12.0))
                                .h(px(3.0))
                                .rounded_full()
                                .bg(light_p.muted),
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
                                .w(px(32.0))
                                .rounded_full()
                                .bg(light_p.primary),
                        )
                        .child(
                            div()
                                .h(px(3.0))
                                .w(px(44.0))
                                .rounded_full()
                                .bg(light_p.muted),
                        ),
                ),
        );
    }

    frame
}

/// Draws a miniature window using the real tokens of one UI style.
fn style_preview(spec: UiStyleSpec) -> gpui::Div {
    let p = spec.preview;
    let card_radius = spec.card_radius * 0.55;
    let tab_radius = match spec.tab_indicator {
        crate::ui::styles::TabIndicatorKind::Bar => spec.control_radius * 0.5,
        crate::ui::styles::TabIndicatorKind::Hairline
        | crate::ui::styles::TabIndicatorKind::BottomUnderline
        | crate::ui::styles::TabIndicatorKind::Minimal => 0.0,
    };

    let cta = div()
        .h(px(9.0))
        .w(px(34.0))
        .rounded(px(spec.cta_radius))
        .when(spec.cta_outlined, |d| {
            d.bg(gpui::transparent_black())
                .border_1()
                .border_color(p.primary)
        })
        .when(!spec.cta_outlined, |d| d.bg(p.primary))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .h(px(1.5))
                .w(px(12.0))
                .rounded_full()
                .bg(if spec.cta_outlined {
                    p.primary
                } else {
                    p.on_primary
                }),
        );

    div()
        .h(px(84.0))
        .w_full()
        .rounded(px(spec.card_radius))
        .overflow_hidden()
        .border_1()
        .border_color(p.border)
        .bg(p.canvas)
        .flex()
        .flex_col()
        .child(
            div()
                .h(px(15.0))
                .px_1p5()
                .bg(p.canvas)
                .border_b_1()
                .border_color(p.border)
                .flex()
                .items_center()
                .gap_1()
                .child(div().w(px(4.0)).h(px(4.0)).rounded_full().bg(p.primary))
                .child(div().w(px(4.0)).h(px(4.0)).rounded_full().bg(p.muted))
                .child(div().w(px(4.0)).h(px(4.0)).rounded_full().bg(p.border))
                .child(
                    div()
                        .ml_auto()
                        .w(px(34.0))
                        .h(px(7.0))
                        .rounded_t(px(tab_radius))
                        .bg(p.surface)
                        .border_1()
                        .border_color(
                            if spec.tab_indicator
                                == crate::ui::styles::TabIndicatorKind::BottomUnderline
                            {
                                gpui::transparent_black()
                            } else {
                                p.border
                            },
                        )
                        .when(
                            spec.tab_indicator
                                == crate::ui::styles::TabIndicatorKind::BottomUnderline,
                            |d| d.border_b_2().border_color(p.text),
                        ),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(
                    div()
                        .w(px(30.0))
                        .h_full()
                        .bg(p.surface)
                        .border_r_1()
                        .border_color(p.border)
                        .p_1()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().h(px(2.5)).rounded_full().bg(p.primary.opacity(0.7)))
                        .child(div().h(px(2.5)).w(px(16.0)).rounded_full().bg(p.muted))
                        .child(div().h(px(2.5)).w(px(12.0)).rounded_full().bg(p.muted)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .p_1p5()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .h(px(2.0))
                                        .w(px(14.0))
                                        .rounded(px(if spec.uppercase_eyebrow { 0.0 } else { 1.0 }))
                                        .bg(p.muted),
                                )
                                .child(
                                    div()
                                        .h(px(2.0))
                                        .w(px(22.0))
                                        .rounded(px(if spec.mono_eyebrow { 0.0 } else { 1.0 }))
                                        .bg(p.border),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .rounded(px(card_radius))
                                .border_1()
                                .border_color(p.border)
                                .bg(p.surface)
                                .p_1p5()
                                .flex()
                                .flex_col()
                                .justify_center()
                                .gap_1()
                                .child(
                                    div()
                                        .h(px(3.0))
                                        .w(px(38.0))
                                        .rounded_full()
                                        .bg(p.text.opacity(0.85)),
                                )
                                .child(div().h(px(2.0)).w(px(50.0)).rounded_full().bg(p.muted))
                                .child(
                                    div()
                                        .mt_0p5()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(cta)
                                        .child(
                                            div()
                                                .h(px(3.0))
                                                .w(px(18.0))
                                                .rounded(px(spec.markdown.inline_code_radius))
                                                .bg(p.muted.opacity(0.8)),
                                        )
                                        .child(
                                            div().w(px(3.0)).h(px(3.0)).rounded_full().bg(p.link),
                                        ),
                                ),
                        ),
                ),
        )
}

fn style_cards(
    state: &SettingsState,
    s: &Strings,
    is_dark: bool,
    cx: &mut Context<SettingsModal>,
) -> gpui::Div {
    let colors = cx.theme().colors;
    let mut rows = div().flex().flex_col().gap_3();
    let styles = UiStyle::all();

    for pair in styles.chunks(2) {
        let mut row = div().flex().items_stretch().gap_3();
        for &style in pair {
            let active = state.config.ui_style == style;
            let spec = style_spec(style, is_dark);
            let style_ix = UiStyle::all()
                .iter()
                .position(|candidate| *candidate == style)
                .unwrap_or(0);
            row = row.child(
                div()
                    .id(("set-ui-style", style_ix))
                    .flex_1()
                    .min_w_0()
                    .p_2p5()
                    .rounded(px(spec.card_radius))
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
                        colors.muted.opacity(if spec.is_dark { 0.24 } else { 0.20 })
                    })
                    .hover(|st| st.border_color(colors.primary.opacity(0.65)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.commit(cx, |cfg| cfg.ui_style = style);
                    }))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(style_preview(spec))
                    .child(
                        div()
                            .px_0p5()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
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
                                            .child(spec.style.label()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(colors.muted_foreground)
                                            .truncate()
                                            .child(style_description(style, s)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .w(px(8.0))
                                            .h(px(8.0))
                                            .rounded_full()
                                            .bg(spec.preview.canvas)
                                            .border_1()
                                            .border_color(spec.preview.border),
                                    )
                                    .child(
                                        div()
                                            .w(px(8.0))
                                            .h(px(8.0))
                                            .rounded_full()
                                            .bg(spec.preview.primary),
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
                                                    gpui_component::Icon::new(LucideIcon::Check)
                                                        .xsmall(),
                                                ),
                                        )
                                    }),
                            ),
                    ),
            );
        }
        rows = rows.child(row);
    }

    rows
}

pub(super) fn render(
    state: &SettingsState,
    s: &Strings,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let is_dark = cx.theme().is_dark();
    let active_spec = style_spec(state.config.ui_style, is_dark);
    let light_preview = style_spec(state.config.ui_style, false).preview;
    let dark_preview = style_spec(state.config.ui_style, true).preview;
    let thumb_radius = (active_spec.card_radius * 0.55).clamp(3.0, 9.0);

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
                    mini_window_thumb(&light_preview, &light_preview, thumb_radius, false)
                } else {
                    mini_window_thumb(&dark_preview, &light_preview, thumb_radius, split_thumb)
                };
                div()
                    .id(("card-theme", ix))
                    .flex_1()
                    .min_w_0()
                    .p_2p5()
                    .rounded(px(active_spec.card_radius))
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
                    .rounded(px(active_spec.badge_radius))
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
            &active_spec,
            vec![
                card_stacked_row(
                    Some(LucideIcon::Sun),
                    s.settings_theme_mode,
                    s.settings_theme_mode_desc,
                    &colors,
                    &active_spec,
                    theme_cards,
                ),
                card_stacked_row(
                    Some(LucideIcon::Palette),
                    s.settings_ui_style,
                    s.settings_ui_style_desc,
                    &colors,
                    &active_spec,
                    style_cards(state, s, is_dark, cx),
                ),
            ],
        ))
        .child(settings_card(
            None,
            &colors,
            &active_spec,
            vec![card_stacked_row(
                Some(LucideIcon::Type),
                s.settings_ui_font,
                s.settings_ui_font_desc,
                &colors,
                &active_spec,
                ui_font_chips,
            )],
        ))
        .into_any_element()
}
