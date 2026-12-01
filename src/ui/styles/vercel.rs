//! Vercel: Geist monochrome, 1px hairlines, tight 6px functional controls.

use crate::config::UiStyle;

use super::{MarkdownStyleSpec, Palette, TabIndicatorKind, UiStyleSpec, preview};

pub(super) fn spec(is_dark: bool) -> UiStyleSpec {
    let palette = palette(is_dark);
    UiStyleSpec {
        style: UiStyle::Vercel,
        is_dark,
        control_radius: 6.0,
        card_radius: 12.0,
        panel_radius: 12.0,
        badge_radius: 9999.0,
        cta_radius: 6.0,
        enable_shadow: false,
        focus_ring: true,
        cta_outlined: false,
        secondary_outline_ink: false,
        pill_sidebar_tabs: false,
        pill_search_bar: false,
        restrained_chrome_accent: false,
        wireframe_badges: false,
        tab_indicator: TabIndicatorKind::Hairline,
        uppercase_eyebrow: true,
        mono_eyebrow: true,
        eyebrow_tracking_px: 0.0,
        markdown: MarkdownStyleSpec {
            heading_divider_opacity: 0.35,
            quote_bg_opacity: 0.20,
            quote_bar_width: 2.0,
            quote_radius: 4.0,
            code_block_radius: 12.0,
            inline_code_radius: 6.0,
            card_radius: 12.0,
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
            border: 0x242424,
            border_strong: 0x383838,
            text: 0xededed,
            text_secondary: 0xa1a1a1,
            text_muted: 0x8f8f8f,
            primary: 0xededed,
            primary_hover: 0xffffff,
            primary_active: 0xd4d4d4,
            on_primary: 0x000000,
            link: 0x3291ff,
            danger: 0xd93036,
            warning: 0xf5a623,
            success: 0x166de0,
            info: 0x166de0,
            ring: 0x3291ff,
            scrollbar_thumb: 0x3a3a3a,
            selection_alpha: 0.24,
        }
    } else {
        Palette {
            canvas: 0xfafafa,
            surface: 0xffffff,
            surface_alt: 0xf2f2f2,
            surface_strong: 0xeaeaea,
            sidebar: 0xfafafa,
            title_bar: 0xfafafa,
            tab_bar: 0xfafafa,
            tab_active: 0xffffff,
            status_bar: 0xfafafa,
            border: 0xebebeb,
            border_strong: 0xd0d0d0,
            text: 0x171717,
            text_secondary: 0x4d4d4d,
            text_muted: 0x8f8f8f,
            primary: 0x171717,
            primary_hover: 0x000000,
            primary_active: 0x333333,
            on_primary: 0xffffff,
            link: 0x0070f3,
            danger: 0xd90000,
            warning: 0xf5a623,
            success: 0x0066dc,
            info: 0x0066dc,
            ring: 0x0070f3,
            scrollbar_thumb: 0xd4d4d4,
            selection_alpha: 0.18,
        }
    }
}
