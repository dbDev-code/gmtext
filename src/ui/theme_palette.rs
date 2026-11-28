//! Curated eye-friendly color palettes for Gmtext (`Charcoal`, `Midnight`, `Paper`).

use gpui::{App, Hsla, Rgba, Window};
use gpui_component::{Theme, ThemeColor, ThemeMode};

use crate::config::{ColorScheme, ThemePreference};

/// Applies dark/light/system mode followed by the curated [`ColorScheme`] palette
/// and optional custom font families.
pub fn apply_theme(
    pref: ThemePreference,
    scheme: ColorScheme,
    mono_font_family: Option<&str>,
    ui_font_family: Option<&str>,
    window: Option<&mut Window>,
    cx: &mut App,
) {
    match pref {
        ThemePreference::Dark => Theme::change(ThemeMode::Dark, window, cx),
        ThemePreference::Light => Theme::change(ThemeMode::Light, window, cx),
        ThemePreference::System => Theme::sync_system_appearance(window, cx),
    }

    let is_dark = Theme::global(cx).is_dark();

    // Must run in a separate `Theme::update` after `Theme::change` so `Theme::tokens`
    // and `gpui_base` reconcile against the updated colors cleanly.
    Theme::update(cx, |theme| {
        if let Some(mono) = mono_font_family
            && !mono.trim().is_empty()
        {
            theme.mono_font_family = mono.to_string().into();
        } else {
            theme.mono_font_family = default_mono_font().into();
        }
        if let Some(ui) = ui_font_family
            && !ui.trim().is_empty()
        {
            theme.font_family = ui.to_string().into();
        } else {
            theme.font_family = default_ui_font().into();
        }

        let c = &mut theme.colors;
        match (is_dark, scheme) {
            (true, ColorScheme::Charcoal) => apply_charcoal_dark(c),
            (true, ColorScheme::Midnight) => apply_midnight_dark(c),
            (true, ColorScheme::Paper) => apply_paper_dark(c),
            (false, ColorScheme::Charcoal) => apply_charcoal_light(c),
            (false, ColorScheme::Midnight) => apply_midnight_light(c),
            (false, ColorScheme::Paper) => apply_paper_light(c),
        }

        c.button_primary = c.primary;
        c.button_primary_hover = c.primary_hover;
        c.button_primary_active = c.primary_active;
        c.button_primary_foreground = c.primary_foreground;
    });
}

fn default_mono_font() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "Menlo"
    }
    #[cfg(target_os = "windows")]
    {
        "Consolas"
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        "DejaVu Sans Mono"
    }
}

fn default_ui_font() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        ".SystemUIFont"
    }
    #[cfg(target_os = "windows")]
    {
        "Segoe UI"
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        "sans-serif"
    }
}

fn hex(v: u32) -> Hsla {
    rgba(v, 1.0)
}

fn rgba(v: u32, a: f32) -> Hsla {
    let r = ((v >> 16) & 0xFF) as f32 / 255.0;
    let g = ((v >> 8) & 0xFF) as f32 / 255.0;
    let b = (v & 0xFF) as f32 / 255.0;
    Hsla::from(Rgba { r, g, b, a })
}

fn apply_charcoal_dark(c: &mut ThemeColor) {
    c.background = hex(0x181a1f);
    c.foreground = hex(0xe6e8ee);
    c.sidebar = hex(0x13151a);
    c.sidebar_foreground = hex(0xd5d9e2);
    c.sidebar_border = hex(0x252934);
    c.title_bar = hex(0x121419);
    c.title_bar_border = hex(0x252934);
    c.tab_bar = hex(0x14161c);
    c.tab = hex(0x14161c);
    c.tab_active = hex(0x1e2128);
    c.tab_foreground = hex(0x9aa2b3);
    c.tab_active_foreground = hex(0xf0f2f7);
    c.status_bar = hex(0x121419);
    c.status_bar_border = hex(0x252934);
    c.popover = hex(0x20232b);
    c.popover_foreground = hex(0xe6e8ee);
    c.muted = hex(0x242832);
    c.muted_foreground = hex(0x8f96a6);
    c.border = hex(0x2c313d);
    c.input = hex(0x1e222b);
    c.list = hex(0x13151a);
    c.list_hover = hex(0x252a34);
    c.list_active = hex(0x2b3240);
    c.primary = hex(0x6c9ef8);
    c.primary_hover = hex(0x7eabff);
    c.primary_active = hex(0x5a8ce6);
    c.primary_foreground = hex(0x0f131a);
    c.secondary = hex(0x252934);
    c.secondary_hover = hex(0x2e3340);
    c.secondary_active = hex(0x363c4b);
    c.secondary_foreground = hex(0xe2e5ec);
    c.accent = hex(0x283042);
    c.accent_foreground = hex(0xdbeafe);
    c.link = hex(0x7aa8ff);
    c.selection = rgba(0x6c9ef8, 0.28);
}

fn apply_midnight_dark(c: &mut ThemeColor) {
    c.background = hex(0x131722);
    c.foreground = hex(0xe3e9f6);
    c.sidebar = hex(0x0e121b);
    c.sidebar_foreground = hex(0xcfd8eb);
    c.sidebar_border = hex(0x21293d);
    c.title_bar = hex(0x0d1018);
    c.title_bar_border = hex(0x21293d);
    c.tab_bar = hex(0x10141f);
    c.tab = hex(0x10141f);
    c.tab_active = hex(0x192031);
    c.tab_foreground = hex(0x8c99b5);
    c.tab_active_foreground = hex(0xf1f5ff);
    c.status_bar = hex(0x0d1018);
    c.status_bar_border = hex(0x21293d);
    c.popover = hex(0x1b2131);
    c.popover_foreground = hex(0xe3e9f6);
    c.muted = hex(0x1e2638);
    c.muted_foreground = hex(0x8794b0);
    c.border = hex(0x28324a);
    c.input = hex(0x181f30);
    c.list = hex(0x0e121b);
    c.list_hover = hex(0x1f273b);
    c.list_active = hex(0x27324b);
    c.primary = hex(0x7c8cf8);
    c.primary_hover = hex(0x8f9dff);
    c.primary_active = hex(0x6b7ce8);
    c.primary_foreground = hex(0x0d1018);
    c.secondary = hex(0x1f273b);
    c.secondary_hover = hex(0x273048);
    c.secondary_active = hex(0x2f3a56);
    c.secondary_foreground = hex(0xe3e9f6);
    c.accent = hex(0x242e48);
    c.accent_foreground = hex(0xe0e7ff);
    c.link = hex(0x8fa0ff);
    c.selection = rgba(0x7c8cf8, 0.28);
}

fn apply_paper_dark(c: &mut ThemeColor) {
    c.background = hex(0x1c1a18);
    c.foreground = hex(0xebe5dc);
    c.sidebar = hex(0x161412);
    c.sidebar_foreground = hex(0xdcd4c8);
    c.sidebar_border = hex(0x2e2924);
    c.title_bar = hex(0x151311);
    c.title_bar_border = hex(0x2e2924);
    c.tab_bar = hex(0x181614);
    c.tab = hex(0x181614);
    c.tab_active = hex(0x24211e);
    c.tab_foreground = hex(0xa4998c);
    c.tab_active_foreground = hex(0xf5efe6);
    c.status_bar = hex(0x151311);
    c.status_bar_border = hex(0x2e2924);
    c.popover = hex(0x25221f);
    c.popover_foreground = hex(0xebe5dc);
    c.muted = hex(0x2a2622);
    c.muted_foreground = hex(0xa09588);
    c.border = hex(0x36302a);
    c.input = hex(0x231f1c);
    c.list = hex(0x161412);
    c.list_hover = hex(0x292521);
    c.list_active = hex(0x332d27);
    c.primary = hex(0xd99b52);
    c.primary_hover = hex(0xe4a964);
    c.primary_active = hex(0xc48942);
    c.primary_foreground = hex(0x181410);
    c.secondary = hex(0x2b2622);
    c.secondary_hover = hex(0x352f2a);
    c.secondary_active = hex(0x3f3832);
    c.secondary_foreground = hex(0xebe5dc);
    c.accent = hex(0x362d23);
    c.accent_foreground = hex(0xfde68a);
    c.link = hex(0xe6ad66);
    c.selection = rgba(0xd99b52, 0.28);
}

fn apply_charcoal_light(c: &mut ThemeColor) {
    c.background = hex(0xffffff);
    c.foreground = hex(0x1b1f27);
    c.sidebar = hex(0xf5f6f8);
    c.sidebar_foreground = hex(0x2a303c);
    c.sidebar_border = hex(0xe3e6ec);
    c.title_bar = hex(0xf0f2f5);
    c.title_bar_border = hex(0xe0e4ea);
    c.tab_bar = hex(0xf3f4f7);
    c.tab = hex(0xf3f4f7);
    c.tab_active = hex(0xffffff);
    c.tab_foreground = hex(0x616977);
    c.tab_active_foreground = hex(0x111827);
    c.status_bar = hex(0xf0f2f5);
    c.status_bar_border = hex(0xe0e4ea);
    c.popover = hex(0xffffff);
    c.popover_foreground = hex(0x1b1f27);
    c.muted = hex(0xeef0f4);
    c.muted_foreground = hex(0x616977);
    c.border = hex(0xdfe3ea);
    c.input = hex(0xf9fafb);
    c.list = hex(0xf5f6f8);
    c.list_hover = hex(0xeaedf2);
    c.list_active = hex(0xe0e6f2);
    c.primary = hex(0x2563eb);
    c.primary_hover = hex(0x1d4ed8);
    c.primary_active = hex(0x1e40af);
    c.primary_foreground = hex(0xffffff);
    c.secondary = hex(0xe8ecf2);
    c.secondary_hover = hex(0xdce2eb);
    c.secondary_active = hex(0xd0d8e4);
    c.secondary_foreground = hex(0x1b1f27);
    c.accent = hex(0xe8f0fe);
    c.accent_foreground = hex(0x1d4ed8);
    c.link = hex(0x1d4ed8);
    c.selection = rgba(0x2563eb, 0.20);
}

fn apply_midnight_light(c: &mut ThemeColor) {
    c.background = hex(0xf8fafc);
    c.foreground = hex(0x0f172a);
    c.sidebar = hex(0xf1f5f9);
    c.sidebar_foreground = hex(0x1e293b);
    c.sidebar_border = hex(0xe2e8f0);
    c.title_bar = hex(0xedf2f7);
    c.title_bar_border = hex(0xdbe3ee);
    c.tab_bar = hex(0xf1f5f9);
    c.tab = hex(0xf1f5f9);
    c.tab_active = hex(0xf8fafc);
    c.tab_foreground = hex(0x64748b);
    c.tab_active_foreground = hex(0x0f172a);
    c.status_bar = hex(0xedf2f7);
    c.status_bar_border = hex(0xdbe3ee);
    c.popover = hex(0xffffff);
    c.popover_foreground = hex(0x0f172a);
    c.muted = hex(0xe9eff6);
    c.muted_foreground = hex(0x64748b);
    c.border = hex(0xdbe3ee);
    c.input = hex(0xffffff);
    c.list = hex(0xf1f5f9);
    c.list_hover = hex(0xe2e8f0);
    c.list_active = hex(0xdbeafe);
    c.primary = hex(0x4f46e5);
    c.primary_hover = hex(0x4338ca);
    c.primary_active = hex(0x3730a3);
    c.primary_foreground = hex(0xffffff);
    c.secondary = hex(0xe2e8f0);
    c.secondary_hover = hex(0xcbd5e1);
    c.secondary_active = hex(0xb8c4d4);
    c.secondary_foreground = hex(0x0f172a);
    c.accent = hex(0xe0e7ff);
    c.accent_foreground = hex(0x3730a3);
    c.link = hex(0x4338ca);
    c.selection = rgba(0x4f46e5, 0.20);
}

fn apply_paper_light(c: &mut ThemeColor) {
    c.background = hex(0xfaf7f0);
    c.foreground = hex(0x2c261f);
    c.sidebar = hex(0xf2ede2);
    c.sidebar_foreground = hex(0x3a3228);
    c.sidebar_border = hex(0xe0d7c4);
    c.title_bar = hex(0xece6d9);
    c.title_bar_border = hex(0xdcd3c0);
    c.tab_bar = hex(0xf0eadc);
    c.tab = hex(0xf0eadc);
    c.tab_active = hex(0xfaf7f0);
    c.tab_foreground = hex(0x73685a);
    c.tab_active_foreground = hex(0x2c261f);
    c.status_bar = hex(0xece6d9);
    c.status_bar_border = hex(0xdcd3c0);
    c.popover = hex(0xfcfaf4);
    c.popover_foreground = hex(0x2c261f);
    c.muted = hex(0xeae3d2);
    c.muted_foreground = hex(0x73685a);
    c.border = hex(0xdcd3c0);
    c.input = hex(0xfdfbf6);
    c.list = hex(0xf2ede2);
    c.list_hover = hex(0xe7dfd0);
    c.list_active = hex(0xdfd3be);
    c.primary = hex(0xb45309);
    c.primary_hover = hex(0x92400e);
    c.primary_active = hex(0x78350f);
    c.primary_foreground = hex(0xffffff);
    c.secondary = hex(0xe6decb);
    c.secondary_hover = hex(0xd9cfba);
    c.secondary_active = hex(0xccc0a8);
    c.secondary_foreground = hex(0x2c261f);
    c.accent = hex(0xfef3c7);
    c.accent_foreground = hex(0x92400e);
    c.link = hex(0xb45309);
    c.selection = rgba(0xb45309, 0.20);
}
