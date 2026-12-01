//! Notion: warm paper canvas, near-black ink, one Notion Blue structural accent.

use crate::config::UiStyle;

use super::{MarkdownStyleSpec, Palette, TabIndicatorKind, UiStyleSpec, preview};

pub(super) fn spec(is_dark: bool) -> UiStyleSpec {
    let palette = palette(is_dark);
    UiStyleSpec {
        style: UiStyle::Notion,
        is_dark,
        control_radius: 8.0,
        card_radius: 12.0,
        panel_radius: 14.0,
        badge_radius: 9999.0,
        cta_radius: 8.0,
        enable_shadow: true,
        focus_ring: true,
        cta_outlined: false,
        secondary_outline_ink: false,
        pill_sidebar_tabs: false,
        pill_search_bar: false,
        restrained_chrome_accent: true,
        wireframe_badges: false,
        tab_indicator: TabIndicatorKind::Bar,
        uppercase_eyebrow: false,
        mono_eyebrow: false,
        eyebrow_tracking_px: 0.125,
        markdown: MarkdownStyleSpec {
            heading_divider_opacity: 0.6,
            quote_bg_opacity: 0.30,
            quote_bar_width: 4.0,
            quote_radius: 6.0,
            code_block_radius: 8.0,
            inline_code_radius: 4.0,
            card_radius: 12.0,
        },
        preview: preview(&palette),
    }
}

pub(super) fn palette(is_dark: bool) -> Palette {
    if is_dark {
        Palette {
            canvas: 0x191919,
            surface: 0x242321,
            surface_alt: 0x252422,
            surface_strong: 0x2d2b28,
            sidebar: 0x1e1d1b,
            title_bar: 0x191919,
            tab_bar: 0x191919,
            tab_active: 0x242321,
            status_bar: 0x191919,
            border: 0x312f2c,
            border_strong: 0x45423d,
            text: 0xf1efec,
            text_secondary: 0xd3d0cb,
            text_muted: 0xa39e98,
            primary: 0x2270d0,
            primary_hover: 0x3582e2,
            primary_active: 0x1b5eb2,
            on_primary: 0xffffff,
            link: 0x58a6ff,
            danger: 0xcf3838,
            warning: 0xe5b54f,
            success: 0x2b8252,
            info: 0x2577c4,
            ring: 0x4ea1f3,
            scrollbar_thumb: 0x4a4744,
            selection_alpha: 0.26,
        }
    } else {
        Palette {
            canvas: 0xf6f5f4,
            surface: 0xffffff,
            surface_alt: 0xf1efec,
            surface_strong: 0xe7e4de,
            sidebar: 0xf0eee9,
            title_bar: 0xf6f5f4,
            tab_bar: 0xf6f5f4,
            tab_active: 0xffffff,
            status_bar: 0xf6f5f4,
            border: 0xe6e4e0,
            border_strong: 0xcfcfca,
            text: 0x1f1e1c,
            text_secondary: 0x31302e,
            text_muted: 0x615d59,
            primary: 0x0075de,
            primary_hover: 0x0068c7,
            primary_active: 0x005bab,
            on_primary: 0xffffff,
            link: 0x0075de,
            danger: 0xc93b37,
            warning: 0xd99b26,
            success: 0x2f7d4f,
            info: 0x0075de,
            ring: 0x0075de,
            scrollbar_thumb: 0xc9c6c2,
            selection_alpha: 0.18,
        }
    }
}
