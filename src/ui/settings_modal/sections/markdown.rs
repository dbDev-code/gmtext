//! Markdown section: preview behavior, reading column width visualizer, and threshold.

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, px, relative};
use gpui_component::ActiveTheme as _;
use gpui_kit_assets::IconName as LucideIcon;

use crate::config::DefaultMdMode;
use crate::i18n::Strings;
use crate::ui::styles::active_style_spec;

use super::super::SettingsModal;
use super::super::state::SettingsState;
use super::super::widgets::{
    card_inline_row, card_stacked_row, card_switch_row, segment_item, segmented_track,
    settings_card,
};

pub(super) fn render(
    state: &SettingsState,
    s: &Strings,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let is_dark = cx.theme().is_dark();
    let spec = active_style_spec(cx);

    let modes = [
        (DefaultMdMode::Source, s.mode_source, LucideIcon::Code),
        (DefaultMdMode::Preview, s.mode_preview, LucideIcon::Eye),
        (DefaultMdMode::Split, s.mode_split, LucideIcon::Columns2),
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
        &spec,
        modes.into_iter().enumerate().map(|(ix, (m, lbl, ic))| {
            let active = state.config.default_md_mode == m;
            segment_item(
                ("seg-md-mode", ix),
                lbl,
                Some(ic),
                active,
                is_dark,
                &colors,
                &spec,
                cx.listener(move |this, _, _, cx| {
                    this.commit(cx, |cfg| cfg.default_md_mode = m);
                }),
            )
        }),
    );

    let width_control = segmented_track(
        &colors,
        &spec,
        widths.into_iter().enumerate().map(|(ix, (w, lbl))| {
            let active = state.config.md_max_width == w;
            segment_item(
                ("seg-md-width", ix),
                lbl,
                None,
                active,
                is_dark,
                &colors,
                &spec,
                cx.listener(move |this, _, _, cx| {
                    this.commit(cx, |cfg| cfg.md_max_width = w);
                }),
            )
        }),
    );

    let column_ratio = match state.config.md_max_width {
        0 => 1.0,
        w => (w as f32 / 1200.0).clamp(0.45, 0.96),
    };
    let width_visualizer = div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2p5()
        .child(
            div()
                .flex()
                .items_center()
                .justify_start()
                .child(width_control),
        )
        .child(
            div()
                .h(px(20.0))
                .w_full()
                .rounded(px(spec.control_radius))
                .bg(colors.muted.opacity(0.45))
                .border_1()
                .border_color(colors.border.opacity(0.55))
                .px_1()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(relative(column_ratio))
                        .h(px(10.0))
                        .rounded(px(spec.control_radius * 0.5))
                        .bg(colors.primary.opacity(0.24))
                        .border_1()
                        .border_color(colors.primary.opacity(0.55)),
                ),
        );

    let threshold_control = segmented_track(
        &colors,
        &spec,
        thresholds.into_iter().enumerate().map(|(ix, mb)| {
            let active = state.config.md_huge_threshold_mb == mb;
            segment_item(
                ("seg-md-thresh", ix),
                format!("{mb} MB"),
                None,
                active,
                is_dark,
                &colors,
                &spec,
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
            &spec,
            vec![
                card_inline_row(
                    Some(LucideIcon::BookOpen),
                    s.settings_default_md_mode,
                    s.settings_default_md_mode_desc,
                    &colors,
                    &spec,
                    mode_control,
                ),
                card_switch_row(
                    "set-remote-images",
                    Some(LucideIcon::FileImage),
                    s.settings_load_remote_images,
                    s.settings_load_remote_images_desc,
                    state.config.load_remote_images,
                    &colors,
                    &spec,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.commit(cx, |cfg| cfg.load_remote_images = *checked);
                    }),
                ),
                card_switch_row(
                    "set-sync-scroll",
                    Some(LucideIcon::RefreshCw),
                    s.settings_sync_scroll,
                    s.settings_sync_scroll_desc,
                    state.config.sync_scroll,
                    &colors,
                    &spec,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.commit(cx, |cfg| cfg.sync_scroll = *checked);
                    }),
                ),
            ],
        ))
        .child(settings_card(
            Some(s.settings_grp_layout_perf),
            &colors,
            &spec,
            vec![
                card_stacked_row(
                    Some(LucideIcon::Maximize2),
                    s.settings_md_width,
                    s.settings_md_width_desc,
                    &colors,
                    &spec,
                    width_visualizer,
                ),
                card_inline_row(
                    Some(LucideIcon::Database),
                    s.settings_md_threshold,
                    s.settings_md_threshold_desc,
                    &colors,
                    &spec,
                    threshold_control,
                ),
            ],
        ))
        .into_any_element()
}
