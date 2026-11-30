//! General section: language, window and session, and system integration.

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div};
use gpui_component::ActiveTheme as _;

use crate::i18n::{Locale, Strings};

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

    let lang_control = segmented_track(
        &colors,
        Locale::all().iter().enumerate().map(|(ix, &loc)| {
            let active = state.config.locale == loc;
            segment_item(
                ("seg-locale", ix),
                loc.display_name(),
                None,
                active,
                is_dark,
                &colors,
                cx.listener(move |this, _, _, cx| {
                    this.commit(cx, |cfg| cfg.locale = loc);
                }),
            )
        }),
    );

    let mut content = div()
        .flex()
        .flex_col()
        .gap_5()
        .child(settings_card(
            None,
            &colors,
            vec![card_inline_row(
                s.settings_language,
                s.settings_language_desc,
                &colors,
                lang_control,
            )],
        ))
        .child(settings_card(
            Some(s.settings_grp_window_session),
            &colors,
            vec![
                card_switch_row(
                    "set-restore-session",
                    s.settings_restore_session,
                    s.settings_restore_session_desc,
                    state.config.restore_session,
                    &colors,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.commit(cx, |cfg| cfg.restore_session = *checked);
                    }),
                ),
                card_switch_row(
                    "set-close-to-tray",
                    s.settings_close_to_tray,
                    s.settings_close_to_tray_desc,
                    state.config.close_to_tray,
                    &colors,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.commit(cx, |cfg| cfg.close_to_tray = *checked);
                    }),
                ),
            ],
        ));

    if state.integration_status.supported {
        content = content.child(integration::render(state, s, cx));
    }

    content.into_any_element()
}
