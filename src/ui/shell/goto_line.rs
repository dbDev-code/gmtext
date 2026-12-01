//! Go-To-Line floating modal (`Ctrl+G`).

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement, Render, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_kit_assets::IconName as LucideIcon;

use crate::i18n::{Locale, strings};
use crate::ui::styles::{active_style_spec, modal_shadows};

/// Event emitted when the user confirms a target 0-based line index.
#[derive(Debug, Clone, Copy)]
pub enum GotoLineEvent {
    JumpToLine(usize),
    Closed,
}

impl gpui::EventEmitter<GotoLineEvent> for GotoLineModal {}

/// Centered Go-To-Line overlay.
pub struct GotoLineModal {
    input_state: Entity<InputState>,
    visible: bool,
    total_lines: usize,
    locale: Locale,
    _sub: gpui::Subscription,
}

impl Focusable for GotoLineModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input_state.read(cx).focus_handle(cx)
    }
}

impl GotoLineModal {
    pub fn new(locale: Locale, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let s = strings(locale);
        let input_state =
            cx.new(|cx| InputState::new(window, cx).placeholder(s.goto_line_placeholder));
        let sub = cx.subscribe_in(&input_state, window, Self::on_input_event);

        Self {
            input_state,
            visible: false,
            total_lines: 1,
            locale,
            _sub: sub,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn open(&mut self, total_lines: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.total_lines = total_lines.max(1);
        self.visible = true;
        self.input_state.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        let fh = self.input_state.read(cx).focus_handle(cx);
        fh.focus(window, cx);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.visible = false;
        cx.emit(GotoLineEvent::Closed);
        cx.notify();
    }

    pub fn set_locale(&mut self, locale: Locale, window: &mut Window, cx: &mut Context<Self>) {
        self.locale = locale;
        let placeholder = strings(locale).goto_line_placeholder;
        self.input_state.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx);
        });
        cx.notify();
    }

    fn on_input_event(
        &mut self,
        _state: &Entity<InputState>,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let InputEvent::PressEnter { .. } = event {
            self.confirm(cx);
        }
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        let raw = self.input_state.read(cx).value();
        let digits: String = raw.trim().chars().filter(|c| c.is_ascii_digit()).collect();
        if let Ok(one_based) = digits.parse::<usize>() {
            let zero_based = one_based
                .saturating_sub(1)
                .min(self.total_lines.saturating_sub(1));
            self.visible = false;
            cx.emit(GotoLineEvent::JumpToLine(zero_based));
            cx.notify();
        }
    }
}

impl Render for GotoLineModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible {
            return div().into_any_element();
        }

        let s = strings(self.locale);
        let colors = cx.theme().colors;
        let spec = active_style_spec(cx);

        div()
            .id("goto-line-backdrop")
            .absolute()
            .inset_0()
            .bg(colors.overlay)
            .occlude()
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .flex()
            .items_start()
            .justify_center()
            .pt(px(72.0))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close(cx);
                }),
            )
            .child(
                div()
                    .id("goto-line-card")
                    .role(gpui::Role::Dialog)
                    .w(px(380.0))
                    .p_3()
                    .rounded(px(spec.panel_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .when(spec.enable_shadow, |d| d.shadow(modal_shadows(&spec)))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(colors.foreground)
                                    .child(s.goto_line_title),
                            )
                            .child(
                                Button::new("goto-close")
                                    .xsmall()
                                    .ghost()
                                    .rounded(px(spec.control_radius))
                                    .cursor_pointer()
                                    .icon(LucideIcon::Close)
                                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                            ),
                    )
                    .child(Input::new(&self.input_state).small())
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(colors.muted_foreground)
                            .child(format!("{}: 1 .. {}", s.goto_line_hint, self.total_lines)),
                    ),
            )
            .into_any_element()
    }
}
