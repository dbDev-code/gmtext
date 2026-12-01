//! Airbnb: generous white space, soft shapes, and the single Rausch accent.

use crate::config::UiStyle;

use super::{MarkdownStyleSpec, Palette, TabIndicatorKind, UiStyleSpec, preview};

pub(super) fn spec(is_dark: bool) -> UiStyleSpec {
    let palette = palette(is_dark);
    UiStyleSpec {
        style: UiStyle::Airbnb,
        is_dark,
        control_radius: 8.0,
        card_radius: 14.0,
        panel_radius: 16.0,
        badge_radius: 9999.0,
        cta_radius: 9999.0,
        enable_shadow: true,
        focus_ring: false,
        cta_outlined: false,
        secondary_outline_ink: true,
        pill_sidebar_tabs: true,
        pill_search_bar: true,
        restrained_chrome_accent: true,
        wireframe_badges: false,
        tab_indicator: TabIndicatorKind::BottomUnderline,
        uppercase_eyebrow: false,
        mono_eyebrow: false,
        eyebrow_tracking_px: 0.0,
        markdown: MarkdownStyleSpec {
            heading_divider_opacity: 0.45,
            quote_bg_opacity: 0.18,
            quote_bar_width: 3.0,
            quote_radius: 12.0,
            code_block_radius: 14.0,
            inline_code_radius: 6.0,
            card_radius: 14.0,
        },
        preview: preview(&palette),
    }
}

pub(super) fn palette(is_dark: bool) -> Palette {
    if is_dark {
        Palette {
            canvas: 0x161616,
            surface: 0x222222,
            surface_alt: 0x262626,
            surface_strong: 0x323232,
            sidebar: 0x1b1b1b,
            title_bar: 0x161616,
            tab_bar: 0x161616,
            tab_active: 0x222222,
            status_bar: 0x161616,
            border: 0x2f2f2f,
            border_strong: 0x4a4a4a,
            text: 0xf5f5f5,
            text_secondary: 0xd0d0d0,
            text_muted: 0x9a9a9a,
            primary: 0xff385c,
            primary_hover: 0xff5a76,
            primary_active: 0xe00b41,
            on_primary: 0xffffff,
            link: 0xff5a76,
            danger: 0xd9383a,
            warning: 0xe6a832,
            success: 0x238651,
            info: 0x2674e0,
            ring: 0xff385c,
            scrollbar_thumb: 0x4a4a4a,
            selection_alpha: 0.24,
        }
    } else {
        Palette {
            canvas: 0xffffff,
            surface: 0xffffff,
            surface_alt: 0xf7f7f7,
            surface_strong: 0xebebeb,
            sidebar: 0xf7f7f7,
            title_bar: 0xffffff,
            tab_bar: 0xffffff,
            tab_active: 0xffffff,
            status_bar: 0xffffff,
            border: 0xdddddd,
            border_strong: 0xb0b0b0,
            text: 0x222222,
            text_secondary: 0x3f3f3f,
            text_muted: 0x6a6a6a,
            primary: 0xff385c,
            primary_hover: 0xe00b41,
            primary_active: 0xc00034,
            on_primary: 0xffffff,
            link: 0xff385c,
            danger: 0xc13515,
            warning: 0xe09600,
            success: 0x008005,
            info: 0x1d68e0,
            ring: 0xff385c,
            scrollbar_thumb: 0xc1c1c1,
            selection_alpha: 0.16,
        }
    }
}
