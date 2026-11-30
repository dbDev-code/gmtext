//! Popup chrome for the settings modal.
//!
//! Draws the backdrop, the navigation rail, the section header, and the
//! scroll body. The active panel is passed in already built.

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px,
    relative,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_kit_assets::IconName as LucideIcon;

use crate::i18n::Strings;

use super::{SettingsModal, SettingsSection};

pub(super) fn render(
    section: SettingsSection,
    feedback: Option<SharedString>,
    s: &Strings,
    content: AnyElement,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    let colors = cx.theme().colors;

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
        (
            SettingsSection::ShortcutsData,
            LucideIcon::Keyboard,
            s.settings_sec_data,
        ),
    ];

    let (section_title, section_desc) = section_meta(section, s);

    div()
        .id("settings-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(gpui::black().opacity(0.48))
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
                .w(px(900.0))
                .h(px(620.0))
                .max_w(relative(0.94))
                .max_h(relative(0.92))
                .rounded(px(12.0))
                .border_1()
                .border_color(colors.border)
                .bg(colors.background)
                .shadow_xl()
                .overflow_hidden()
                .flex()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    div()
                        .w(px(210.0))
                        .flex_shrink_0()
                        .h_full()
                        .rounded_tl(px(11.0))
                        .rounded_bl(px(11.0))
                        .bg(colors.sidebar)
                        .border_r_1()
                        .border_color(colors.border)
                        .px_3()
                        .py_4()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px_2()
                                .pb_3p5()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div().text_color(colors.primary).child(
                                        gpui_component::Icon::new(LucideIcon::Settings).small(),
                                    ),
                                )
                                .child(
                                    div()
                                        .text_size(px(15.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(colors.foreground)
                                        .child(s.settings_title),
                                ),
                        )
                        .child(
                            div().flex().flex_col().gap_1().children(
                                primary_nav
                                    .into_iter()
                                    .enumerate()
                                    .map(|(ix, (sec, ic, lbl))| {
                                        render_nav_item(section, ix, sec, ic, lbl, cx)
                                    }),
                            ),
                        )
                        .child(
                            div()
                                .my_2p5()
                                .mx_2()
                                .h(px(1.0))
                                .bg(colors.border.opacity(0.65)),
                        )
                        .child(render_nav_item(
                            section,
                            10,
                            SettingsSection::About,
                            LucideIcon::Info,
                            s.settings_sec_about,
                            cx,
                        ))
                        .child(
                            div()
                                .mt_auto()
                                .pt_3()
                                .px_2()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .when_some(feedback, |d, msg| {
                                    d.child(
                                        div()
                                            .px_2p5()
                                            .py_1p5()
                                            .rounded_md()
                                            .bg(colors.primary.opacity(0.14))
                                            .border_1()
                                            .border_color(colors.primary.opacity(0.35))
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .text_size(px(11.5))
                                            .text_color(colors.primary)
                                            .child(
                                                gpui_component::Icon::new(LucideIcon::Check)
                                                    .xsmall(),
                                            )
                                            .child(div().truncate().child(msg)),
                                    )
                                })
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .text_size(px(11.0))
                                        .text_color(colors.muted_foreground.opacity(0.75))
                                        .child(format!("Gmtext v{}", env!("CARGO_PKG_VERSION")))
                                        .child("Ctrl+,"),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .rounded_tr(px(11.0))
                        .rounded_br(px(11.0))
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
                                .items_start()
                                .justify_between()
                                .gap_4()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_size(px(17.0))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(colors.foreground)
                                                .child(section_title),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(colors.muted_foreground)
                                                .child(section_desc),
                                        ),
                                )
                                .child(
                                    Button::new("settings-close-x")
                                        .small()
                                        .ghost()
                                        .icon(LucideIcon::Close)
                                        .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                                ),
                        )
                        .child(
                            div()
                                .id("settings-form-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .px_7()
                                .py_5()
                                .child(content),
                        ),
                ),
        )
        .into_any_element()
}

fn section_meta(section: SettingsSection, s: &Strings) -> (&'static str, &'static str) {
    match section {
        SettingsSection::General => (s.settings_sec_general, s.settings_sec_general_desc),
        SettingsSection::Appearance => (s.settings_sec_appearance, s.settings_sec_appearance_desc),
        SettingsSection::Reading => (s.settings_sec_reading, s.settings_sec_reading_desc),
        SettingsSection::Markdown => (s.settings_sec_markdown, s.settings_sec_markdown_desc),
        SettingsSection::ShortcutsData => (s.settings_sec_data, s.settings_sec_data_desc),
        SettingsSection::About => (s.settings_sec_about, s.settings_sec_about_desc),
    }
}

fn render_nav_item(
    active_section: SettingsSection,
    ix: usize,
    sec: SettingsSection,
    icon: LucideIcon,
    label: &'static str,
    cx: &mut Context<SettingsModal>,
) -> gpui::Stateful<gpui::Div> {
    let colors = cx.theme().colors;
    let is_dark = cx.theme().is_dark();
    let active = active_section == sec;
    let active_bg = if is_dark {
        colors.list_active
    } else {
        colors.background
    };
    div()
        .id(("settings-nav", ix))
        .relative()
        .px_2p5()
        .py_2()
        .rounded_lg()
        .cursor_pointer()
        .border_1()
        .border_color(if active {
            colors.border.opacity(0.85)
        } else {
            gpui::transparent_black()
        })
        .bg(if active {
            active_bg
        } else {
            gpui::transparent_black()
        })
        .when(!active, |d| d.hover(|st| st.bg(colors.list_hover)))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.activate_section(sec, cx);
        }))
        .flex()
        .items_center()
        .gap_2p5()
        .when(active, |d| {
            d.child(
                div()
                    .w(px(3.0))
                    .h(px(14.0))
                    .rounded_full()
                    .bg(colors.primary),
            )
        })
        .child(
            div()
                .flex_shrink_0()
                .text_color(if active {
                    colors.primary
                } else {
                    colors.muted_foreground
                })
                .child(gpui_component::Icon::new(icon).small()),
        )
        .child(
            div()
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
                .child(label),
        )
}
