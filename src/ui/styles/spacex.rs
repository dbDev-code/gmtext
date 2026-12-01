//! SpaceX: pure black or white canvas, achromatic industrial chrome, ghost CTAs.

use crate::config::UiStyle;

use super::{MarkdownStyleSpec, Palette, TabIndicatorKind, UiStyleSpec, preview};

pub(super) fn spec(is_dark: bool) -> UiStyleSpec {
    let palette = palette(is_dark);
    UiStyleSpec {
        style: UiStyle::SpaceX,
        is_dark,
        control_radius: 4.0,
        card_radius: 8.0,
        panel_radius: 10.0,
        badge_radius: 4.0,
        cta_radius: 32.0,
        enable_shadow: false,
        focus_ring: false,
        cta_outlined: true,
        secondary_outline_ink: true,
        pill_sidebar_tabs: false,
        pill_search_bar: false,
        restrained_chrome_accent: false,
        wireframe_badges: true,
        tab_indicator: TabIndicatorKind::Minimal,
        uppercase_eyebrow: true,
        mono_eyebrow: false,
        eyebrow_tracking_px: 1.0,
        markdown: MarkdownStyleSpec {
            heading_divider_opacity: 0.85,
            quote_bg_opacity: 0.10,
            quote_bar_width: 2.0,
            quote_radius: 0.0,
            code_block_radius: 4.0,
            inline_code_radius: 2.0,
            card_radius: 8.0,
        },
        preview: preview(&palette),
    }
}

pub(super) fn palette(is_dark: bool) -> Palette {
    if is_dark {
        Palette {
            canvas: 0x000000,
            surface: 0x0a0a0a,
            surface_alt: 0x111111,
            surface_strong: 0x1a1a1a,
            sidebar: 0x000000,
            title_bar: 0x000000,
            tab_bar: 0x000000,
            tab_active: 0x0a0a0a,
            status_bar: 0x000000,
            border: 0x3a3a3f,
            border_strong: 0x5c5c64,
            text: 0xffffff,
            text_secondary: 0xf0f0fa,
            text_muted: 0xa0a0a8,
            primary: 0xffffff,
            primary_hover: 0xf0f0fa,
            primary_active: 0xd8d8e0,
            on_primary: 0x000000,
            link: 0xffffff,
            danger: 0xd63638,
            warning: 0xffb020,
            success: 0x248248,
            info: 0x2474d6,
            ring: 0xffffff,
            scrollbar_thumb: 0x4f4f56,
            selection_alpha: 0.22,
        }
    } else {
        Palette {
            canvas: 0xffffff,
            surface: 0xffffff,
            surface_alt: 0xf0f0fa,
            surface_strong: 0xe4e4ee,
            sidebar: 0xf6f6fb,
            title_bar: 0xffffff,
            tab_bar: 0xffffff,
            tab_active: 0xffffff,
            status_bar: 0xffffff,
            border: 0xe0e0e8,
            border_strong: 0x8e8e98,
            text: 0x000000,
            text_secondary: 0x3a3a3f,
            text_muted: 0x5a5a5f,
            primary: 0x000000,
            primary_hover: 0x1a1a1a,
            primary_active: 0x333333,
            on_primary: 0xffffff,
            link: 0x000000,
            danger: 0xc80000,
            warning: 0xe09600,
            success: 0x1a7f37,
            info: 0x0055cc,
            ring: 0x000000,
            scrollbar_thumb: 0xc8c8d2,
            selection_alpha: 0.14,
        }
    }
}
