//! General section: language, window and session, sidebar defaults, and system integration.

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div};
use gpui_component::ActiveTheme as _;
use gpui_kit_assets::IconName as LucideIcon;

use crate::i18n::{Locale, Strings};
use crate::ui::styles::active_style_spec;

use super::super::SettingsModal;
use super::super::integration;
use super::super::state::SettingsState;
use super::super::widgets::{
    card_inline_row, card_switch_row, segment_item, segmented_track, settings_card,
};

pub(super) fn render(
    state: &SettingsState,
    s: &Strings,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let is_dark = cx.theme().is_dark();
    let spec = active_style_spec(cx);

    let lang_control = segmented_track(
        &colors,
        &spec,
        Locale::all().iter().enumerate().map(|(ix, &loc)| {
            let active = state.config.locale == loc;
            segment_item(
                ("seg-locale", ix),
                loc.display_name(),
                None,
                active,
                is_dark,
                &colors,
                &spec,
                cx.listener(move |this, _, _, cx| {
                    this.commit(cx, |cfg| cfg.locale = loc);
                }),
            )
        }),
    );

    let sidebar_widths = [
        (200.0f32, s.settings_width_compact),
        (240.0f32, s.settings_width_standard),
        (300.0f32, s.settings_width_wide),
    ];
    let cur_width = state.config.sidebar_width;
    let active_width_ix = if cur_width < 220.0 {
        0
    } else if cur_width < 270.0 {
        1
    } else {
        2
    };
    let sidebar_width_control = segmented_track(
        &colors,
        &spec,
        sidebar_widths
            .into_iter()
            .enumerate()
            .map(|(ix, (w, lbl))| {
                let active = ix == active_width_ix;
                segment_item(
                    ("seg-sidebar-w", ix),
                    lbl,
                    None,
                    active,
                    is_dark,
                    &colors,
                    &spec,
                    cx.listener(move |this, _, _, cx| {
                        this.commit(cx, |cfg| cfg.sidebar_width = w);
                    }),
                )
            }),
    );

    let session_rows = vec![
        card_switch_row(
            "set-restore-session",
            Some(LucideIcon::FileClock),
            s.settings_restore_session,
            s.settings_restore_session_desc,
            state.config.restore_session,
            &colors,
            &spec,
            cx.listener(|this, checked: &bool, _, cx| {
                this.commit(cx, |cfg| cfg.restore_session = *checked);
            }),
        ),
        card_switch_row(
            "set-sidebar-open",
            Some(LucideIcon::PanelLeft),
            s.settings_sidebar_open,
            s.settings_sidebar_open_desc,
            state.config.sidebar_open,
            &colors,
            &spec,
            cx.listener(|this, checked: &bool, _, cx| {
                this.commit(cx, |cfg| cfg.sidebar_open = *checked);
            }),
        ),
        card_inline_row(
            Some(LucideIcon::SlidersHorizontal),
            s.settings_sidebar_width,
            s.settings_sidebar_width_desc,
            &colors,
            &spec,
            sidebar_width_control,
        ),
        #[cfg(target_os = "windows")]
        card_switch_row(
            "set-close-to-tray",
            Some(LucideIcon::SlidersHorizontal),
            s.settings_close_to_tray,
            s.settings_close_to_tray_desc,
            state.config.close_to_tray,
            &colors,
            &spec,
            cx.listener(|this, checked: &bool, _, cx| {
                this.commit(cx, |cfg| cfg.close_to_tray = *checked);
            }),
        ),
    ];

    let mut content = div()
        .flex()
        .flex_col()
        .gap_5()
        .child(settings_card(
            None,
            &colors,
            &spec,
            vec![card_inline_row(
                Some(LucideIcon::Globe),
                s.settings_language,
                s.settings_language_desc,
                &colors,
                &spec,
                lang_control,
            )],
        ))
        .child(settings_card(
            Some(s.settings_grp_window_session),
            &colors,
            &spec,
            session_rows,
        ));

    if state.integration_status.supported {
        content = content.child(integration::render(state, s, cx));
    }

    content.into_any_element()
}
