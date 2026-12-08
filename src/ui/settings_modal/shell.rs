//! Popup chrome for the settings modal.
//!
//! Draws the backdrop, the grouped navigation rail with live search, the
//! section header, and either search results or the active panel.

use gpui::{
    AnyElement, Context, Entity, InteractiveElement as _, IntoElement, MouseButton, ParentElement,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled, div,
    prelude::FluentBuilder as _, px, relative,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputState};
use gpui_component::{FocusableExt as _, Sizable as _};
use gpui_kit_assets::IconName as LucideIcon;

use crate::i18n::Strings;
use crate::ui::styles::{UiStyleSpec, active_style_spec, eyebrow_label, modal_shadows};

use super::state::SettingSearchHit;
use super::{SettingsModal, SettingsSection};

const MOD_KEY: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Ctrl"
};

#[allow(clippy::too_many_arguments)]
pub(super) fn render(
    section: SettingsSection,
    feedback: Option<SharedString>,
    has_update_badge: bool,
    search_input: &Entity<InputState>,
    form_scroll_handle: &ScrollHandle,
    has_query: bool,
    search_hits: Option<Vec<SettingSearchHit>>,
    s: &Strings,
    content: AnyElement,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let is_dark = cx.theme().is_dark();
    let spec = active_style_spec(cx);
    let mono_font = cx.theme().mono_font_family.clone();

    let primary_nav = [
        (
            SettingsSection::General,
            LucideIcon::SlidersHorizontal,
            s.settings_sec_general,
        ),
        (
            SettingsSection::Appearance,
            LucideIcon::Palette,
            s.settings_sec_appearance,
        ),
        (
            SettingsSection::Reading,
            LucideIcon::Type,
            s.settings_sec_reading,
        ),
        (
            SettingsSection::Markdown,
            LucideIcon::BookOpen,
            s.settings_sec_markdown,
        ),
    ];

    let secondary_nav = [
        (
            SettingsSection::ShortcutsData,
            LucideIcon::Keyboard,
            s.settings_sec_data,
        ),
        (
            SettingsSection::About,
            LucideIcon::Info,
            s.settings_sec_about,
        ),
    ];

    let (section_icon, section_title, section_desc) = if let Some(ref hits) = search_hits {
        let count_desc: SharedString =
            format!("{} · {}", s.settings_search_results_title, hits.len()).into();
        (
            LucideIcon::Search,
            SharedString::from(s.settings_search_results_title),
            count_desc,
        )
    } else {
        let (ic, title, desc) = section_meta(section, s);
        (ic, SharedString::from(title), SharedString::from(desc))
    };

    let main_body = if let Some(hits) = search_hits {
        render_search_results(hits, s, cx)
    } else {
        content
    };

    div()
        .id("settings-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(colors.overlay)
        .occlude()
        .on_scroll(|_, _, cx| {
            cx.stop_propagation();
        })
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| this.close(cx)),
        )
        .child(
            div()
                .id("settings-modal-card")
                .role(gpui::Role::Dialog)
                .w(px(940.0))
                .h(px(640.0))
                .max_w(relative(0.94))
                .max_h(relative(0.92))
                .rounded(px(spec.panel_radius))
                .border_1()
                .border_color(colors.border)
                .bg(colors.background)
                .when(spec.enable_shadow, |d| d.shadow(modal_shadows(&spec)))
                .overflow_hidden()
                .flex()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    div()
                        .w(px(228.0))
                        .flex_shrink_0()
                        .h_full()
                        .rounded_tl(px((spec.panel_radius - 1.0).max(0.0)))
                        .rounded_bl(px((spec.panel_radius - 1.0).max(0.0)))
                        .bg(colors.sidebar)
                        .border_r_1()
                        .border_color(colors.border)
                        .px_3()
                        .py_4()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px_1p5()
                                .pb_3()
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
                                                .w(px(26.0))
                                                .h(px(26.0))
                                                .rounded(px(spec.control_radius))
                                                .when(spec.wireframe_badges, |d| {
                                                    d.bg(gpui::transparent_black())
                                                        .border_1()
                                                        .border_color(colors.border)
                                                        .text_color(colors.foreground)
                                                })
                                                .when(
                                                    !spec.wireframe_badges
                                                        && spec.restrained_chrome_accent,
                                                    |d| {
                                                        d.bg(colors.muted)
                                                            .border_1()
                                                            .border_color(colors.border)
                                                            .text_color(colors.foreground)
                                                    },
                                                )
                                                .when(
                                                    !spec.wireframe_badges
                                                        && !spec.restrained_chrome_accent,
                                                    |d| {
                                                        d.bg(colors.primary.opacity(0.14))
                                                            .text_color(colors.primary)
                                                    },
                                                )
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    gpui_component::Icon::new(LucideIcon::Settings)
                                                        .xsmall(),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(14.5))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(colors.foreground)
                                                .child(s.settings_title),
                                        ),
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(spec.badge_radius))
                                        .when(spec.wireframe_badges, |d| {
                                            d.bg(gpui::transparent_black())
                                                .border_1()
                                                .border_color(colors.border)
                                                .text_color(colors.foreground)
                                        })
                                        .when(!spec.wireframe_badges, |d| {
                                            d.bg(colors.muted.opacity(0.75))
                                                .text_color(colors.muted_foreground)
                                        })
                                        .text_size(px(10.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                                ),
                        )
                        .child(
                            div()
                                .pb_3p5()
                                .on_action(cx.listener(
                                    move |this, _: &gpui_component::input::Escape, window, cx| {
                                        if !this.search_query(cx).trim().is_empty() {
                                            cx.stop_propagation();
                                            this.clear_search(window, cx);
                                        }
                                    },
                                ))
                                .child(
                                    div()
                                        .h(px(32.0))
                                        .when(spec.pill_search_bar, |d| d.px_3())
                                        .when(!spec.pill_search_bar, |d| d.px_2p5())
                                        .rounded(px(if spec.pill_search_bar {
                                            9999.0
                                        } else {
                                            spec.control_radius
                                        }))
                                        .border_1()
                                        .border_color(colors.border.opacity(0.85))
                                        .bg(colors.background)
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_color(colors.muted_foreground)
                                                .child(
                                                    gpui_component::Icon::new(LucideIcon::Search)
                                                        .xsmall(),
                                                ),
                                        )
                                        .child(
                                            div().flex_1().min_w_0().child(
                                                Input::new(search_input)
                                                    .small()
                                                    .appearance(false)
                                                    .bordered(false)
                                                    .focus_ring(false)
                                                    .w_full(),
                                            ),
                                        )
                                        .when(has_query, |d| {
                                            d.child(
                                                Button::new("settings-search-clear")
                                                    .xsmall()
                                                    .ghost()
                                                    .cursor_pointer()
                                                    .icon(LucideIcon::Close)
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.clear_search(window, cx);
                                                        },
                                                    )),
                                            )
                                        }),
                                ),
                        )
                        .child(nav_group_header(
                            s.settings_nav_grp_prefs,
                            &colors,
                            &spec,
                            &mono_font,
                        ))
                        .child(
                            div().flex().flex_col().gap_0p5().children(
                                primary_nav
                                    .into_iter()
                                    .enumerate()
                                    .map(|(ix, (sec, ic, lbl))| {
                                        render_nav_item(
                                            section, has_query, false, ix, sec, ic, lbl, &spec, cx,
                                        )
                                    }),
                            ),
                        )
                        .child(div().pt_3p5().child(nav_group_header(
                            s.settings_nav_grp_system,
                            &colors,
                            &spec,
                            &mono_font,
                        )))
                        .child(
                            div().flex().flex_col().gap_0p5().children(
                                secondary_nav.into_iter().enumerate().map(
                                    |(ix, (sec, ic, lbl))| {
                                        render_nav_item(
                                            section,
                                            has_query,
                                            has_update_badge && sec == SettingsSection::About,
                                            10 + ix,
                                            sec,
                                            ic,
                                            lbl,
                                            &spec,
                                            cx,
                                        )
                                    },
                                ),
                            ),
                        )
                        .child(
                            div()
                                .mt_auto()
                                .pt_3()
                                .px_1p5()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .when_some(feedback, |d, msg| {
                                    d.child(
                                        div()
                                            .px_2p5()
                                            .py_1p5()
                                            .rounded(px(spec.control_radius))
                                            .when(spec.wireframe_badges, |d| {
                                                d.bg(gpui::transparent_black())
                                                    .border_1()
                                                    .border_color(colors.border)
                                                    .text_color(colors.foreground)
                                            })
                                            .when(!spec.wireframe_badges, |d| {
                                                d.bg(colors.primary.opacity(0.14))
                                                    .border_1()
                                                    .border_color(colors.primary.opacity(0.35))
                                                    .text_color(colors.primary)
                                            })
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .text_size(px(11.5))
                                            .child(
                                                gpui_component::Icon::new(LucideIcon::Check)
                                                    .xsmall(),
                                            )
                                            .child(div().truncate().child(msg)),
                                    )
                                })
                                .child(
                                    div()
                                        .pt_2()
                                        .border_t_1()
                                        .border_color(colors.border.opacity(0.5))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .text_size(px(11.0))
                                        .text_color(colors.muted_foreground.opacity(0.8))
                                        .child(s.app_name)
                                        .child(
                                            div()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded(px((spec.control_radius - 2.0).max(2.0)))
                                                .bg(colors.muted.opacity(if is_dark {
                                                    0.65
                                                } else {
                                                    0.8
                                                }))
                                                .border_1()
                                                .border_color(colors.border.opacity(0.75))
                                                .font_family(cx.theme().mono_font_family.clone())
                                                .text_size(px(10.0))
                                                .child(format!("{MOD_KEY}+,")),
                                        ),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .rounded_tr(px((spec.panel_radius - 1.0).max(0.0)))
                        .rounded_br(px((spec.panel_radius - 1.0).max(0.0)))
                        .bg(colors.background)
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px_7()
                                .pt_5()
                                .pb_4()
                                .border_b_1()
                                .border_color(colors.border.opacity(0.55))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_4()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap_3()
                                        .child(
                                            div()
                                                .w(px(34.0))
                                                .h(px(34.0))
                                                .rounded(px(spec.control_radius))
                                                .when(spec.wireframe_badges, |d| {
                                                    d.bg(gpui::transparent_black())
                                                        .border_1()
                                                        .border_color(colors.border)
                                                        .text_color(colors.foreground)
                                                })
                                                .when(
                                                    !spec.wireframe_badges
                                                        && spec.restrained_chrome_accent,
                                                    |d| {
                                                        d.bg(colors.muted)
                                                            .border_1()
                                                            .border_color(colors.border)
                                                            .text_color(colors.foreground)
                                                    },
                                                )
                                                .when(
                                                    !spec.wireframe_badges
                                                        && !spec.restrained_chrome_accent,
                                                    |d| {
                                                        d.bg(colors.primary.opacity(0.12))
                                                            .border_1()
                                                            .border_color(
                                                                colors.primary.opacity(0.24),
                                                            )
                                                            .text_color(colors.primary)
                                                    },
                                                )
                                                .flex_shrink_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    gpui_component::Icon::new(section_icon).small(),
                                                ),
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
                                                        .text_size(px(17.5))
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .text_color(colors.foreground)
                                                        .truncate()
                                                        .child(section_title),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .text_color(colors.muted_foreground)
                                                        .truncate()
                                                        .child(section_desc),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded(px(spec.badge_radius))
                                                .bg(colors.muted.opacity(0.6))
                                                .border_1()
                                                .border_color(colors.border.opacity(0.75))
                                                .text_size(px(10.5))
                                                .text_color(colors.muted_foreground)
                                                .child(s.settings_esc_hint),
                                        )
                                        .child(
                                            Button::new("settings-close-x")
                                                .small()
                                                .ghost()
                                                .cursor_pointer()
                                                .icon(LucideIcon::Close)
                                                .on_click(
                                                    cx.listener(|this, _, _, cx| this.close(cx)),
                                                ),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .id("settings-form-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .track_scroll(form_scroll_handle)
                                .px_7()
                                .py_5()
                                .child(main_body),
                        ),
                ),
        )
        .into_any_element()
}

fn nav_group_header(
    label: &'static str,
    colors: &gpui_component::ThemeColor,
    spec: &crate::ui::styles::UiStyleSpec,
    mono_font: &gpui::SharedString,
) -> gpui::Div {
    div()
        .px_2p5()
        .pb_1p5()
        .text_size(px(if spec.mono_eyebrow { 10.0 } else { 10.5 }))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(colors.muted_foreground.opacity(0.78))
        .when(spec.mono_eyebrow, |d| d.font_family(mono_font.clone()))
        .child(eyebrow_label(label, spec))
}

fn render_search_results(
    hits: Vec<SettingSearchHit>,
    s: &Strings,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let spec = active_style_spec(cx);
    if hits.is_empty() {
        return div()
            .h(px(280.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                div()
                    .w(px(44.0))
                    .h(px(44.0))
                    .rounded_full()
                    .bg(colors.muted.opacity(0.65))
                    .text_color(colors.muted_foreground)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(gpui_component::Icon::new(LucideIcon::Search).size(px(18.0))),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(colors.muted_foreground)
                    .child(s.settings_search_empty),
            )
            .into_any_element();
    }

    div()
        .flex()
        .flex_col()
        .gap_2p5()
        .children(hits.into_iter().enumerate().map(|(ix, hit)| {
            let target_sec = hit.section;
            div()
                .id(("settings-search-hit", ix))
                .px_4()
                .py_3()
                .rounded(px(spec.card_radius))
                .border_1()
                .border_color(colors.border.opacity(0.75))
                .bg(colors.popover)
                .cursor_pointer()
                .hover(|st| {
                    st.border_color(colors.primary.opacity(0.6))
                        .bg(colors.list_hover.opacity(0.55))
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.jump_to_search_hit(target_sec, window, cx);
                }))
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .w(px(30.0))
                                .h(px(30.0))
                                .rounded(px(spec.control_radius))
                                .when(spec.wireframe_badges, |d| {
                                    d.bg(gpui::transparent_black())
                                        .border_1()
                                        .border_color(colors.border)
                                        .text_color(colors.foreground)
                                })
                                .when(!spec.wireframe_badges, |d| {
                                    d.bg(colors.muted.opacity(0.7))
                                        .border_1()
                                        .border_color(colors.border.opacity(0.5))
                                        .text_color(colors.muted_foreground)
                                })
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(gpui_component::Icon::new(hit.icon).small()),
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
                                        .text_size(px(13.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(colors.foreground)
                                        .truncate()
                                        .child(hit.title),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(colors.muted_foreground)
                                        .truncate()
                                        .child(hit.desc),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(spec.badge_radius))
                                .when(spec.wireframe_badges, |d| {
                                    d.bg(gpui::transparent_black())
                                        .border_1()
                                        .border_color(colors.border)
                                        .text_color(colors.foreground)
                                })
                                .when(
                                    !spec.wireframe_badges && spec.restrained_chrome_accent,
                                    |d| {
                                        d.bg(colors.muted)
                                            .border_1()
                                            .border_color(colors.border)
                                            .text_color(colors.foreground)
                                    },
                                )
                                .when(
                                    !spec.wireframe_badges && !spec.restrained_chrome_accent,
                                    |d| {
                                        d.bg(colors.primary.opacity(0.1)).text_color(colors.primary)
                                    },
                                )
                                .text_size(px(11.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(hit.section_label),
                        )
                        .child(
                            div()
                                .text_color(colors.muted_foreground)
                                .child(gpui_component::Icon::new(LucideIcon::ArrowRight).xsmall()),
                        ),
                )
        }))
        .into_any_element()
}

fn section_meta(section: SettingsSection, s: &Strings) -> (LucideIcon, &'static str, &'static str) {
    match section {
        SettingsSection::General => (
            LucideIcon::SlidersHorizontal,
            s.settings_sec_general,
            s.settings_sec_general_desc,
        ),
        SettingsSection::Appearance => (
            LucideIcon::Palette,
            s.settings_sec_appearance,
            s.settings_sec_appearance_desc,
        ),
        SettingsSection::Reading => (
            LucideIcon::Type,
            s.settings_sec_reading,
            s.settings_sec_reading_desc,
        ),
        SettingsSection::Markdown => (
            LucideIcon::BookOpen,
            s.settings_sec_markdown,
            s.settings_sec_markdown_desc,
        ),
        SettingsSection::ShortcutsData => (
            LucideIcon::Keyboard,
            s.settings_sec_data,
            s.settings_sec_data_desc,
        ),
        SettingsSection::About => (
            LucideIcon::Info,
            s.settings_sec_about,
            s.settings_sec_about_desc,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_nav_item(
    active_section: SettingsSection,
    searching: bool,
    show_dot: bool,
    ix: usize,
    sec: SettingsSection,
    icon: LucideIcon,
    label: &'static str,
    spec: &UiStyleSpec,
    cx: &mut Context<SettingsModal>,
) -> gpui::Stateful<gpui::Div> {
    let colors = cx.theme().colors;
    let is_dark = cx.theme().is_dark();
    let active = !searching && active_section == sec;
    let active_bg = if spec.wireframe_badges {
        colors.popover
    } else if spec.restrained_chrome_accent {
        if is_dark {
            colors.popover
        } else {
            colors.background
        }
    } else if is_dark {
        colors.list_active
    } else {
        colors.background
    };
    let indicator_color = if spec.wireframe_badges || spec.pill_sidebar_tabs {
        colors.foreground
    } else {
        colors.primary
    };
    let active_icon_color = if spec.wireframe_badges || spec.restrained_chrome_accent {
        colors.foreground
    } else {
        colors.primary
    };
    div()
        .id(("settings-nav", ix))
        .relative()
        .pl_3()
        .pr_2p5()
        .py_2()
        .rounded(px(if spec.pill_sidebar_tabs {
            9999.0
        } else {
            spec.control_radius
        }))
        .cursor_pointer()
        .border_1()
        .border_color(if active {
            if spec.wireframe_badges {
                colors.border
            } else {
                colors.border.opacity(0.75)
            }
        } else {
            gpui::transparent_black()
        })
        .bg(if active {
            active_bg
        } else {
            gpui::transparent_black()
        })
        .when(!active, |d| d.hover(|st| st.bg(colors.list_hover)))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.jump_to_search_hit(sec, window, cx);
        }))
        .when(active, |d| {
            d.child(
                div()
                    .absolute()
                    .left(px(4.0))
                    .top(px(8.0))
                    .w(px(3.0))
                    .h(px(16.0))
                    .rounded_full()
                    .bg(indicator_color),
            )
        })
        .flex()
        .items_center()
        .gap_2p5()
        .child(
            div()
                .flex_shrink_0()
                .text_color(if active {
                    active_icon_color
                } else {
                    colors.muted_foreground
                })
                .child(gpui_component::Icon::new(icon).small()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.5))
                .font_weight(if active {
                    gpui::FontWeight::SEMIBOLD
                } else {
                    gpui::FontWeight::NORMAL
                })
                .text_color(if active {
                    colors.foreground
                } else {
                    colors.sidebar_foreground
                })
                .truncate()
                .child(label),
        )
        .when(show_dot, |d| {
            d.child(
                div()
                    .w(px(6.0))
                    .h(px(6.0))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(colors.primary),
            )
        })
}
