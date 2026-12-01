//! Presentational building blocks shared by settings panels.
//!
//! These helpers know nothing about [`super::SettingsState`]. Panels supply
//! the current values and the click or change handlers.

use gpui::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::switch::Switch;
use gpui_component::{FocusableExt as _, Sizable as _, ThemeColor};
use gpui_kit_assets::IconName as LucideIcon;

pub(super) fn settings_card(
    group_title: Option<&'static str>,
    colors: &ThemeColor,
    rows: Vec<AnyElement>,
) -> gpui::Div {
    let mut card = div()
        .rounded(px(12.0))
        .border_1()
        .border_color(colors.border.opacity(0.75))
        .bg(colors.popover)
        .overflow_hidden()
        .flex()
        .flex_col();

    for (ix, row) in rows.into_iter().enumerate() {
        if ix > 0 {
            card = card.child(div().h(px(1.0)).mx_4().bg(colors.border.opacity(0.42)));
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
                    .text_size(px(11.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(colors.muted_foreground)
                    .child(title),
            )
        })
        .child(card)
}

fn row_label_block(
    icon: Option<LucideIcon>,
    title: &'static str,
    desc: &'static str,
    colors: &ThemeColor,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .when_some(icon, |d, ic| {
            d.child(
                div()
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded_lg()
                    .bg(colors.muted.opacity(0.7))
                    .border_1()
                    .border_color(colors.border.opacity(0.5))
                    .text_color(colors.muted_foreground)
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(gpui_component::Icon::new(ic).xsmall()),
            )
        })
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
}

pub(super) fn card_inline_row(
    icon: Option<LucideIcon>,
    title: &'static str,
    desc: &'static str,
    colors: &ThemeColor,
    right_control: impl IntoElement,
) -> AnyElement {
    div()
        .px_4()
        .py_3p5()
        .hover(|st| st.bg(colors.list_hover.opacity(0.32)))
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            row_label_block(icon, title, desc, colors)
                .flex_1()
                .min_w_0(),
        )
        .child(div().flex_shrink_0().child(right_control))
        .into_any_element()
}

pub(super) fn card_stacked_row(
    icon: Option<LucideIcon>,
    title: &'static str,
    desc: &'static str,
    colors: &ThemeColor,
    body: impl IntoElement,
) -> AnyElement {
    div()
        .px_4()
        .py_3p5()
        .flex()
        .flex_col()
        .gap_3()
        .child(row_label_block(icon, title, desc, colors))
        .child(body)
        .into_any_element()
}

pub(super) fn card_switch_row(
    id: &'static str,
    icon: Option<LucideIcon>,
    title: &'static str,
    desc: &'static str,
    checked: bool,
    colors: &ThemeColor,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    card_inline_row(
        icon,
        title,
        desc,
        colors,
        FocusVisibleSwitch(
            Switch::new(id)
                .cursor_pointer()
                .checked(checked)
                .on_change(on_change),
        ),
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
    colors: &ThemeColor,
    items: I,
) -> gpui::Div {
    div()
        .p(px(3.0))
        .rounded(px(9.0))
        .bg(colors.muted.opacity(0.75))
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
    colors: &ThemeColor,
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

/// Render a shortcut string (e.g. `Ctrl+Shift+P` or `Ctrl+1 / 2 / 3`) as tactile keycaps.
pub(super) fn render_keycaps(
    keys: &str,
    mono_font: SharedString,
    colors: &ThemeColor,
) -> gpui::Div {
    let mut container = div().flex().items_center().gap_1().flex_shrink_0();
    for (alt_ix, part) in keys.split(" / ").enumerate() {
        if alt_ix > 0 {
            container = container.child(
                div()
                    .px_0p5()
                    .text_size(px(10.5))
                    .text_color(colors.muted_foreground.opacity(0.75))
                    .child("/"),
            );
        }
        for (mod_ix, cap) in part.split('+').enumerate() {
            if mod_ix > 0 {
                container = container.child(
                    div()
                        .text_size(px(10.0))
                        .text_color(colors.muted_foreground.opacity(0.75))
                        .child("+"),
                );
            }
            let cap_label = if cap.is_empty() && part.ends_with('+') {
                "+"
            } else {
                cap
            };
            container = container.child(
                div()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(5.0))
                    .bg(colors.background)
                    .border_1()
                    .border_b_2()
                    .border_color(colors.border.opacity(0.9))
                    .font_family(mono_font.clone())
                    .text_size(px(10.5))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(colors.foreground)
                    .child(cap_label.to_string()),
            );
        }
    }
    container
}
