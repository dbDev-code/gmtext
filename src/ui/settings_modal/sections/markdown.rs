//! Markdown section: preview behavior, reading width, and large-document threshold.

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div};
use gpui_component::ActiveTheme as _;

use crate::config::DefaultMdMode;
use crate::i18n::Strings;

use super::super::SettingsModal;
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

    let modes = [
        (DefaultMdMode::Source, s.mode_source),
        (DefaultMdMode::Preview, s.mode_preview),
        (DefaultMdMode::Split, s.mode_split),
    ];
    let thresholds = [5u64, 10, 20, 50];
    let widths = [
        (720u32, "720px".to_string()),
        (860u32, "860px".to_string()),
        (1040u32, "1040px".to_string()),
        (0u32, s.settings_width_full.to_string()),
    ];

    let mode_control = segmented_track(
        &colors,
        modes.into_iter().enumerate().map(|(ix, (m, lbl))| {
            let active = state.config.default_md_mode == m;
            segment_item(
                ("seg-md-mode", ix),
                lbl,
                None,
                active,
                is_dark,
                &colors,
                cx.listener(move |this, _, _, cx| {
                    this.commit(cx, |cfg| cfg.default_md_mode = m);
                }),
            )
        }),
    );

    let width_control = segmented_track(
        &colors,
        widths.into_iter().enumerate().map(|(ix, (w, lbl))| {
            let active = state.config.md_max_width == w;
            segment_item(
                ("seg-md-width", ix),
                lbl,
                None,
                active,
                is_dark,
                &colors,
                cx.listener(move |this, _, _, cx| {
                    this.commit(cx, |cfg| cfg.md_max_width = w);
                }),
            )
        }),
    );

    let threshold_control = segmented_track(
        &colors,
        thresholds.into_iter().enumerate().map(|(ix, mb)| {
            let active = state.config.md_huge_threshold_mb == mb;
            segment_item(
                ("seg-md-thresh", ix),
                format!("{mb} MB"),
                None,
                active,
                is_dark,
                &colors,
                cx.listener(move |this, _, _, cx| {
                    this.commit(cx, |cfg| cfg.md_huge_threshold_mb = mb);
                }),
            )
        }),
    );

    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(settings_card(
            Some(s.settings_grp_preview),
            &colors,
            vec![
                card_inline_row(
                    s.settings_default_md_mode,
                    s.settings_default_md_mode_desc,
                    &colors,
                    mode_control,
                ),
                card_switch_row(
                    "set-remote-images",
                    s.settings_load_remote_images,
                    s.settings_load_remote_images_desc,
                    state.config.load_remote_images,
                    &colors,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.commit(cx, |cfg| cfg.load_remote_images = *checked);
                    }),
                ),
                card_switch_row(
                    "set-sync-scroll",
                    s.settings_sync_scroll,
                    s.settings_sync_scroll_desc,
                    state.config.sync_scroll,
                    &colors,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.commit(cx, |cfg| cfg.sync_scroll = *checked);
                    }),
                ),
            ],
        ))
        .child(settings_card(
            Some(s.settings_grp_layout_perf),
            &colors,
            vec![
                card_inline_row(
                    s.settings_md_width,
                    s.settings_md_width_desc,
                    &colors,
                    width_control,
                ),
                card_inline_row(
                    s.settings_md_threshold,
                    s.settings_md_threshold_desc,
                    &colors,
                    threshold_control,
                ),
            ],
        ))
        .into_any_element()
}
