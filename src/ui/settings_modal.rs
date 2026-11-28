//! Dedicated 4-section Settings Modal (`Ctrl+,`).
//!
//! Sections:
//! 1. Appearance & Language (Dark/Light/System, Color Scheme, zh-CN/en/ja)
//! 2. Reading & Typography (Font Size, Line Height, Word Wrap, Line Numbers)
//! 3. Markdown (Default Mode, Sync Scroll, Large MD Threshold, Max Reading Width)
//! 4. Shortcuts & Data (Shortcut cheat sheet, Config path, Clear Recent, Reset Defaults)

use std::path::PathBuf;

use gpui::{
    AnyElement, App, ClipboardItem, Context, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _,
    Window, div, img, prelude::FluentBuilder as _, px, relative,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_kit_assets::IconName as LucideIcon;

use crate::config::{
    AppConfig, ColorScheme, DEFAULT_FONT_SIZE, DefaultMdMode, MAX_FONT_SIZE, MIN_FONT_SIZE,
    ThemePreference,
};
use crate::i18n::{Locale, Strings, strings};

/// Active section inside the Settings Modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsSection {
    #[default]
    Appearance,
    Reading,
    Markdown,
    ShortcutsData,
    About,
}

/// Events emitted immediately as user interacts with Settings controls.
#[derive(Debug, Clone)]
pub enum SettingsEvent {
    ConfigChanged(Box<AppConfig>),
    ClearRecentFiles,
    ResetDefaults,
    Closed,
}

impl gpui::EventEmitter<SettingsEvent> for SettingsModal {}

/// Centered Settings Modal view.
pub struct SettingsModal {
    visible: bool,
    section: SettingsSection,
    config: AppConfig,
    config_path: PathBuf,
    feedback: Option<SharedString>,
    confirm_reset: bool,
}

impl SettingsModal {
    pub fn new(config: AppConfig, config_path: PathBuf, _cx: &mut Context<Self>) -> Self {
        Self {
            visible: false,
            section: SettingsSection::Appearance,
            config,
            config_path,
            feedback: None,
            confirm_reset: false,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn open(&mut self, config: AppConfig, cx: &mut Context<Self>) {
        self.config = config;
        self.feedback = None;
        self.confirm_reset = false;
        self.visible = true;
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.visible {
            self.visible = false;
            self.feedback = None;
            self.confirm_reset = false;
            cx.emit(SettingsEvent::Closed);
            cx.notify();
        }
    }

    pub fn sync_config(&mut self, config: AppConfig, cx: &mut Context<Self>) {
        self.config = config;
        cx.notify();
    }

    fn emit_change(&mut self, cx: &mut Context<Self>) {
        self.config.sanitize();
        self.feedback = None;
        self.confirm_reset = false;
        cx.emit(SettingsEvent::ConfigChanged(Box::new(self.config.clone())));
        cx.notify();
    }
}

impl Render for SettingsModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible {
            return div().into_any_element();
        }

        let s = strings(self.config.locale);
        let colors = cx.theme().colors;

        let nav_items = [
            (
                SettingsSection::Appearance,
                LucideIcon::Palette,
                s.settings_sec_appearance,
            ),
            (
                SettingsSection::Reading,
                LucideIcon::Type,
                s.settings_sec_reading,
            ),
            (
                SettingsSection::Markdown,
                LucideIcon::BookOpen,
                s.settings_sec_markdown,
            ),
            (
                SettingsSection::ShortcutsData,
                LucideIcon::Keyboard,
                s.settings_sec_data,
            ),
            (SettingsSection::About, LucideIcon::Info, s.settings_sec_about),
        ];

        let content: AnyElement = match self.section {
            SettingsSection::Appearance => self.render_appearance(s, cx),
            SettingsSection::Reading => self.render_reading(s, cx),
            SettingsSection::Markdown => self.render_markdown(s, cx),
            SettingsSection::ShortcutsData => self.render_shortcuts_data(s, cx),
            SettingsSection::About => self.render_about(s, cx),
        };

        div()
            .id("settings-modal-backdrop")
            .absolute()
            .inset_0()
            .bg(gpui::black().opacity(0.45))
            .occlude()
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close(cx)),
            )
            .child(
                div()
                    .id("settings-modal-card")
                    .role(gpui::Role::Dialog)
                    .w(px(900.0))
                    .h(px(640.0))
                    .max_w(relative(0.94))
                    .max_h(relative(0.92))
                    .rounded_xl()
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .shadow_xl()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    // Header
                    .child(
                        div()
                            .h(px(48.0))
                            .px_4()
                            .border_b_1()
                            .border_color(colors.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(gpui_component::Icon::new(LucideIcon::Settings).small())
                                    .child(
                                        div()
                                            .text_size(px(14.5))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(colors.foreground)
                                            .child(s.settings_title),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(colors.muted)
                                            .text_size(px(10.5))
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .text_color(colors.muted_foreground)
                                            .child("Ctrl+,"),
                                    ),
                            )
                            .child(
                                Button::new("settings-close-x")
                                    .xsmall()
                                    .ghost()
                                    .icon(LucideIcon::Close)
                                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                            ),
                    )
                    // Body: Left nav + Right form
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            // Nav rail
                            .child(
                                div()
                                    .w(px(176.0))
                                    .flex_shrink_0()
                                    .h_full()
                                    .p_2p5()
                                    .border_r_1()
                                    .border_color(colors.border)
                                    .bg(colors.sidebar.opacity(0.6))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .children(nav_items.into_iter().enumerate().map(
                                        |(ix, (sec, icon, label))| {
                                            let active = self.section == sec;
                                            div()
                                                .id(("settings-nav", ix))
                                                .px_3()
                                                .py_2()
                                                .rounded_md()
                                                .cursor_pointer()
                                                .bg(if active {
                                                    colors.list_active
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .hover(|st| st.bg(colors.list_hover))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.section = sec;
                                                    this.feedback = None;
                                                    this.confirm_reset = false;
                                                    cx.notify();
                                                }))
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_color(if active {
                                                            colors.primary
                                                        } else {
                                                            colors.muted_foreground
                                                        })
                                                        .child(
                                                            gpui_component::Icon::new(icon).small(),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(12.5))
                                                        .font_weight(if active {
                                                            gpui::FontWeight::SEMIBOLD
                                                        } else {
                                                            gpui::FontWeight::NORMAL
                                                        })
                                                        .text_color(colors.foreground)
                                                        .child(label),
                                                )
                                        },
                                    )),
                            )
                            // Right form pane
                            .child(
                                div()
                                    .id("settings-form-scroll")
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .overflow_y_scroll()
                                    .p_5()
                                    .child(content),
                            ),
                    )
                    // Footer
                    .child(
                        div()
                            .h(px(46.0))
                            .px_4()
                            .border_t_1()
                            .border_color(colors.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(colors.primary)
                                    .when_some(self.feedback.clone(), |d, msg| d.child(msg)),
                            )
                            .child(
                                Button::new("settings-done")
                                    .small()
                                    .primary()
                                    .label(s.settings_close)
                                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl SettingsModal {
    fn render_appearance(&self, s: &Strings, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;

        let themes = [
            (ThemePreference::Dark, s.theme_dark, LucideIcon::Moon),
            (ThemePreference::Light, s.theme_light, LucideIcon::Sun),
            (
                ThemePreference::System,
                s.theme_system,
                LucideIcon::SlidersHorizontal,
            ),
        ];

        let schemes = [
            (
                ColorScheme::Charcoal,
                s.scheme_charcoal,
                gpui::rgb(0x181a1f),
                gpui::rgb(0x6c9ef8),
            ),
            (
                ColorScheme::Midnight,
                s.scheme_midnight,
                gpui::rgb(0x131722),
                gpui::rgb(0x7c8cf8),
            ),
            (
                ColorScheme::Paper,
                s.scheme_paper,
                gpui::rgb(0xfaf7f0),
                gpui::rgb(0xb45309),
            ),
        ];

        div()
            .flex()
            .flex_col()
            .gap_5()
            // Theme Mode
            .child(setting_row(
                s.settings_theme_mode,
                s.settings_theme_mode_desc,
                &colors,
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .children(themes.into_iter().enumerate().map(|(ix, (pref, lbl, ic))| {
                        let active = self.config.theme_mode == pref;
                        Button::new(("set-theme", ix))
                            .small()
                            .when(active, |b| b.primary())
                            .when(!active, |b| b.outline())
                            .icon(ic)
                            .label(lbl)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.config.theme_mode = pref;
                                this.emit_change(cx);
                            }))
                    })),
            ))
            // Color Scheme
            .child(setting_row(
                s.settings_color_scheme,
                s.settings_color_scheme_desc,
                &colors,
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(schemes.into_iter().enumerate().map(
                        |(ix, (scheme, lbl, swatch_bg, swatch_fg))| {
                            let active = self.config.color_scheme == scheme;
                            div()
                                .id(("set-scheme", ix))
                                .px_3()
                                .py_1p5()
                                .rounded_md()
                                .cursor_pointer()
                                .border_1()
                                .border_color(if active {
                                    colors.primary
                                } else {
                                    colors.border
                                })
                                .bg(if active {
                                    colors.primary.opacity(0.14)
                                } else {
                                    colors.muted.opacity(0.45)
                                })
                                .hover(|st| st.bg(colors.list_hover))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.config.color_scheme = scheme;
                                    this.emit_change(cx);
                                }))
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .w(px(14.0))
                                        .h(px(14.0))
                                        .rounded_full()
                                        .bg(swatch_bg)
                                        .border_2()
                                        .border_color(swatch_fg),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(colors.foreground)
                                        .child(lbl),
                                )
                        },
                    )),
            ))
            // Language
            .child(setting_row(
                s.settings_language,
                s.settings_language_desc,
                &colors,
                div().flex().items_center().gap_1p5().children(
                    Locale::all().iter().enumerate().map(|(ix, &loc)| {
                        let active = self.config.locale == loc;
                        Button::new(("set-locale", ix))
                            .small()
                            .when(active, |b| b.primary())
                            .when(!active, |b| b.outline())
                            .label(loc.display_name())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.config.locale = loc;
                                this.emit_change(cx);
                            }))
                    }),
                ),
            ))
            .into_any_element()
    }

    fn render_reading(&self, s: &Strings, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let line_heights = [
            (1.35f32, s.settings_lh_compact),
            (1.55f32, s.settings_lh_comfortable),
            (1.80f32, s.settings_lh_relaxed),
        ];

        div()
            .flex()
            .flex_col()
            .gap_5()
            // Font size
            .child(setting_row(
                s.settings_font_size,
                s.settings_font_size_desc,
                &colors,
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("set-fs-dec")
                            .small()
                            .outline()
                            .icon(LucideIcon::Minus)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.font_size =
                                    (this.config.font_size - 1.0).max(MIN_FONT_SIZE);
                                this.emit_change(cx);
                            })),
                    )
                    .child(
                        div()
                            .min_w(px(56.0))
                            .text_center()
                            .text_size(px(13.0))
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_color(colors.foreground)
                            .child(format!("{} px", self.config.font_size.round() as i32)),
                    )
                    .child(
                        Button::new("set-fs-inc")
                            .small()
                            .outline()
                            .icon(LucideIcon::Plus)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.font_size =
                                    (this.config.font_size + 1.0).min(MAX_FONT_SIZE);
                                this.emit_change(cx);
                            })),
                    )
                    .child(
                        Button::new("set-fs-reset")
                            .small()
                            .ghost()
                            .icon(LucideIcon::RotateCcw)
                            .tooltip(s.zoom_reset)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.font_size = DEFAULT_FONT_SIZE;
                                this.emit_change(cx);
                            })),
                    ),
            ))
            // Line height
            .child(setting_row(
                s.settings_line_height,
                s.settings_line_height_desc,
                &colors,
                div().flex().items_center().gap_1p5().children(
                    line_heights.into_iter().enumerate().map(|(ix, (lh, lbl))| {
                        let active = (self.config.line_height - lh).abs() < 0.05;
                        Button::new(("set-lh", ix))
                            .small()
                            .when(active, |b| b.primary())
                            .when(!active, |b| b.outline())
                            .label(lbl)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.config.line_height = lh;
                                this.emit_change(cx);
                            }))
                    }),
                ),
            ))
            // Word Wrap
            .child(setting_inline_switch(
                "set-word-wrap",
                s.settings_word_wrap,
                s.settings_word_wrap_desc,
                self.config.word_wrap,
                &colors,
                cx.listener(|this, checked: &bool, _, cx| {
                    this.config.word_wrap = *checked;
                    this.emit_change(cx);
                }),
            ))
            // Monospace font family
            .child(setting_row(
                s.settings_mono_font,
                s.settings_mono_font_desc,
                &colors,
                {
                    let presets: &[(&str, Option<&str>)] = &[
                        (s.settings_font_system_default, None),
                        ("Consolas", Some("Consolas")),
                        ("Cascadia Code", Some("Cascadia Code")),
                        ("JetBrains Mono", Some("JetBrains Mono")),
                        ("Fira Code", Some("Fira Code")),
                        ("Sarasa Mono SC", Some("Sarasa Mono SC")),
                    ];
                    div().flex().flex_wrap().items_center().gap_1p5().children(
                        presets.iter().enumerate().map(|(ix, &(label, val))| {
                            let active = self.config.mono_font_family.as_deref() == val;
                            let val_owned = val.map(ToOwned::to_owned);
                            Button::new(("set-mono-font", ix))
                                .small()
                                .when(active, |b| b.primary())
                                .when(!active, |b| b.outline())
                                .label(label.to_string())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.config.mono_font_family = val_owned.clone();
                                    this.emit_change(cx);
                                }))
                        }),
                    )
                },
            ))
            // Line Numbers
            .child(setting_inline_switch(
                "set-line-numbers",
                s.settings_line_numbers,
                s.settings_line_numbers_desc,
                self.config.show_line_numbers,
                &colors,
                cx.listener(|this, checked: &bool, _, cx| {
                    this.config.show_line_numbers = *checked;
                    this.emit_change(cx);
                }),
            ))
            // Restore Session
            .child(setting_inline_switch(
                "set-restore-session",
                s.settings_restore_session,
                s.settings_restore_session_desc,
                self.config.restore_session,
                &colors,
                cx.listener(|this, checked: &bool, _, cx| {
                    this.config.restore_session = *checked;
                    this.emit_change(cx);
                }),
            ))
            // Minimize to System Tray on Close
            .child(setting_inline_switch(
                "set-close-to-tray",
                s.settings_close_to_tray,
                s.settings_close_to_tray_desc,
                self.config.close_to_tray,
                &colors,
                cx.listener(|this, checked: &bool, _, cx| {
                    this.config.close_to_tray = *checked;
                    this.emit_change(cx);
                }),
            ))
            .into_any_element()
    }

    fn render_markdown(&self, s: &Strings, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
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

        div()
            .flex()
            .flex_col()
            .gap_5()
            // Default MD Mode
            .child(setting_row(
                s.settings_default_md_mode,
                s.settings_default_md_mode_desc,
                &colors,
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .children(modes.into_iter().enumerate().map(|(ix, (m, lbl))| {
                        let active = self.config.default_md_mode == m;
                        Button::new(("set-md-mode", ix))
                            .small()
                            .when(active, |b| b.primary())
                            .when(!active, |b| b.outline())
                            .label(lbl)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.config.default_md_mode = m;
                                this.emit_change(cx);
                            }))
                    })),
            ))
            // Load Remote Images
            .child(setting_inline_switch(
                "set-remote-images",
                s.settings_load_remote_images,
                s.settings_load_remote_images_desc,
                self.config.load_remote_images,
                &colors,
                cx.listener(|this, checked: &bool, _, cx| {
                    this.config.load_remote_images = *checked;
                    this.emit_change(cx);
                }),
            ))
            // Sync Scroll
            .child(setting_inline_switch(
                "set-sync-scroll",
                s.settings_sync_scroll,
                s.settings_sync_scroll_desc,
                self.config.sync_scroll,
                &colors,
                cx.listener(|this, checked: &bool, _, cx| {
                    this.config.sync_scroll = *checked;
                    this.emit_change(cx);
                }),
            ))
            // Huge MD threshold
            .child(setting_row(
                s.settings_md_threshold,
                s.settings_md_threshold_desc,
                &colors,
                div().flex().items_center().gap_1p5().children(
                    thresholds.into_iter().enumerate().map(|(ix, mb)| {
                        let active = self.config.md_huge_threshold_mb == mb;
                        Button::new(("set-md-thresh", ix))
                            .small()
                            .when(active, |b| b.primary())
                            .when(!active, |b| b.outline())
                            .label(format!("{mb} MB"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.config.md_huge_threshold_mb = mb;
                                this.emit_change(cx);
                            }))
                    }),
                ),
            ))
            // Max Reading Width
            .child(setting_row(
                s.settings_md_width,
                s.settings_md_width_desc,
                &colors,
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .children(widths.into_iter().enumerate().map(|(ix, (w, lbl))| {
                        let active = self.config.md_max_width == w;
                        Button::new(("set-md-width", ix))
                            .small()
                            .when(active, |b| b.primary())
                            .when(!active, |b| b.outline())
                            .label(lbl)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.config.md_max_width = w;
                                this.emit_change(cx);
                            }))
                    })),
            ))
            .into_any_element()
    }

    fn render_shortcuts_data(&self, s: &Strings, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let shortcuts = [
            ("Ctrl+O", s.shortcut_open_file),
            ("Ctrl+Shift+O", s.open_folder),
            ("Ctrl+P", s.shortcut_quick_open),
            ("Ctrl+Shift+P", s.shortcut_command_palette),
            ("Ctrl+F / F3", s.shortcut_search),
            ("Ctrl+G", s.shortcut_goto_line),
            ("Ctrl+1 / 2 / 3", s.shortcut_modes),
            ("Alt+Z", s.shortcut_wrap),
            ("Ctrl+B", s.shortcut_sidebar),
            ("Ctrl+=", s.zoom_in),
            ("Ctrl+-", s.zoom_out),
            ("Ctrl+0", s.zoom_reset),
            ("Ctrl+,", s.shortcut_settings),
            ("F5", s.reload_file),
        ];

        div()
            .flex()
            .flex_col()
            .gap_5()
            // Shortcuts table
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors.foreground)
                            .child(s.shortcuts_title),
                    )
                    .child(
                        div()
                            .rounded_lg()
                            .border_1()
                            .border_color(colors.border)
                            .bg(colors.muted.opacity(0.25))
                            .p_2p5()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(shortcuts.into_iter().map(|(keys, desc)| {
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .py_0p5()
                                    .text_size(px(12.0))
                                    .child(div().text_color(colors.muted_foreground).child(desc))
                                    .child(
                                        div()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(colors.muted)
                                            .border_1()
                                            .border_color(colors.border)
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .text_size(px(11.0))
                                            .text_color(colors.foreground)
                                            .child(keys),
                                    )
                            })),
                    ),
            )
            // Config path & maintenance actions
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colors.foreground)
                            .child(s.settings_config_path),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(colors.border)
                                    .bg(colors.muted.opacity(0.35))
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_size(px(11.5))
                                    .text_color(colors.muted_foreground)
                                    .truncate()
                                    .child(self.config_path.display().to_string()),
                            )
                            .child(
                                Button::new("set-copy-cfg-path")
                                    .small()
                                    .outline()
                                    .icon(LucideIcon::Copy)
                                    .tooltip(s.settings_copy_path)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let p = this.config_path.display().to_string();
                                        cx.write_to_clipboard(ClipboardItem::new_string(p));
                                        this.feedback =
                                            Some(strings(this.config.locale).copied.into());
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("set-open-cfg-dir")
                                    .small()
                                    .outline()
                                    .icon(LucideIcon::FolderOpen)
                                    .tooltip(s.settings_open_config_dir)
                                    .on_click(cx.listener(|this, _, _, _| {
                                        if let Some(parent) = this.config_path.parent() {
                                            let _ = open::that(parent);
                                        }
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .pt_1()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .child(
                                Button::new("set-clear-recent")
                                    .small()
                                    .outline()
                                    .icon(LucideIcon::Trash)
                                    .label(s.clear_recent)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.config.clear_recent_files();
                                        this.feedback = Some(
                                            strings(this.config.locale)
                                                .settings_cleared_recent
                                                .into(),
                                        );
                                        cx.emit(SettingsEvent::ClearRecentFiles);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("set-reset-defaults")
                                    .small()
                                    .danger()
                                    .icon(LucideIcon::RotateCcw)
                                    .label(if self.confirm_reset {
                                        s.settings_confirm_reset
                                    } else {
                                        s.settings_reset_defaults
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.confirm_reset {
                                            this.confirm_reset = true;
                                            cx.notify();
                                            return;
                                        }
                                        this.confirm_reset = false;
                                        this.config.reset_defaults();
                                        this.feedback = Some(
                                            strings(this.config.locale).settings_reset_done.into(),
                                        );
                                        cx.emit(SettingsEvent::ResetDefaults);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_about(&self, s: &Strings, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        let os_label = detect_os_version();
        let arch = std::env::consts::ARCH;
        let repo_url = "https://github.com/dbDev-code/gmtext";
        let repo_display = "github.com/dbDev-code/gmtext";

        let support_payload = format!(
            "Gmtext: {version}\n{}: {}\n{}: {os_label}\n{}: {arch}",
            s.about_env_label, s.about_env_desktop, s.about_os_label, s.about_arch_label,
        );

        let info_tiles = [
            (s.about_version_label, version.clone()),
            (s.about_env_label, s.about_env_desktop.to_string()),
            (s.about_os_label, os_label),
            (s.about_arch_label, arch.to_string()),
        ];

        div()
            .flex()
            .flex_col()
            .gap_4()
            // Brand strip
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        img("brand/gmtext.png")
                            .w(px(36.0))
                            .h(px(36.0))
                            .object_fit(gpui::ObjectFit::Contain)
                            .rounded_md()
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(14.5))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(colors.foreground)
                                            .child(s.app_name),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(colors.muted_foreground)
                                            .child(version),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(colors.muted_foreground)
                                    .truncate()
                                    .child(s.tagline),
                            ),
                    ),
            )
            // Support Info Card
            .child(
                div()
                    .p_4()
                    .rounded_lg()
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.muted.opacity(0.25))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(colors.foreground)
                                            .child(s.about_support_title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(colors.muted_foreground)
                                            .child(s.about_support_desc),
                                    ),
                            )
                            .child(
                                Button::new("about-copy-support")
                                    .small()
                                    .outline()
                                    .icon(LucideIcon::Copy)
                                    .label(s.about_copy_support)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            support_payload.clone(),
                                        ));
                                        this.feedback = Some(
                                            strings(this.config.locale)
                                                .about_support_copied
                                                .into(),
                                        );
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .gap_2()
                            .children(info_tiles.into_iter().enumerate().map(|(ix, (label, val))| {
                                div()
                                    .flex_1()
                                    .min_w(px(if ix == 2 { 210.0 } else { 0.0 }))
                                    .px_2p5()
                                    .py_2()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(colors.border.opacity(0.65))
                                    .bg(colors.background.opacity(0.75))
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(colors.muted_foreground)
                                            .truncate()
                                            .child(label),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(colors.foreground)
                                            .when(ix != 2, |d| d.truncate())
                                            .child(val),
                                    )
                            })),
                    ),
            )
            // GitHub Repository Card
            .child(
                div()
                    .id("about-github-card")
                    .p_4()
                    .rounded_lg()
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.muted.opacity(0.25))
                    .cursor_pointer()
                    .hover(|st| st.bg(colors.list_hover))
                    .on_click(move |_, _, _| {
                        let _ = open::that(repo_url);
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .w(px(34.0))
                                    .h(px(34.0))
                                    .rounded_md()
                                    .bg(colors.muted)
                                    .border_1()
                                    .border_color(colors.border)
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(colors.foreground)
                                    .child(
                                        gpui_component::Icon::new(LucideIcon::Github)
                                            .size(px(18.0)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(colors.foreground)
                                            .child(s.about_github_title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(colors.primary)
                                            .truncate()
                                            .child(repo_display),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(colors.muted_foreground)
                                            .truncate()
                                            .child(s.about_github_desc),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(colors.muted_foreground)
                            .child(gpui_component::Icon::new(LucideIcon::ExternalLink).small()),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(target_os = "windows")]
fn detect_os_version() -> String {
    #[repr(C)]
    struct OsVersionInfoW {
        dw_os_version_info_size: u32,
        dw_major_version: u32,
        dw_minor_version: u32,
        dw_build_number: u32,
        dw_platform_id: u32,
        sz_csd_version: [u16; 128],
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(lp_version_information: *mut OsVersionInfoW) -> i32;
    }

    let mut info = OsVersionInfoW {
        dw_os_version_info_size: std::mem::size_of::<OsVersionInfoW>() as u32,
        dw_major_version: 0,
        dw_minor_version: 0,
        dw_build_number: 0,
        dw_platform_id: 0,
        sz_csd_version: [0; 128],
    };
    let status = unsafe { RtlGetVersion(&mut info) };
    if status == 0 {
        let (maj, min, build) = (
            info.dw_major_version,
            info.dw_minor_version,
            info.dw_build_number,
        );
        if maj == 10 && build >= 22000 {
            format!("Windows 11 ({maj}.{min}.{build})")
        } else if maj == 10 {
            format!("Windows 10 ({maj}.{min}.{build})")
        } else {
            format!("Windows ({maj}.{min}.{build})")
        }
    } else {
        "Windows".to_string()
    }
}

#[cfg(not(target_os = "windows"))]
fn detect_os_version() -> String {
    match std::env::consts::OS {
        "macos" => "macOS".to_string(),
        "linux" => "Linux".to_string(),
        other => other.to_string(),
    }
}

fn setting_row(
    title: &'static str,
    desc: &'static str,
    colors: &gpui_component::ThemeColor,
    control: impl IntoElement,
) -> gpui::Div {
    div()
        .pb_4()
        .border_b_1()
        .border_color(colors.border.opacity(0.5))
        .flex()
        .flex_col()
        .gap_2p5()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(colors.foreground)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(colors.muted_foreground)
                        .child(desc),
                ),
        )
        .child(control)
}

fn setting_inline_switch(
    id: &'static str,
    title: &'static str,
    desc: &'static str,
    checked: bool,
    colors: &gpui_component::ThemeColor,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> gpui::Div {
    div()
        .pb_4()
        .border_b_1()
        .border_color(colors.border.opacity(0.5))
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(colors.foreground)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(colors.muted_foreground)
                        .child(desc),
                ),
        )
        .child(Switch::new(id).checked(checked).on_change(on_change))
}
