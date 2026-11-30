//! Presentational building blocks shared by settings panels.
//!
//! These helpers know nothing about [`super::SettingsState`]. Panels supply
//! the current values and the click or change handlers.

use gpui::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::switch::Switch;
use gpui_component::{FocusableExt as _, Sizable as _};
use gpui_kit_assets::IconName as LucideIcon;

pub(super) fn settings_card(
    group_title: Option<&'static str>,
    colors: &gpui_component::ThemeColor,
    rows: Vec<AnyElement>,
) -> gpui::Div {
    let mut card = div()
        .rounded_xl()
        .border_1()
        .border_color(colors.border.opacity(0.8))
        .bg(colors.popover)
        .overflow_hidden()
        .flex()
        .flex_col();

    for (ix, row) in rows.into_iter().enumerate() {
        if ix > 0 {
            card = card.child(div().h(px(1.0)).mx_4().bg(colors.border.opacity(0.45)));
        }
        card = card.child(row);
    }

    div()
        .flex()
        .flex_col()
        .gap_2()
        .when_some(group_title, |d, title| {
            d.child(
                div()
                    .px_1()
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(colors.muted_foreground)
                    .child(title),
            )
        })
        .child(card)
}

pub(super) fn card_inline_row(
    title: &'static str,
    desc: &'static str,
    colors: &gpui_component::ThemeColor,
    right_control: impl IntoElement,
) -> AnyElement {
    div()
        .px_4()
        .py_3p5()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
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
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(colors.muted_foreground)
                        .child(desc),
                ),
        )
        .child(div().flex_shrink_0().child(right_control))
        .into_any_element()
}

pub(super) fn card_stacked_row(
    title: &'static str,
    desc: &'static str,
    colors: &gpui_component::ThemeColor,
    body: impl IntoElement,
) -> AnyElement {
    div()
        .px_4()
        .py_3p5()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(colors.foreground)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(colors.muted_foreground)
                        .child(desc),
                ),
        )
        .child(body)
        .into_any_element()
}

pub(super) fn card_switch_row(
    id: &'static str,
    title: &'static str,
    desc: &'static str,
    checked: bool,
    colors: &gpui_component::ThemeColor,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    card_inline_row(
        title,
        desc,
        colors,
        FocusVisibleSwitch(Switch::new(id).checked(checked).on_change(on_change)),
    )
}

/// Draws the switch focus ring only after keyboard navigation, so a click does
/// not leave a grey outline around the toggle.
#[derive(IntoElement)]
struct FocusVisibleSwitch(Switch);

impl gpui::RenderOnce for FocusVisibleSwitch {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        self.0.focus_ring(window.last_input_was_keyboard())
    }
}

pub(super) fn segmented_track<I: IntoIterator<Item = gpui::Stateful<gpui::Div>>>(
    colors: &gpui_component::ThemeColor,
    items: I,
) -> gpui::Div {
    div()
        .p(px(3.0))
        .rounded_lg()
        .bg(colors.muted.opacity(0.72))
        .border_1()
        .border_color(colors.border.opacity(0.6))
        .flex()
        .items_center()
        .gap_0p5()
        .children(items)
}

pub(super) fn segment_item(
    id: (&'static str, usize),
    label: impl Into<SharedString>,
    icon: Option<LucideIcon>,
    active: bool,
    is_dark: bool,
    colors: &gpui_component::ThemeColor,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let active_bg = if is_dark {
        colors.list_active
    } else {
        colors.background
    };
    div()
        .id(id)
        .px_2p5()
        .py_1()
        .rounded_md()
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
        .when(!active, |d| d.hover(|st| st.text_color(colors.foreground)))
        .on_click(on_click)
        .flex()
        .items_center()
        .gap_1p5()
        .text_size(px(12.0))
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
        .when_some(icon, |d, ic| {
            d.child(gpui_component::Icon::new(ic).xsmall())
        })
        .child(label.into())
}
