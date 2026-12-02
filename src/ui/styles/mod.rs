//! Zero-coupled UI style system.
//!
//! Each style lives in its own module and only implements the contract defined
//! here. `apply_style` writes the style's palette into `gpui-component`'s
//! `Theme` and publishes the shape/typography tokens as `ActiveUiStyle` for
//! every widget to read.

use gpui::{App, BoxShadow, Global, Hsla, Rgba, Window, point, px};
use gpui_component::{Theme, ThemeColor, ThemeMode};

use crate::config::{ThemePreference, UiStyle};

mod airbnb;
mod notion;
mod spacex;
mod vercel;

/// How an active tab is marked in the header strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabIndicatorKind {
    /// Notion: a short rounded bar above the tab.
    Bar,
    /// Vercel: a sharp full-width hairline on the tab's top edge.
    Hairline,
    /// Airbnb: a 2px ink underline anchored along the tab's bottom edge.
    BottomUnderline,
    /// SpaceX: a minimal high-contrast hairline.
    Minimal,
}

/// Colors used by the settings page to draw a miniature style preview.
#[derive(Debug, Clone, Copy)]
pub struct StyleCardPreview {
    pub canvas: Hsla,
    pub surface: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub primary: Hsla,
    pub on_primary: Hsla,
    pub link: Hsla,
}

/// Shape tokens consumed by the Markdown preview renderer.
#[derive(Debug, Clone, Copy)]
pub struct MarkdownStyleSpec {
    pub heading_divider_opacity: f32,
    pub quote_bg_opacity: f32,
    pub quote_bar_width: f32,
    pub quote_radius: f32,
    pub code_block_radius: f32,
    pub inline_code_radius: f32,
    pub card_radius: f32,
}

/// Full visual contract for one UI style in one color mode.
#[derive(Debug, Clone, Copy)]
pub struct UiStyleSpec {
    pub style: UiStyle,
    pub is_dark: bool,
    /// Small buttons, inputs, switches (`Theme::radius`).
    pub control_radius: f32,
    /// Cards, tables and grouped settings surfaces.
    pub card_radius: f32,
    /// Dialogs, popovers and floating panels (`Theme::radius_lg`).
    pub panel_radius: f32,
    /// Badges and chips. `9999.0` renders a pill.
    pub badge_radius: f32,
    /// Primary call-to-action buttons (welcome page, empty states).
    pub cta_radius: f32,
    pub enable_shadow: bool,
    pub focus_ring: bool,
    /// SpaceX draws primary actions as ghost outlines instead of fills.
    pub cta_outlined: bool,
    /// Airbnb and SpaceX frame secondary outline buttons in crisp ink rather than subtle border grey.
    pub secondary_outline_ink: bool,
    /// Airbnb renders sidebar mode tabs as soft pills.
    pub pill_sidebar_tabs: bool,
    /// Airbnb renders floating search bars and palette inputs as full pills.
    pub pill_search_bar: bool,
    /// Notion and Airbnb keep non-CTA chrome neutral so the primary accent stays restrained.
    pub restrained_chrome_accent: bool,
    /// SpaceX draws badges and icon frames as crisp 1px wireframes without muddy tints.
    pub wireframe_badges: bool,
    pub tab_indicator: TabIndicatorKind,
    pub uppercase_eyebrow: bool,
    pub mono_eyebrow: bool,
    pub eyebrow_tracking_px: f32,
    pub markdown: MarkdownStyleSpec,
    pub preview: StyleCardPreview,
}

/// Global snapshot of the active style tokens.
#[derive(Clone, Copy)]
struct ActiveUiStyle(UiStyleSpec);

impl Global for ActiveUiStyle {}

/// Returns the active style tokens, falling back to Notion before startup
/// applies a style or in tests without a global theme.
pub fn active_style_spec(cx: &App) -> UiStyleSpec {
    if let Some(active) = cx.try_global::<ActiveUiStyle>() {
        let mut spec = active.0;
        // `ThemeMode::System` can flip the theme without re-applying the style.
        // Keep the dark flag aligned with the actual palette every frame.
        if let Some(theme) = cx.try_global::<Theme>() {
            spec.is_dark = theme.is_dark();
        }
        return spec;
    }
    let is_dark = cx
        .try_global::<Theme>()
        .is_some_and(|theme| theme.is_dark());
    style_spec(UiStyle::Notion, is_dark)
}

/// Formats a small label (section eyebrow, group title) with the style's
/// capitalization and tracking treatment. GPUI has no letter-spacing property,
/// so wide tracking is approximated with thin spaces for ASCII labels.
pub fn eyebrow_label(text: &str, spec: &UiStyleSpec) -> String {
    let mut label = if spec.uppercase_eyebrow {
        text.to_uppercase()
    } else {
        text.to_string()
    };
    if spec.eyebrow_tracking_px >= 0.5 && label.is_ascii() {
        label = label
            .chars()
            .flat_map(|ch| [ch, '\u{2009}'])
            .collect::<String>();
        let _ = label.pop();
    }
    label
}

/// Returns subtle, style-matched elevation shadows for cards, or an empty vec
/// for flat 1px-hairline styles (`Vercel`, `SpaceX`).
pub fn card_shadows(spec: &UiStyleSpec) -> Vec<BoxShadow> {
    if !spec.enable_shadow {
        return Vec::new();
    }
    match spec.style {
        UiStyle::Notion => {
            if spec.is_dark {
                vec![BoxShadow {
                    color: rgba(0x000000, 0.24),
                    offset: point(px(0.0), px(2.0)),
                    blur_radius: px(8.0),
                    spread_radius: px(0.0),
                    inset: false,
                }]
            } else {
                vec![
                    BoxShadow {
                        color: rgba(0x000000, 0.03),
                        offset: point(px(0.0), px(1.0)),
                        blur_radius: px(2.0),
                        spread_radius: px(0.0),
                        inset: false,
                    },
                    BoxShadow {
                        color: rgba(0x000000, 0.04),
                        offset: point(px(0.0), px(4.0)),
                        blur_radius: px(12.0),
                        spread_radius: px(-2.0),
                        inset: false,
                    },
                ]
            }
        }
        UiStyle::Airbnb => {
            if spec.is_dark {
                vec![BoxShadow {
                    color: rgba(0x000000, 0.30),
                    offset: point(px(0.0), px(4.0)),
                    blur_radius: px(14.0),
                    spread_radius: px(0.0),
                    inset: false,
                }]
            } else {
                vec![
                    BoxShadow {
                        color: rgba(0x000000, 0.04),
                        offset: point(px(0.0), px(2.0)),
                        blur_radius: px(6.0),
                        spread_radius: px(0.0),
                        inset: false,
                    },
                    BoxShadow {
                        color: rgba(0x000000, 0.06),
                        offset: point(px(0.0), px(6.0)),
                        blur_radius: px(16.0),
                        spread_radius: px(-2.0),
                        inset: false,
                    },
                ]
            }
        }
        UiStyle::Vercel | UiStyle::SpaceX => Vec::new(),
    }
}

/// Returns subtle, style-matched elevation shadows for floating menus and search bars.
pub fn popover_shadows(spec: &UiStyleSpec) -> Vec<BoxShadow> {
    if !spec.enable_shadow {
        return Vec::new();
    }
    match spec.style {
        UiStyle::Notion => {
            if spec.is_dark {
                vec![BoxShadow {
                    color: rgba(0x000000, 0.34),
                    offset: point(px(0.0), px(6.0)),
                    blur_radius: px(18.0),
                    spread_radius: px(0.0),
                    inset: false,
                }]
            } else {
                vec![
                    BoxShadow {
                        color: rgba(0x000000, 0.04),
                        offset: point(px(0.0), px(1.0)),
                        blur_radius: px(3.0),
                        spread_radius: px(0.0),
                        inset: false,
                    },
                    BoxShadow {
                        color: rgba(0x000000, 0.06),
                        offset: point(px(0.0), px(8.0)),
                        blur_radius: px(20.0),
                        spread_radius: px(-4.0),
                        inset: false,
                    },
                ]
            }
        }
        UiStyle::Airbnb => {
            if spec.is_dark {
                vec![BoxShadow {
                    color: rgba(0x000000, 0.38),
                    offset: point(px(0.0), px(6.0)),
                    blur_radius: px(18.0),
                    spread_radius: px(0.0),
                    inset: false,
                }]
            } else {
                vec![
                    BoxShadow {
                        color: rgba(0x000000, 0.04),
                        offset: point(px(0.0), px(2.0)),
                        blur_radius: px(6.0),
                        spread_radius: px(0.0),
                        inset: false,
                    },
                    BoxShadow {
                        color: rgba(0x000000, 0.09),
                        offset: point(px(0.0), px(4.0)),
                        blur_radius: px(12.0),
                        spread_radius: px(0.0),
                        inset: false,
                    },
                ]
            }
        }
        UiStyle::Vercel | UiStyle::SpaceX => Vec::new(),
    }
}

/// Returns style-matched modal shadows (`Notion` Level-2 soft layers, `Airbnb` soft float).
pub fn modal_shadows(spec: &UiStyleSpec) -> Vec<BoxShadow> {
    if !spec.enable_shadow {
        return Vec::new();
    }
    match spec.style {
        UiStyle::Notion => {
            if spec.is_dark {
                vec![BoxShadow {
                    color: rgba(0x000000, 0.48),
                    offset: point(px(0.0), px(16.0)),
                    blur_radius: px(40.0),
                    spread_radius: px(0.0),
                    inset: false,
                }]
            } else {
                vec![
                    BoxShadow {
                        color: rgba(0x000000, 0.04),
                        offset: point(px(0.0), px(4.0)),
                        blur_radius: px(12.0),
                        spread_radius: px(0.0),
                        inset: false,
                    },
                    BoxShadow {
                        color: rgba(0x000000, 0.08),
                        offset: point(px(0.0), px(20.0)),
                        blur_radius: px(44.0),
                        spread_radius: px(-6.0),
                        inset: false,
                    },
                ]
            }
        }
        UiStyle::Airbnb => {
            if spec.is_dark {
                vec![BoxShadow {
                    color: rgba(0x000000, 0.50),
                    offset: point(px(0.0), px(16.0)),
                    blur_radius: px(38.0),
                    spread_radius: px(0.0),
                    inset: false,
                }]
            } else {
                vec![
                    BoxShadow {
                        color: rgba(0x000000, 0.05),
                        offset: point(px(0.0), px(4.0)),
                        blur_radius: px(12.0),
                        spread_radius: px(0.0),
                        inset: false,
                    },
                    BoxShadow {
                        color: rgba(0x000000, 0.10),
                        offset: point(px(0.0), px(12.0)),
                        blur_radius: px(28.0),
                        spread_radius: px(-4.0),
                        inset: false,
                    },
                ]
            }
        }
        UiStyle::Vercel | UiStyle::SpaceX => Vec::new(),
    }
}

/// Resolves the token set for a style and color mode.
pub fn style_spec(style: UiStyle, is_dark: bool) -> UiStyleSpec {
    match style {
        UiStyle::Notion => notion::spec(is_dark),
        UiStyle::Vercel => vercel::spec(is_dark),
        UiStyle::Airbnb => airbnb::spec(is_dark),
        UiStyle::SpaceX => spacex::spec(is_dark),
    }
}

/// Applies dark/light/system mode, the selected UI style, and optional custom
/// font families.
pub fn apply_style(
    pref: ThemePreference,
    style: UiStyle,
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
    let spec = style_spec(style, is_dark);
    let palette = match style {
        UiStyle::Notion => notion::palette(is_dark),
        UiStyle::Vercel => vercel::palette(is_dark),
        UiStyle::Airbnb => airbnb::palette(is_dark),
        UiStyle::SpaceX => spacex::palette(is_dark),
    };

    // Must run in a separate `Theme::update` after `Theme::change` so
    // `Theme::tokens` and `gpui_base` reconcile against the updated colors.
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

        apply_palette(&mut theme.colors, &palette, is_dark);
        theme.radius = px(spec.control_radius);
        theme.radius_lg = px(spec.panel_radius);
        theme.shadow = spec.enable_shadow;
        theme.focus_ring = spec.focus_ring;
    });

    cx.set_global(ActiveUiStyle(spec));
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

/// Concrete color values for one style and one mode.
#[derive(Debug, Clone, Copy)]
pub(super) struct Palette {
    pub canvas: u32,
    pub surface: u32,
    pub surface_alt: u32,
    pub surface_strong: u32,
    pub sidebar: u32,
    pub title_bar: u32,
    pub tab_bar: u32,
    pub tab_active: u32,
    pub status_bar: u32,
    pub border: u32,
    pub border_strong: u32,
    pub text: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
    pub primary: u32,
    pub primary_hover: u32,
    pub primary_active: u32,
    pub on_primary: u32,
    pub link: u32,
    pub danger: u32,
    pub warning: u32,
    pub success: u32,
    pub info: u32,
    pub ring: u32,
    pub scrollbar_thumb: u32,
    pub selection_alpha: f32,
}

pub(super) fn hex(v: u32) -> Hsla {
    rgba(v, 1.0)
}

pub(super) fn rgba(v: u32, a: f32) -> Hsla {
    let r = ((v >> 16) & 0xFF) as f32 / 255.0;
    let g = ((v >> 8) & 0xFF) as f32 / 255.0;
    let b = (v & 0xFF) as f32 / 255.0;
    Hsla::from(Rgba { r, g, b, a })
}

pub(super) fn blend(a: u32, b: u32, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    let ar = ((a >> 16) & 0xFF) as f32;
    let ag = ((a >> 8) & 0xFF) as f32;
    let ab = (a & 0xFF) as f32;
    let br = ((b >> 16) & 0xFF) as f32;
    let bg = ((b >> 8) & 0xFF) as f32;
    let bb = (b & 0xFF) as f32;
    let r = (ar + (br - ar) * t) / 255.0;
    let g = (ag + (bg - ag) * t) / 255.0;
    let b = (ab + (bb - ab) * t) / 255.0;
    Hsla::from(Rgba { r, g, b, a: 1.0 })
}

pub(super) fn preview(palette: &Palette) -> StyleCardPreview {
    StyleCardPreview {
        canvas: hex(palette.canvas),
        surface: hex(palette.surface),
        border: hex(palette.border),
        text: hex(palette.text),
        muted: hex(palette.text_muted),
        primary: hex(palette.primary),
        on_primary: hex(palette.on_primary),
        link: hex(palette.link),
    }
}

fn darken(v: u32, t: f32) -> Hsla {
    blend(v, 0x000000, t)
}

fn lighten(v: u32, t: f32) -> Hsla {
    blend(v, 0xffffff, t)
}

fn relative_luminance(v: u32) -> f32 {
    fn channel(c: u32) -> f32 {
        let s = c as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel((v >> 16) & 0xFF)
        + 0.7152 * channel((v >> 8) & 0xFF)
        + 0.0722 * channel(v & 0xFF)
}

fn contrast_ratio(a: u32, b: u32) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Picks crisp white or near-black foreground hex for a filled semantic control.
fn readable_on_hex(v: u32) -> u32 {
    if contrast_ratio(v, 0xffffff) >= 4.2 || relative_luminance(v) < 0.36 {
        0xffffff
    } else {
        0x0a0a0a
    }
}

/// Picks black or white text for a filled semantic control.
fn readable_on(v: u32) -> Hsla {
    hex(readable_on_hex(v))
}

fn switch_tokens(p: &Palette, is_dark: bool) -> (u32, u32) {
    if relative_luminance(p.primary) > 0.5 {
        // Bright ON track (Vercel Dark #ededed / SpaceX Dark #ffffff): dark knob contrasts with both ON and mid-grey OFF.
        (0x686872, 0x0a0a0a)
    } else {
        let off = if is_dark { 0x45454c } else { 0x9ca3af };
        (off, 0xffffff)
    }
}

fn apply_palette(c: &mut ThemeColor, p: &Palette, is_dark: bool) {
    let hover_shift = if is_dark { 0.12 } else { 0.08 };

    c.background = hex(p.canvas);
    c.foreground = hex(p.text);
    c.popover = hex(p.surface);
    c.popover_foreground = hex(p.text);
    c.muted = hex(p.surface_alt);
    c.muted_foreground = hex(p.text_muted);
    c.border = hex(p.border);
    c.input = hex(p.border_strong);
    c.list = hex(p.sidebar);
    c.list_hover = hex(p.surface_strong);
    c.list_active = rgba(p.primary, if is_dark { 0.20 } else { 0.14 });
    c.list_active_border = hex(p.primary);
    c.list_even = hex(p.surface);
    c.list_head = hex(p.surface_alt);
    c.list_highlight_foreground = hex(p.text);

    c.sidebar = hex(p.sidebar);
    c.sidebar_foreground = hex(p.text_secondary);
    c.sidebar_border = hex(p.border);
    c.sidebar_accent = hex(p.surface_strong);
    c.sidebar_accent_foreground = hex(p.text);
    c.sidebar_primary = hex(p.primary);
    c.sidebar_primary_foreground = hex(p.on_primary);

    c.title_bar = hex(p.title_bar);
    c.title_bar_border = hex(p.border);
    c.tab_bar = hex(p.tab_bar);
    c.tab = hex(p.tab_bar);
    c.tab_active = hex(p.tab_active);
    c.tab_foreground = hex(p.text_muted);
    c.tab_active_foreground = hex(p.text);
    c.tab_bar_segmented = hex(p.surface_alt);

    c.status_bar = hex(p.status_bar);
    c.status_bar_border = hex(p.border);

    c.primary = hex(p.primary);
    c.primary_hover = hex(p.primary_hover);
    c.primary_active = hex(p.primary_active);
    c.primary_foreground = hex(p.on_primary);
    c.button_primary = c.primary;
    c.button_primary_hover = c.primary_hover;
    c.button_primary_active = c.primary_active;
    c.button_primary_foreground = c.primary_foreground;

    c.secondary = hex(p.surface_strong);
    c.secondary_hover = lighten(p.surface_strong, hover_shift);
    c.secondary_active = darken(p.surface_strong, hover_shift);
    c.secondary_foreground = hex(p.text);
    c.button_secondary = c.secondary;
    c.button_secondary_hover = c.secondary_hover;
    c.button_secondary_active = c.secondary_active;
    c.button_secondary_foreground = c.secondary_foreground;

    c.button = hex(p.surface_alt);
    c.button_hover = lighten(p.surface_alt, hover_shift);
    c.button_active = darken(p.surface_alt, hover_shift);
    c.button_foreground = hex(p.text);

    c.accent = rgba(p.primary, if is_dark { 0.22 } else { 0.12 });
    c.accent_foreground = hex(p.text);
    c.link = hex(p.link);
    c.link_hover = if is_dark {
        lighten(p.link, 0.14)
    } else {
        darken(p.link, 0.14)
    };
    c.link_active = if is_dark {
        lighten(p.link, 0.24)
    } else {
        darken(p.link, 0.24)
    };
    c.selection = rgba(p.primary, p.selection_alpha);
    c.caret = hex(p.primary);
    c.ring = hex(p.ring);
    c.scrollbar = hex(p.canvas);
    c.scrollbar_thumb = hex(p.scrollbar_thumb);
    c.scrollbar_thumb_hover = if is_dark {
        lighten(p.scrollbar_thumb, 0.18)
    } else {
        darken(p.scrollbar_thumb, 0.18)
    };
    c.progress_bar = hex(p.primary);
    c.skeleton = hex(p.surface_alt);
    c.slider_bar = hex(p.border);
    c.slider_thumb = hex(p.primary);
    let (switch_off_hex, switch_thumb_hex) = switch_tokens(p, is_dark);
    c.switch = hex(switch_off_hex);
    c.switch_thumb = hex(switch_thumb_hex);
    c.overlay = rgba(0x000000, if is_dark { 0.62 } else { 0.38 });
    c.window_border = hex(p.border_strong);
    c.drag_border = hex(p.primary);
    c.drop_target = rgba(p.primary, 0.14);

    c.danger = hex(p.danger);
    c.danger_hover = if is_dark {
        lighten(p.danger, 0.12)
    } else {
        darken(p.danger, 0.10)
    };
    c.danger_active = if is_dark {
        lighten(p.danger, 0.22)
    } else {
        darken(p.danger, 0.20)
    };
    c.danger_foreground = readable_on(p.danger);
    c.button_danger = c.danger;
    c.button_danger_hover = c.danger_hover;
    c.button_danger_active = c.danger_active;
    c.button_danger_foreground = c.danger_foreground;

    c.warning = hex(p.warning);
    c.warning_hover = if is_dark {
        lighten(p.warning, 0.12)
    } else {
        darken(p.warning, 0.10)
    };
    c.warning_active = if is_dark {
        lighten(p.warning, 0.22)
    } else {
        darken(p.warning, 0.20)
    };
    c.warning_foreground = readable_on(p.warning);
    c.button_warning = c.warning;
    c.button_warning_hover = c.warning_hover;
    c.button_warning_active = c.warning_active;
    c.button_warning_foreground = c.warning_foreground;

    c.success = hex(p.success);
    c.success_hover = if is_dark {
        lighten(p.success, 0.12)
    } else {
        darken(p.success, 0.10)
    };
    c.success_active = if is_dark {
        lighten(p.success, 0.22)
    } else {
        darken(p.success, 0.20)
    };
    c.success_foreground = readable_on(p.success);
    c.button_success = c.success;
    c.button_success_hover = c.success_hover;
    c.button_success_active = c.success_active;
    c.button_success_foreground = c.success_foreground;

    c.info = hex(p.info);
    c.info_hover = if is_dark {
        lighten(p.info, 0.12)
    } else {
        darken(p.info, 0.10)
    };
    c.info_active = if is_dark {
        lighten(p.info, 0.22)
    } else {
        darken(p.info, 0.20)
    };
    c.info_foreground = readable_on(p.info);
    c.button_info = c.info;
    c.button_info_hover = c.info_hover;
    c.button_info_active = c.info_active;
    c.button_info_foreground = c.info_foreground;

    c.group_box = hex(p.surface_alt);
    c.group_box_foreground = hex(p.text);
    c.description_list_label = hex(p.surface_alt);
    c.description_list_label_foreground = hex(p.text_muted);

    c.table = hex(p.surface);
    c.table_head = hex(p.surface_alt);
    c.table_head_foreground = hex(p.text_secondary);
    c.table_even = blend(p.surface, p.surface_alt, 0.5);
    c.table_hover = hex(p.surface_strong);
    c.table_active = rgba(p.primary, if is_dark { 0.18 } else { 0.10 });
    c.table_active_border = hex(p.primary);
    c.table_row_border = hex(p.border_strong);
    c.table_foot = hex(p.surface_alt);
    c.table_foot_foreground = hex(p.text_secondary);

    c.chart_bullish = hex(p.success);
    c.chart_bearish = hex(p.danger);
    c.chart_grid = hex(p.border);

    c.red = hex(p.danger);
    c.red_light = rgba(p.danger, 0.16);
    c.green = hex(p.success);
    c.green_light = rgba(p.success, 0.16);
    c.blue = hex(p.link);
    c.blue_light = rgba(p.link, 0.16);
    c.yellow = hex(p.warning);
    c.yellow_light = rgba(p.warning, 0.16);
    c.magenta = hex(p.primary);
    c.magenta_light = rgba(p.primary, 0.16);
    c.cyan = hex(p.info);
    c.cyan_light = rgba(p.info, 0.16);
}

/// Semantic colors for side-by-side and unified diff rendering across all four
/// UI styles. Ensures red-delete / green-insert parity even under Vercel
/// (whose `colors.success` is blue) and strong readability in dark and light.
#[derive(Debug, Clone, Copy)]
pub struct DiffColors {
    pub delete_row_bg: Hsla,
    pub insert_row_bg: Hsla,
    pub delete_inline_bg: Hsla,
    pub insert_inline_bg: Hsla,
    pub delete_fg: Hsla,
    pub insert_fg: Hsla,
    pub padding_bg: Hsla,
    pub zebra_bg: Hsla,
    pub active_hunk_border: Hsla,
}

fn diff_semantic_fg_hex(is_dark: bool) -> (u32, u32) {
    if is_dark {
        (0xf87171, 0x4ade80)
    } else {
        (0xb91c1c, 0x15783a)
    }
}

/// Computes unified semantic diff colors adapted to `spec` and `colors`.
pub fn diff_colors(spec: &UiStyleSpec, colors: &ThemeColor) -> DiffColors {
    let (delete_fg_hex, insert_fg_hex) = diff_semantic_fg_hex(spec.is_dark);
    let (del_tint, ins_tint, row_alpha, inline_alpha) = if spec.is_dark {
        (0xef4444u32, 0x22c55eu32, 0.30, 0.55)
    } else {
        (0xdc2626u32, 0x16a34au32, 0.13, 0.30)
    };
    let active_hunk_border = if spec.style == UiStyle::Airbnb || spec.style == UiStyle::Notion {
        colors.foreground.opacity(0.45)
    } else {
        colors.primary.opacity(0.60)
    };

    DiffColors {
        delete_row_bg: rgba(del_tint, row_alpha),
        insert_row_bg: rgba(ins_tint, row_alpha),
        delete_inline_bg: rgba(del_tint, inline_alpha),
        insert_inline_bg: rgba(ins_tint, inline_alpha),
        delete_fg: hex(delete_fg_hex),
        insert_fg: hex(insert_fg_hex),
        padding_bg: colors.muted.opacity(if spec.is_dark { 0.34 } else { 0.36 }),
        zebra_bg: colors.muted.opacity(if spec.is_dark { 0.09 } else { 0.08 }),
        active_hunk_border,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_has_distinct_shape_tokens() {
        let notion = style_spec(UiStyle::Notion, false);
        let vercel = style_spec(UiStyle::Vercel, false);
        let airbnb = style_spec(UiStyle::Airbnb, false);
        let spacex = style_spec(UiStyle::SpaceX, false);

        assert_eq!(notion.style, UiStyle::Notion);
        assert_eq!(vercel.style, UiStyle::Vercel);
        assert_eq!(airbnb.style, UiStyle::Airbnb);
        assert_eq!(spacex.style, UiStyle::SpaceX);

        assert_eq!(notion.tab_indicator, TabIndicatorKind::Bar);
        assert_eq!(vercel.tab_indicator, TabIndicatorKind::Hairline);
        assert_eq!(airbnb.tab_indicator, TabIndicatorKind::BottomUnderline);
        assert_eq!(spacex.tab_indicator, TabIndicatorKind::Minimal);

        assert!(notion.enable_shadow);
        assert!(!vercel.enable_shadow);
        assert!(airbnb.enable_shadow);
        assert!(!spacex.enable_shadow);

        assert!(spacex.cta_outlined);
        assert!(spacex.wireframe_badges);
        assert!(spacex.uppercase_eyebrow);
        assert!(vercel.mono_eyebrow);
        assert_eq!(spacex.cta_radius, 32.0);
        assert_eq!(airbnb.cta_radius, 9999.0);
        assert!(airbnb.secondary_outline_ink);
        assert!(airbnb.pill_sidebar_tabs);
        assert!(airbnb.pill_search_bar);
        assert!(airbnb.restrained_chrome_accent);
        assert!(notion.restrained_chrome_accent);
        assert!(!notion.secondary_outline_ink);

        assert!(!card_shadows(&notion).is_empty());
        assert!(!card_shadows(&airbnb).is_empty());
        assert!(card_shadows(&vercel).is_empty());
        assert!(card_shadows(&spacex).is_empty());

        assert!(!popover_shadows(&notion).is_empty());
        assert!(!popover_shadows(&airbnb).is_empty());
        assert!(popover_shadows(&vercel).is_empty());
        assert!(popover_shadows(&spacex).is_empty());

        assert!(!modal_shadows(&notion).is_empty());
        assert!(!modal_shadows(&airbnb).is_empty());
        assert!(modal_shadows(&vercel).is_empty());
        assert!(modal_shadows(&spacex).is_empty());
    }

    #[test]
    fn outline_border_tokens_remain_distinct_from_surfaces() {
        for style in UiStyle::all() {
            for is_dark in [false, true] {
                let p = match style {
                    UiStyle::Notion => notion::palette(is_dark),
                    UiStyle::Vercel => vercel::palette(is_dark),
                    UiStyle::Airbnb => airbnb::palette(is_dark),
                    UiStyle::SpaceX => spacex::palette(is_dark),
                };
                assert_ne!(p.border_strong, p.canvas);
                assert_ne!(p.border_strong, p.surface);
            }
        }
    }

    #[test]
    fn all_styles_pass_wcag_button_text_and_switch_contrast() {
        for style in UiStyle::all() {
            for is_dark in [false, true] {
                let p = match style {
                    UiStyle::Notion => notion::palette(is_dark),
                    UiStyle::Vercel => vercel::palette(is_dark),
                    UiStyle::Airbnb => airbnb::palette(is_dark),
                    UiStyle::SpaceX => spacex::palette(is_dark),
                };
                assert!(
                    contrast_ratio(p.canvas, p.text) >= 7.0,
                    "{style:?} dark={is_dark} canvas/text contrast too low"
                );
                assert!(
                    contrast_ratio(p.surface, p.text) >= 7.0,
                    "{style:?} dark={is_dark} surface/text contrast too low"
                );
                let min_primary = if *style == UiStyle::Airbnb { 3.5 } else { 4.5 };
                assert!(
                    contrast_ratio(p.primary, p.on_primary) >= min_primary,
                    "{style:?} dark={is_dark} primary/on_primary contrast too low"
                );
                assert_eq!(readable_on_hex(p.danger), 0xffffff);
                assert!(contrast_ratio(p.danger, 0xffffff) >= 4.5);
                assert!(contrast_ratio(p.warning, readable_on_hex(p.warning)) >= 4.5);
                assert!(contrast_ratio(p.success, readable_on_hex(p.success)) >= 4.5);
                assert!(contrast_ratio(p.info, readable_on_hex(p.info)) >= 4.5);

                let (switch_off, switch_thumb) = switch_tokens(&p, is_dark);
                assert_ne!(switch_off, p.primary);
                assert!(contrast_ratio(p.primary, switch_thumb) >= 3.0);
                assert!(contrast_ratio(switch_off, switch_thumb) >= 2.0);
            }
        }
    }

    #[test]
    fn style_specs_follow_dark_mode() {
        for style in UiStyle::all() {
            let light = style_spec(*style, false);
            let dark = style_spec(*style, true);
            assert!(!light.is_dark);
            assert!(dark.is_dark);
            assert_ne!(
                light.preview.canvas, dark.preview.canvas,
                "each style needs a separate dark canvas"
            );
        }
    }

    #[test]
    fn diff_colors_use_green_inserts_and_pass_contrast_across_all_styles() {
        let mut theme_colors = ThemeColor::default();
        for style in UiStyle::all() {
            for is_dark in [false, true] {
                let p = match style {
                    UiStyle::Notion => notion::palette(is_dark),
                    UiStyle::Vercel => vercel::palette(is_dark),
                    UiStyle::Airbnb => airbnb::palette(is_dark),
                    UiStyle::SpaceX => spacex::palette(is_dark),
                };
                apply_palette(&mut theme_colors, &p, is_dark);
                let spec = style_spec(*style, is_dark);
                let dc = diff_colors(&spec, &theme_colors);

                let (del_hex, ins_hex) = diff_semantic_fg_hex(is_dark);
                assert!(
                    contrast_ratio(p.canvas, del_hex) >= 4.5,
                    "{style:?} dark={is_dark} diff delete_fg contrast too low"
                );
                assert!(
                    contrast_ratio(p.canvas, ins_hex) >= 4.5,
                    "{style:?} dark={is_dark} diff insert_fg contrast too low"
                );

                // Insert foreground and tint must be genuinely green (hue ~120–160 deg = 0.33..0.46),
                // never falling back to Vercel's blue accent (~0.58–0.65).
                assert!(
                    (0.30..=0.46).contains(&dc.insert_fg.h),
                    "{style:?} dark={is_dark} insert_fg hue {} is not green",
                    dc.insert_fg.h
                );
                assert!(
                    (0.30..=0.46).contains(&dc.insert_row_bg.h),
                    "{style:?} dark={is_dark} insert_row_bg hue {} is not green",
                    dc.insert_row_bg.h
                );
                let min_row_alpha = if is_dark { 0.25 } else { 0.10 };
                assert!(
                    dc.insert_row_bg.a >= min_row_alpha && dc.delete_row_bg.a >= min_row_alpha,
                    "{style:?} dark={is_dark} diff row tint alpha is too low"
                );
                let min_inline_alpha = if is_dark { 0.45 } else { 0.22 };
                assert!(
                    dc.insert_inline_bg.a >= min_inline_alpha
                        && dc.delete_inline_bg.a >= min_inline_alpha,
                    "{style:?} dark={is_dark} diff inline tint alpha is too low"
                );
            }
        }
    }
}
