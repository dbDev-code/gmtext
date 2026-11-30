//! Dedicated split-pane Settings Modal (`Ctrl+,`).
//!
//! Sections:
//! 1. General (Language, Session Restore, System Tray close behavior)
//! 2. Appearance (Theme Mode segmented control, miniature live-palette cards)
//! 3. Reading & Typography (Live preview specimen, Font Size stepper, Line Height, Monospace Font, Wrap, Line Numbers)
//! 4. Markdown (Default View Mode, Remote Images, Sync Scroll, Reading Width, Large-doc Threshold)
//! 5. Shortcuts & Data (2-column shortcut grid, Config Path actions, Clear Recent, Reset Defaults)
//! 6. About (Brand identity, Support Environment tiles, GitHub repository)

use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, App, ClipboardItem, Context, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _,
    Window, div, img, prelude::FluentBuilder as _, px, relative,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Disableable as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_kit_assets::IconName as LucideIcon;

use crate::config::{
    AppConfig, ColorScheme, DEFAULT_FONT_SIZE, DefaultMdMode, MAX_FONT_SIZE, MIN_FONT_SIZE,
    ThemePreference,
};
use crate::file_assoc::IntegrationStatus;
use crate::i18n::{Locale, Strings, strings};

/// Active section inside the Settings Modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsSection {
    #[default]
    General,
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

/// Centered split-pane Settings Modal view.
pub struct SettingsModal {
    visible: bool,
    section: SettingsSection,
    config: AppConfig,
    config_path: PathBuf,
    feedback: Option<SharedString>,
    confirm_reset: bool,
    integration_status: IntegrationStatus,
}

impl SettingsModal {
    pub fn new(config: AppConfig, config_path: PathBuf, _cx: &mut Context<Self>) -> Self {
        Self {
            visible: false,
            section: SettingsSection::General,
            config,
            config_path,
            feedback: None,
            confirm_reset: false,
            integration_status: IntegrationStatus::default(),
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn open(&mut self, config: AppConfig, cx: &mut Context<Self>) {
        self.config = config;
        self.feedback = None;
        self.confirm_reset = false;
        self.integration_status = crate::file_assoc::query_integration_status();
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

    /// Re-read Windows integration state, e.g. after returning from Default Apps.
    pub fn refresh_integration_status(&mut self, cx: &mut Context<Self>) {
        let next = crate::file_assoc::query_integration_status();
        if next != self.integration_status {
            self.integration_status = next;
            cx.notify();
        }
    }

    fn register_assoc(&mut self, open_system_settings: bool, cx: &mut Context<Self>) {
        let s = strings(self.config.locale);
        let result = match std::env::current_exe() {
            Ok(exe) => crate::file_assoc::register_file_associations(&exe),
            Err(err) => Err(err.into()),
        };
        match result {
            Ok(()) => {
                self.feedback = Some(s.assoc_feedback_registered.into());
                if open_system_settings
                    && let Err(err) = crate::file_assoc::open_windows_default_apps()
                {
                    tracing::warn!("Failed to open Windows default apps settings: {err}");
                }
            }
            Err(err) => {
                tracing::warn!("Failed to register file associations: {err}");
                self.feedback = Some(s.assoc_feedback_failed.into());
            }
        }
        self.integration_status = crate::file_assoc::query_integration_status();
        cx.notify();
    }

    fn unregister_assoc(&mut self, cx: &mut Context<Self>) {
        let s = strings(self.config.locale);
        match crate::file_assoc::unregister_file_associations() {
            Ok(()) => self.feedback = Some(s.assoc_feedback_unregistered.into()),
            Err(err) => {
                tracing::warn!("Failed to remove file associations: {err}");
                self.feedback = Some(s.assoc_feedback_failed.into());
            }
        }
        self.integration_status = crate::file_assoc::query_integration_status();
        cx.notify();
    }

    fn set_context_menu(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let s = strings(self.config.locale);
        let result = match std::env::current_exe() {
            Ok(exe) => crate::file_assoc::set_context_menu_enabled(
                enabled,
                &exe,
                s.assoc_context_menu_label,
            ),
            Err(err) => Err(err.into()),
        };
        match result {
            Ok(()) => {
                self.feedback = Some(
                    if enabled {
                        s.assoc_feedback_ctx_enabled
                    } else {
                        s.assoc_feedback_ctx_disabled
                    }
                    .into(),
                );
            }
            Err(err) => {
                tracing::warn!("Failed to toggle Explorer context menu: {err}");
                self.feedback = Some(s.assoc_feedback_failed.into());
            }
        }
        self.integration_status = crate::file_assoc::query_integration_status();
        cx.notify();
    }

    fn emit_change(&mut self, cx: &mut Context<Self>) {
        self.config.sanitize();
        self.feedback = None;
        self.confirm_reset = false;
        cx.emit(SettingsEvent::ConfigChanged(Box::new(self.config.clone())));
        cx.notify();
    }

    fn section_meta(section: SettingsSection, s: &Strings) -> (&'static str, &'static str) {
        match section {
            SettingsSection::General => (s.settings_sec_general, s.settings_sec_general_desc),
            SettingsSection::Appearance => {
                (s.settings_sec_appearance, s.settings_sec_appearance_desc)
            }
            SettingsSection::Reading => (s.settings_sec_reading, s.settings_sec_reading_desc),
            SettingsSection::Markdown => (s.settings_sec_markdown, s.settings_sec_markdown_desc),
            SettingsSection::ShortcutsData => (s.settings_sec_data, s.settings_sec_data_desc),
            SettingsSection::About => (s.settings_sec_about, s.settings_sec_about_desc),
        }
    }

    fn render_nav_item(
        &self,
        ix: usize,
        sec: SettingsSection,
        icon: LucideIcon,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let colors = cx.theme().colors;
        let is_dark = cx.theme().is_dark();
        let active = self.section == sec;
        let active_bg = if is_dark {
            colors.list_active
        } else {
            colors.background
        };
        div()
            .id(("settings-nav", ix))
            .relative()
            .px_2p5()
            .py_2()
            .rounded_lg()
            .cursor_pointer()
            .border_1()
            .border_color(if active {
                colors.border.opacity(0.85)
            } else {
                gpui::transparent_black()
            })
            .bg(if active {
                active_bg
            } else {
                gpui::transparent_black()
            })
            .when(!active, |d| d.hover(|st| st.bg(colors.list_hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.section = sec;
                this.feedback = None;
                this.confirm_reset = false;
                cx.notify();
            }))
            .flex()
            .items_center()
            .gap_2p5()
            .when(active, |d| {
                d.child(
                    div()
                        .w(px(3.0))
                        .h(px(14.0))
                        .rounded_full()
                        .bg(colors.primary),
                )
            })
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(if active {
                        colors.primary
                    } else {
                        colors.muted_foreground
                    })
                    .child(gpui_component::Icon::new(icon).small()),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(if active {
                        gpui::FontWeight::SEMIBOLD
                    } else {
                        gpui::FontWeight::NORMAL
                    })
                    .text_color(if active {
                        colors.foreground
                    } else {
                        colors.sidebar_foreground
                    })
                    .child(label),
            )
    }
}

impl Render for SettingsModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible {
            return div().into_any_element();
        }

        let s = strings(self.config.locale);
        let colors = cx.theme().colors;

        let primary_nav = [
            (
                SettingsSection::General,
                LucideIcon::SlidersHorizontal,
                s.settings_sec_general,
            ),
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
        ];

        let (section_title, section_desc) = Self::section_meta(self.section, s);
        let content: AnyElement = match self.section {
            SettingsSection::General => self.render_general(s, cx),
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
            .bg(gpui::black().opacity(0.48))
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
                    .h(px(620.0))
                    .max_w(relative(0.94))
                    .max_h(relative(0.92))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.background)
                    .shadow_xl()
                    .overflow_hidden()
                    .flex()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    // Left integrated navigation rail
                    .child(
                        div()
                            .w(px(210.0))
                            .flex_shrink_0()
                            .h_full()
                            .rounded_tl(px(11.0))
                            .rounded_bl(px(11.0))
                            .bg(colors.sidebar)
                            .border_r_1()
                            .border_color(colors.border)
                            .px_3()
                            .py_4()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .px_2()
                                    .pb_3p5()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(div().text_color(colors.primary).child(
                                        gpui_component::Icon::new(LucideIcon::Settings).small(),
                                    ))
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(colors.foreground)
                                            .child(s.settings_title),
                                    ),
                            )
                            .child(
                                div().flex().flex_col().gap_1().children(
                                    primary_nav.into_iter().enumerate().map(
                                        |(ix, (sec, ic, lbl))| {
                                            self.render_nav_item(ix, sec, ic, lbl, cx)
                                        },
                                    ),
                                ),
                            )
                            .child(
                                div()
                                    .my_2p5()
                                    .mx_2()
                                    .h(px(1.0))
                                    .bg(colors.border.opacity(0.65)),
                            )
                            .child(self.render_nav_item(
                                10,
                                SettingsSection::About,
                                LucideIcon::Info,
                                s.settings_sec_about,
                                cx,
                            ))
                            .child(
                                div()
                                    .mt_auto()
                                    .pt_3()
                                    .px_2()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .when_some(self.feedback.clone(), |d, msg| {
                                        d.child(
                                            div()
                                                .px_2p5()
                                                .py_1p5()
                                                .rounded_md()
                                                .bg(colors.primary.opacity(0.14))
                                                .border_1()
                                                .border_color(colors.primary.opacity(0.35))
                                                .flex()
                                                .items_center()
                                                .gap_1p5()
                                                .text_size(px(11.5))
                                                .text_color(colors.primary)
                                                .child(
                                                    gpui_component::Icon::new(LucideIcon::Check)
                                                        .xsmall(),
                                                )
                                                .child(div().truncate().child(msg)),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .text_size(px(11.0))
                                            .text_color(colors.muted_foreground.opacity(0.75))
                                            .child(format!("Gmtext v{}", env!("CARGO_PKG_VERSION")))
                                            .child("Ctrl+,"),
                                    ),
                            ),
                    )
                    // Right main settings canvas
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .rounded_tr(px(11.0))
                            .rounded_br(px(11.0))
                            .bg(colors.background)
                            .flex()
                            .flex_col()
                            // Clean section header
                            .child(
                                div()
                                    .px_7()
                                    .pt_5()
                                    .pb_4()
                                    .border_b_1()
                                    .border_color(colors.border.opacity(0.55))
                                    .flex()
                                    .items_start()
                                    .justify_between()
                                    .gap_4()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_size(px(17.0))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(colors.foreground)
                                                    .child(section_title),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(colors.muted_foreground)
                                                    .child(section_desc),
                                            ),
                                    )
                                    .child(
                                        Button::new("settings-close-x")
                                            .small()
                                            .ghost()
                                            .icon(LucideIcon::Close)
                                            .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                                    ),
                            )
                            // Scrollable section body
                            .child(
                                div()
                                    .id("settings-form-scroll")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .px_7()
                                    .py_5()
                                    .child(content),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl SettingsModal {
    fn render_general(&self, s: &Strings, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let is_dark = cx.theme().is_dark();

        let lang_control = segmented_track(
            &colors,
            Locale::all().iter().enumerate().map(|(ix, &loc)| {
                let active = self.config.locale == loc;
                segment_item(
                    ("seg-locale", ix),
                    loc.display_name(),
                    None,
                    active,
                    is_dark,
                    &colors,
                    cx.listener(move |this, _, _, cx| {
                        this.config.locale = loc;
                        this.emit_change(cx);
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
                        self.config.restore_session,
                        &colors,
                        cx.listener(|this, checked: &bool, _, cx| {
                            this.config.restore_session = *checked;
                            this.emit_change(cx);
                        }),
                    ),
                    card_switch_row(
                        "set-close-to-tray",
                        s.settings_close_to_tray,
                        s.settings_close_to_tray_desc,
                        self.config.close_to_tray,
                        &colors,
                        cx.listener(|this, checked: &bool, _, cx| {
                            this.config.close_to_tray = *checked;
                            this.emit_change(cx);
                        }),
                    ),
                ],
            ));

        if self.integration_status.supported {
            content = content.child(self.render_system_integration(s, &colors, cx));
        }

        content.into_any_element()
    }

    fn render_system_integration(
        &self,
        s: &Strings,
        colors: &gpui_component::ThemeColor,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let status = &self.integration_status;
        let is_dark = cx.theme().is_dark();
        let (status_text, status_color) = if status.registered {
            (s.assoc_status_registered, colors.success)
        } else {
            (s.assoc_status_unregistered, colors.muted_foreground)
        };

        let warnings = div()
            .flex()
            .flex_col()
            .gap_1p5()
            .when(status.path_mismatch, |d| {
                d.child(assoc_warning(s.assoc_path_mismatch_warn, colors))
            })
            .when(status.is_debug_build_path, |d| {
                d.child(assoc_warning(s.assoc_debug_path_notice, colors))
            });
        let has_warnings = status.path_mismatch || status.is_debug_build_path;

        let header = div()
            .px_4()
            .pt_3p5()
            .pb_1()
            .flex()
            .flex_col()
            .gap_0p5()
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(colors.foreground)
                    .child(s.settings_file_assoc),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(colors.muted_foreground)
                    .child(s.settings_file_assoc_desc),
            )
            .when(has_warnings, |d| d.child(div().pt_2().child(warnings)));

        let groups: [(&str, &[&str]); 2] = [
            (s.assoc_group_text, &[".txt", ".log", ".md"]),
            (s.assoc_group_configs, &[".json", ".toml", ".yaml"]),
        ];
        let mut list = div().flex().flex_col().pt_1p5();
        let mut row_ix = 0usize;
        let mut rendered_groups = 0usize;
        for (group_label, exts) in groups {
            let group_rows = status
                .extensions
                .iter()
                .filter(|ext| exts.contains(&ext.ext))
                .collect::<Vec<_>>();
            if group_rows.is_empty() {
                continue;
            }
            if rendered_groups > 0 {
                list = list.child(
                    div()
                        .h(px(1.0))
                        .mx_4()
                        .my_1p5()
                        .bg(colors.border.opacity(0.45)),
                );
            }
            rendered_groups += 1;
            list = list.child(
                div()
                    .px_4()
                    .pt_1p5()
                    .pb_1()
                    .text_size(px(11.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(colors.muted_foreground.opacity(0.85))
                    .child(group_label),
            );
            for ext in group_rows {
                list = list.child(Self::render_assoc_row(row_ix, ext, s, colors, is_dark, cx));
                row_ix += 1;
            }
        }

        let footer = div()
            .px_4()
            .py_2p5()
            .border_t_1()
            .border_color(colors.border.opacity(0.55))
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(status_color))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(status_color)
                            .child(status_text),
                    ),
            )
            .child(div().flex_1())
            .when(status.path_mismatch, |d| {
                d.child(
                    Button::new("assoc-update-path")
                        .small()
                        .outline()
                        .icon(LucideIcon::RefreshCw)
                        .label(s.assoc_update_path)
                        .on_click(cx.listener(|this, _, _, cx| this.register_assoc(false, cx))),
                )
            })
            .when(status.registered, |d| {
                d.child(
                    Button::new("assoc-unregister")
                        .small()
                        .outline()
                        .icon(LucideIcon::Trash)
                        .label(s.assoc_unregister)
                        .on_click(cx.listener(|this, _, _, cx| this.unregister_assoc(cx))),
                )
            })
            .child(
                Button::new("assoc-refresh")
                    .small()
                    .ghost()
                    .icon(LucideIcon::RefreshCw)
                    .tooltip(s.assoc_refresh)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.feedback = None;
                        this.integration_status = crate::file_assoc::query_integration_status();
                        cx.notify();
                    })),
            );

        settings_card(
            Some(s.settings_grp_system_integration),
            colors,
            vec![
                div()
                    .flex()
                    .flex_col()
                    .child(header)
                    .child(list)
                    .child(footer)
                    .into_any_element(),
                card_switch_row(
                    "assoc-context-menu",
                    s.settings_context_menu,
                    s.settings_context_menu_desc,
                    status.context_menu_enabled,
                    colors,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.set_context_menu(*checked, cx);
                    }),
                ),
            ],
        )
        .into_any_element()
    }

    fn render_assoc_row(
        ix: usize,
        ext: &crate::file_assoc::ExtensionStatus,
        s: &Strings,
        colors: &gpui_component::ThemeColor,
        is_dark: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let icon_path = format!("file{}", ext.ext);
        let (icon, accent) =
            crate::ui::file_icons::file_icon_and_color(Path::new(&icon_path), is_dark);
        let subtitle = if ext.is_default {
            ext.ext.to_string()
        } else if let Some(handler) = ext.current_handler.as_deref() {
            format!("{} · {} {}", ext.ext, s.assoc_status_other, handler)
        } else {
            ext.ext.to_string()
        };
        let is_default = ext.is_default;

        div()
            .px_4()
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .w(px(34.0))
                    .h(px(34.0))
                    .flex_shrink_0()
                    .rounded_lg()
                    .bg(accent.opacity(0.14))
                    .text_color(accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(gpui_component::Icon::new(icon).small()),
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
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(colors.foreground)
                            .child(assoc_type_label(ext.ext, s)),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(colors.muted_foreground)
                            .truncate()
                            .child(subtitle),
                    ),
            )
            .child(if is_default {
                Button::new(("assoc-default-state", ix))
                    .small()
                    .disabled(true)
                    .label(s.assoc_status_default)
                    .into_any_element()
            } else {
                Button::new(("assoc-set-default", ix))
                    .small()
                    .label(s.assoc_set_default)
                    .tooltip(s.assoc_open_default_apps)
                    .on_click(cx.listener(|this, _, _, cx| this.register_assoc(true, cx)))
                    .into_any_element()
            })
            .into_any_element()
    }

    fn render_appearance(&self, s: &Strings, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let is_dark = cx.theme().is_dark();

        let themes = [
            (ThemePreference::Dark, s.theme_dark, LucideIcon::Moon),
            (ThemePreference::Light, s.theme_light, LucideIcon::Sun),
            (
                ThemePreference::System,
                s.theme_system,
                LucideIcon::SlidersHorizontal,
            ),
        ];

        struct SchemePreview {
            scheme: ColorScheme,
            label: &'static str,
            bg: gpui::Hsla,
            sidebar: gpui::Hsla,
            bar: gpui::Hsla,
            border: gpui::Hsla,
            accent: gpui::Hsla,
            line_a: gpui::Hsla,
            line_b: gpui::Hsla,
        }

        let previews = if is_dark {
            [
                SchemePreview {
                    scheme: ColorScheme::Charcoal,
                    label: s.scheme_charcoal,
                    bg: gpui::rgb(0x181a1f).into(),
                    sidebar: gpui::rgb(0x13151a).into(),
                    bar: gpui::rgb(0x121419).into(),
                    border: gpui::rgb(0x2c313d).into(),
                    accent: gpui::rgb(0x6c9ef8).into(),
                    line_a: gpui::rgb(0x8f96a6).into(),
                    line_b: gpui::rgb(0x525a6a).into(),
                },
                SchemePreview {
                    scheme: ColorScheme::Midnight,
                    label: s.scheme_midnight,
                    bg: gpui::rgb(0x131722).into(),
                    sidebar: gpui::rgb(0x0e121b).into(),
                    bar: gpui::rgb(0x0d1018).into(),
                    border: gpui::rgb(0x28324a).into(),
                    accent: gpui::rgb(0x7c8cf8).into(),
                    line_a: gpui::rgb(0x8794b0).into(),
                    line_b: gpui::rgb(0x4c5875).into(),
                },
                SchemePreview {
                    scheme: ColorScheme::Paper,
                    label: s.scheme_paper,
                    bg: gpui::rgb(0x1c1a18).into(),
                    sidebar: gpui::rgb(0x161412).into(),
                    bar: gpui::rgb(0x151311).into(),
                    border: gpui::rgb(0x36302a).into(),
                    accent: gpui::rgb(0xd99b52).into(),
                    line_a: gpui::rgb(0xa4998c).into(),
                    line_b: gpui::rgb(0x5d544a).into(),
                },
            ]
        } else {
            [
                SchemePreview {
                    scheme: ColorScheme::Charcoal,
                    label: s.scheme_charcoal,
                    bg: gpui::rgb(0xffffff).into(),
                    sidebar: gpui::rgb(0xf5f6f8).into(),
                    bar: gpui::rgb(0xf0f2f5).into(),
                    border: gpui::rgb(0xdfe3ea).into(),
                    accent: gpui::rgb(0x2563eb).into(),
                    line_a: gpui::rgb(0x616977).into(),
                    line_b: gpui::rgb(0xcbd5e1).into(),
                },
                SchemePreview {
                    scheme: ColorScheme::Midnight,
                    label: s.scheme_midnight,
                    bg: gpui::rgb(0xf8fafc).into(),
                    sidebar: gpui::rgb(0xf1f5f9).into(),
                    bar: gpui::rgb(0xedf2f7).into(),
                    border: gpui::rgb(0xdbe3ee).into(),
                    accent: gpui::rgb(0x4f46e5).into(),
                    line_a: gpui::rgb(0x64748b).into(),
                    line_b: gpui::rgb(0xcbd5e1).into(),
                },
                SchemePreview {
                    scheme: ColorScheme::Paper,
                    label: s.scheme_paper,
                    bg: gpui::rgb(0xfaf7f0).into(),
                    sidebar: gpui::rgb(0xf2ede2).into(),
                    bar: gpui::rgb(0xece6d9).into(),
                    border: gpui::rgb(0xdcd3c0).into(),
                    accent: gpui::rgb(0xb45309).into(),
                    line_a: gpui::rgb(0x73685a).into(),
                    line_b: gpui::rgb(0xd6ccb8).into(),
                },
            ]
        };

        let theme_control = segmented_track(
            &colors,
            themes.into_iter().enumerate().map(|(ix, (pref, lbl, ic))| {
                let active = self.config.theme_mode == pref;
                segment_item(
                    ("seg-theme", ix),
                    lbl,
                    Some(ic),
                    active,
                    is_dark,
                    &colors,
                    cx.listener(move |this, _, _, cx| {
                        this.config.theme_mode = pref;
                        this.emit_change(cx);
                    }),
                )
            }),
        );

        let scheme_cards = div()
            .flex()
            .gap_3()
            .children(previews.into_iter().enumerate().map(|(ix, pv)| {
                let active = self.config.color_scheme == pv.scheme;
                let scheme = pv.scheme;
                div()
                    .id(("set-scheme", ix))
                    .flex_1()
                    .min_w_0()
                    .p_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .border_1()
                    .border_color(if active {
                        colors.primary
                    } else {
                        colors.border.opacity(0.8)
                    })
                    .bg(if active {
                        colors.primary.opacity(0.08)
                    } else {
                        colors.muted.opacity(0.32)
                    })
                    .hover(|st| st.border_color(colors.primary.opacity(0.65)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.config.color_scheme = scheme;
                        this.emit_change(cx);
                    }))
                    .flex()
                    .flex_col()
                    .gap_2()
                    // Miniature editor window preview
                    .child(
                        div()
                            .h(px(58.0))
                            .w_full()
                            .rounded(px(6.0))
                            .overflow_hidden()
                            .border_1()
                            .border_color(pv.border)
                            .bg(pv.bg)
                            .flex()
                            .flex_col()
                            // Mini header
                            .child(
                                div()
                                    .h(px(12.0))
                                    .px_1p5()
                                    .rounded_tl(px(5.0))
                                    .rounded_tr(px(5.0))
                                    .bg(pv.bar)
                                    .border_b_1()
                                    .border_color(pv.border)
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(div().w(px(4.0)).h(px(4.0)).rounded_full().bg(pv.accent))
                                    .child(
                                        div().w(px(14.0)).h(px(3.0)).rounded_full().bg(pv.line_b),
                                    ),
                            )
                            // Mini body: sidebar + code lines
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .child(
                                        div()
                                            .w(px(28.0))
                                            .h_full()
                                            .rounded_bl(px(5.0))
                                            .bg(pv.sidebar)
                                            .border_r_1()
                                            .border_color(pv.border)
                                            .p_1()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .h(px(2.5))
                                                    .rounded_full()
                                                    .bg(pv.line_a.opacity(0.5)),
                                            )
                                            .child(
                                                div()
                                                    .h(px(2.5))
                                                    .w(px(14.0))
                                                    .rounded_full()
                                                    .bg(pv.line_b),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .p_1p5()
                                            .flex()
                                            .flex_col()
                                            .justify_center()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .h(px(3.0))
                                                    .w(px(52.0))
                                                    .rounded_full()
                                                    .bg(pv.accent),
                                            )
                                            .child(
                                                div()
                                                    .h(px(3.0))
                                                    .w(px(76.0))
                                                    .rounded_full()
                                                    .bg(pv.line_a.opacity(0.65)),
                                            )
                                            .child(
                                                div()
                                                    .h(px(3.0))
                                                    .w(px(42.0))
                                                    .rounded_full()
                                                    .bg(pv.line_b),
                                            ),
                                    ),
                            ),
                    )
                    // Palette label + active indicator
                    .child(
                        div()
                            .px_0p5()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(if active {
                                        gpui::FontWeight::SEMIBOLD
                                    } else {
                                        gpui::FontWeight::MEDIUM
                                    })
                                    .text_color(if active {
                                        colors.primary
                                    } else {
                                        colors.foreground
                                    })
                                    .child(pv.label),
                            )
                            .when(active, |d| {
                                d.child(
                                    div()
                                        .w(px(16.0))
                                        .h(px(16.0))
                                        .rounded_full()
                                        .bg(colors.primary)
                                        .text_color(colors.primary_foreground)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            gpui_component::Icon::new(LucideIcon::Check).xsmall(),
                                        ),
                                )
                            }),
                    )
            }));

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(settings_card(
                None,
                &colors,
                vec![
                    card_inline_row(
                        s.settings_theme_mode,
                        s.settings_theme_mode_desc,
                        &colors,
                        theme_control,
                    ),
                    card_stacked_row(
                        s.settings_color_scheme,
                        s.settings_color_scheme_desc,
                        &colors,
                        scheme_cards,
                    ),
                ],
            ))
            .into_any_element()
    }

    fn render_reading(&self, s: &Strings, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let is_dark = cx.theme().is_dark();

        let line_heights = [
            (1.35f32, s.settings_lh_compact),
            (1.55f32, s.settings_lh_comfortable),
            (1.80f32, s.settings_lh_relaxed),
        ];

        let preview_font: SharedString = self
            .config
            .mono_font_family
            .as_deref()
            .map(|f| SharedString::from(f.to_string()))
            .unwrap_or_else(|| cx.theme().mono_font_family.clone());
        let preview_fs = self.config.font_size;
        let preview_lh = px((preview_fs * self.config.line_height).round().max(18.0));

        let sample_lines = [
            ("1", "fn open_mmap(path: &Path) -> Result<Document> {"),
            ("2", "    // 秒开 GB 级大文件 · Zero-copy UTF-8 & CJK"),
            ("3", "    Document::open_fast(path)"),
        ];

        let specimen_card = div()
            .rounded(px(12.0))
            .border_1()
            .border_color(colors.border.opacity(0.8))
            .bg(colors.popover)
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_3p5()
                    .py_2()
                    .rounded_tl(px(11.0))
                    .rounded_tr(px(11.0))
                    .border_b_1()
                    .border_color(colors.border.opacity(0.45))
                    .bg(colors.muted.opacity(0.35))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(colors.muted_foreground)
                            .child(s.settings_live_preview),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_color(colors.muted_foreground)
                            .child(format!(
                                "{} · {} px · {:.2}×",
                                self.config
                                    .mono_font_family
                                    .as_deref()
                                    .unwrap_or(s.settings_font_system_default),
                                preview_fs.round() as i32,
                                self.config.line_height
                            )),
                    ),
            )
            .child(
                div()
                    .px_3p5()
                    .py_2p5()
                    .rounded_bl(px(11.0))
                    .rounded_br(px(11.0))
                    .bg(colors.background)
                    .font_family(preview_font)
                    .text_size(px(preview_fs))
                    .line_height(preview_lh)
                    .flex()
                    .flex_col()
                    .children(sample_lines.into_iter().map(|(num, code)| {
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .when(self.config.show_line_numbers, |d| {
                                d.child(
                                    div()
                                        .w(px(22.0))
                                        .text_right()
                                        .text_size(px((preview_fs * 0.85).max(10.5)))
                                        .text_color(colors.muted_foreground.opacity(0.65))
                                        .child(num),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(colors.foreground)
                                    .child(code),
                            )
                    })),
            );

        let font_size_stepper = div()
            .flex()
            .items_center()
            .gap_1p5()
            .when(
                (self.config.font_size - DEFAULT_FONT_SIZE).abs() > 0.1,
                |d| {
                    d.child(
                        Button::new("set-fs-reset")
                            .xsmall()
                            .ghost()
                            .icon(LucideIcon::RotateCcw)
                            .tooltip(s.zoom_reset)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.font_size = DEFAULT_FONT_SIZE;
                                this.emit_change(cx);
                            })),
                    )
                },
            )
            .child(
                div()
                    .p(px(2.0))
                    .rounded_lg()
                    .bg(colors.muted.opacity(0.72))
                    .border_1()
                    .border_color(colors.border.opacity(0.65))
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("set-fs-dec")
                            .xsmall()
                            .ghost()
                            .icon(LucideIcon::Minus)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.font_size =
                                    (this.config.font_size - 1.0).max(MIN_FONT_SIZE);
                                this.emit_change(cx);
                            })),
                    )
                    .child(
                        div()
                            .min_w(px(52.0))
                            .text_center()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_color(colors.foreground)
                            .child(format!("{} px", self.config.font_size.round() as i32)),
                    )
                    .child(
                        Button::new("set-fs-inc")
                            .xsmall()
                            .ghost()
                            .icon(LucideIcon::Plus)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.font_size =
                                    (this.config.font_size + 1.0).min(MAX_FONT_SIZE);
                                this.emit_change(cx);
                            })),
                    ),
            );

        let lh_control = segmented_track(
            &colors,
            line_heights.into_iter().enumerate().map(|(ix, (lh, lbl))| {
                let active = (self.config.line_height - lh).abs() < 0.05;
                segment_item(
                    ("seg-lh", ix),
                    lbl,
                    None,
                    active,
                    is_dark,
                    &colors,
                    cx.listener(move |this, _, _, cx| {
                        this.config.line_height = lh;
                        this.emit_change(cx);
                    }),
                )
            }),
        );

        let presets: &[(&str, Option<&str>)] = &[
            (s.settings_font_system_default, None),
            ("Consolas", Some("Consolas")),
            ("Cascadia Code", Some("Cascadia Code")),
            ("JetBrains Mono", Some("JetBrains Mono")),
            ("Fira Code", Some("Fira Code")),
            ("Sarasa Mono SC", Some("Sarasa Mono SC")),
        ];
        let font_chips = div().flex().flex_wrap().items_center().gap_2().children(
            presets.iter().enumerate().map(|(ix, &(label, val))| {
                let active = self.config.mono_font_family.as_deref() == val;
                let val_owned = val.map(ToOwned::to_owned);
                div()
                    .id(("chip-mono-font", ix))
                    .px_3()
                    .py_1p5()
                    .rounded_lg()
                    .cursor_pointer()
                    .border_1()
                    .border_color(if active {
                        colors.primary
                    } else {
                        colors.border.opacity(0.75)
                    })
                    .bg(if active {
                        colors.primary.opacity(0.13)
                    } else {
                        colors.muted.opacity(0.4)
                    })
                    .when(!active, |d| d.hover(|st| st.bg(colors.list_hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.config.mono_font_family = val_owned.clone();
                        this.emit_change(cx);
                    }))
                    .text_size(px(12.0))
                    .font_weight(if active {
                        gpui::FontWeight::SEMIBOLD
                    } else {
                        gpui::FontWeight::NORMAL
                    })
                    .text_color(if active {
                        colors.primary
                    } else {
                        colors.foreground
                    })
                    .child(label.to_string())
            }),
        );

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(specimen_card)
            .child(settings_card(
                Some(s.settings_grp_typography),
                &colors,
                vec![
                    card_inline_row(
                        s.settings_font_size,
                        s.settings_font_size_desc,
                        &colors,
                        font_size_stepper,
                    ),
                    card_inline_row(
                        s.settings_line_height,
                        s.settings_line_height_desc,
                        &colors,
                        lh_control,
                    ),
                    card_stacked_row(
                        s.settings_mono_font,
                        s.settings_mono_font_desc,
                        &colors,
                        font_chips,
                    ),
                ],
            ))
            .child(settings_card(
                Some(s.settings_grp_view_display),
                &colors,
                vec![
                    card_switch_row(
                        "set-word-wrap",
                        s.settings_word_wrap,
                        s.settings_word_wrap_desc,
                        self.config.word_wrap,
                        &colors,
                        cx.listener(|this, checked: &bool, _, cx| {
                            this.config.word_wrap = *checked;
                            this.emit_change(cx);
                        }),
                    ),
                    card_switch_row(
                        "set-line-numbers",
                        s.settings_line_numbers,
                        s.settings_line_numbers_desc,
                        self.config.show_line_numbers,
                        &colors,
                        cx.listener(|this, checked: &bool, _, cx| {
                            this.config.show_line_numbers = *checked;
                            this.emit_change(cx);
                        }),
                    ),
                ],
            ))
            .into_any_element()
    }

    fn render_markdown(&self, s: &Strings, cx: &mut Context<Self>) -> AnyElement {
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
                let active = self.config.default_md_mode == m;
                segment_item(
                    ("seg-md-mode", ix),
                    lbl,
                    None,
                    active,
                    is_dark,
                    &colors,
                    cx.listener(move |this, _, _, cx| {
                        this.config.default_md_mode = m;
                        this.emit_change(cx);
                    }),
                )
            }),
        );

        let width_control = segmented_track(
            &colors,
            widths.into_iter().enumerate().map(|(ix, (w, lbl))| {
                let active = self.config.md_max_width == w;
                segment_item(
                    ("seg-md-width", ix),
                    lbl,
                    None,
                    active,
                    is_dark,
                    &colors,
                    cx.listener(move |this, _, _, cx| {
                        this.config.md_max_width = w;
                        this.emit_change(cx);
                    }),
                )
            }),
        );

        let threshold_control = segmented_track(
            &colors,
            thresholds.into_iter().enumerate().map(|(ix, mb)| {
                let active = self.config.md_huge_threshold_mb == mb;
                segment_item(
                    ("seg-md-thresh", ix),
                    format!("{mb} MB"),
                    None,
                    active,
                    is_dark,
                    &colors,
                    cx.listener(move |this, _, _, cx| {
                        this.config.md_huge_threshold_mb = mb;
                        this.emit_change(cx);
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
                        self.config.load_remote_images,
                        &colors,
                        cx.listener(|this, checked: &bool, _, cx| {
                            this.config.load_remote_images = *checked;
                            this.emit_change(cx);
                        }),
                    ),
                    card_switch_row(
                        "set-sync-scroll",
                        s.settings_sync_scroll,
                        s.settings_sync_scroll_desc,
                        self.config.sync_scroll,
                        &colors,
                        cx.listener(|this, checked: &bool, _, cx| {
                            this.config.sync_scroll = *checked;
                            this.emit_change(cx);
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
        let mid = shortcuts.len().div_ceil(2);
        let (left_col, right_col) = shortcuts.split_at(mid);
        let mono_font = cx.theme().mono_font_family.clone();

        let render_col = |items: &[(&'static str, &'static str)]| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .children(items.iter().enumerate().map(|(ix, &(keys, desc))| {
                    div()
                        .when(ix > 0, |d| {
                            d.border_t_1().border_color(colors.border.opacity(0.4))
                        })
                        .py_2()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .text_size(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(colors.muted_foreground)
                                .child(desc),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_2()
                                .py_0p5()
                                .rounded_md()
                                .bg(colors.muted.opacity(0.75))
                                .border_1()
                                .border_color(colors.border.opacity(0.75))
                                .font_family(mono_font.clone())
                                .text_size(px(10.5))
                                .text_color(colors.foreground)
                                .child(keys),
                        )
                }))
        };

        let shortcuts_card = settings_card(
            Some(s.shortcuts_title),
            &colors,
            vec![
                div()
                    .px_4()
                    .py_2()
                    .flex()
                    .gap_6()
                    .child(render_col(left_col))
                    .child(div().w(px(1.0)).bg(colors.border.opacity(0.45)))
                    .child(render_col(right_col))
                    .into_any_element(),
            ],
        );

        let config_path_row = div()
            .px_4()
            .py_3p5()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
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
                            .py_1p5()
                            .rounded_lg()
                            .border_1()
                            .border_color(colors.border.opacity(0.75))
                            .bg(colors.muted.opacity(0.4))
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
                                this.feedback = Some(strings(this.config.locale).copied.into());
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
            .into_any_element();

        let data_actions_row = div()
            .px_4()
            .py_3()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                Button::new("set-clear-recent")
                    .small()
                    .outline()
                    .icon(LucideIcon::Trash)
                    .label(s.clear_recent)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.config.clear_recent_files();
                        this.feedback =
                            Some(strings(this.config.locale).settings_cleared_recent.into());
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
                        this.feedback =
                            Some(strings(this.config.locale).settings_reset_done.into());
                        cx.emit(SettingsEvent::ResetDefaults);
                        cx.notify();
                    })),
            )
            .into_any_element();

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(shortcuts_card)
            .child(settings_card(
                Some(s.settings_grp_config_data),
                &colors,
                vec![config_path_row, data_actions_row],
            ))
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
            // Brand Card
            .child(
                div()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(colors.border.opacity(0.8))
                    .bg(colors.popover)
                    .flex()
                    .items_center()
                    .gap_3p5()
                    .child(
                        img("brand/gmtext.png")
                            .w(px(40.0))
                            .h(px(40.0))
                            .object_fit(gpui::ObjectFit::Contain)
                            .rounded_lg()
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
                                            .text_size(px(15.0))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(colors.foreground)
                                            .child(s.app_name),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(colors.primary.opacity(0.12))
                                            .text_size(px(11.0))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(colors.primary)
                                            .child(version),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(colors.muted_foreground)
                                    .truncate()
                                    .child(s.welcome_subtitle),
                            ),
                    ),
            )
            // Support Info Card
            .child(
                div()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(colors.border.opacity(0.8))
                    .bg(colors.popover)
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
                                            strings(this.config.locale).about_support_copied.into(),
                                        );
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div().w_full().flex().gap_2().children(
                            info_tiles
                                .into_iter()
                                .enumerate()
                                .map(|(ix, (label, val))| {
                                    div()
                                        .flex_1()
                                        .min_w(px(if ix == 2 { 210.0 } else { 0.0 }))
                                        .px_2p5()
                                        .py_2()
                                        .rounded_lg()
                                        .border_1()
                                        .border_color(colors.border.opacity(0.6))
                                        .bg(colors.muted.opacity(0.35))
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
                                }),
                        ),
                    ),
            )
            // GitHub Repository Card
            .child(
                div()
                    .id("about-github-card")
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(colors.border.opacity(0.8))
                    .bg(colors.popover)
                    .cursor_pointer()
                    .hover(|st| st.border_color(colors.primary.opacity(0.6)))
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
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded_lg()
                                    .bg(colors.muted.opacity(0.7))
                                    .border_1()
                                    .border_color(colors.border.opacity(0.75))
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

fn settings_card(
    group_title: Option<&'static str>,
    colors: &gpui_component::ThemeColor,
    rows: Vec<AnyElement>,
) -> gpui::Div {
    let mut card = div()
        .rounded_xl()
        .border_1()
        .border_color(colors.border.opacity(0.8))
        .bg(colors.popover)
        .overflow_hidden()
        .flex()
        .flex_col();

    for (ix, row) in rows.into_iter().enumerate() {
        if ix > 0 {
            card = card.child(div().h(px(1.0)).mx_4().bg(colors.border.opacity(0.45)));
        }
        card = card.child(row);
    }

    div()
        .flex()
        .flex_col()
        .gap_2()
        .when_some(group_title, |d, title| {
            d.child(
                div()
                    .px_1()
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(colors.muted_foreground)
                    .child(title),
            )
        })
        .child(card)
}

fn card_inline_row(
    title: &'static str,
    desc: &'static str,
    colors: &gpui_component::ThemeColor,
    right_control: impl IntoElement,
) -> AnyElement {
    div()
        .px_4()
        .py_3p5()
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
                        .text_size(px(11.5))
                        .text_color(colors.muted_foreground)
                        .child(desc),
                ),
        )
        .child(div().flex_shrink_0().child(right_control))
        .into_any_element()
}

fn card_stacked_row(
    title: &'static str,
    desc: &'static str,
    colors: &gpui_component::ThemeColor,
    body: impl IntoElement,
) -> AnyElement {
    div()
        .px_4()
        .py_3p5()
        .flex()
        .flex_col()
        .gap_3()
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
                        .text_size(px(11.5))
                        .text_color(colors.muted_foreground)
                        .child(desc),
                ),
        )
        .child(body)
        .into_any_element()
}

fn card_switch_row(
    id: &'static str,
    title: &'static str,
    desc: &'static str,
    checked: bool,
    colors: &gpui_component::ThemeColor,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    card_inline_row(
        title,
        desc,
        colors,
        Switch::new(id).checked(checked).on_change(on_change),
    )
}

fn assoc_warning(text: &'static str, colors: &gpui_component::ThemeColor) -> AnyElement {
    div()
        .px_2p5()
        .py_1p5()
        .rounded_md()
        .border_1()
        .border_color(colors.warning.opacity(0.35))
        .bg(colors.warning.opacity(0.12))
        .flex()
        .items_center()
        .gap_1p5()
        .text_size(px(11.0))
        .text_color(colors.warning)
        .child(gpui_component::Icon::new(LucideIcon::TriangleAlert).xsmall())
        .child(text)
        .into_any_element()
}

fn assoc_type_label(ext: &'static str, s: &Strings) -> &'static str {
    match ext {
        ".txt" => s.assoc_type_plain_text,
        ".log" => s.assoc_type_log,
        ".md" => s.assoc_type_markdown,
        ".json" => s.assoc_type_json,
        ".toml" => s.assoc_type_toml,
        ".yaml" => s.assoc_type_yaml,
        other => other,
    }
}

fn segmented_track<I: IntoIterator<Item = gpui::Stateful<gpui::Div>>>(
    colors: &gpui_component::ThemeColor,
    items: I,
) -> gpui::Div {
    div()
        .p(px(3.0))
        .rounded_lg()
        .bg(colors.muted.opacity(0.72))
        .border_1()
        .border_color(colors.border.opacity(0.6))
        .flex()
        .items_center()
        .gap_0p5()
        .children(items)
}

fn segment_item(
    id: (&'static str, usize),
    label: impl Into<SharedString>,
    icon: Option<LucideIcon>,
    active: bool,
    is_dark: bool,
    colors: &gpui_component::ThemeColor,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let active_bg = if is_dark {
        colors.list_active
    } else {
        colors.background
    };
    div()
        .id(id)
        .px_2p5()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .border_1()
        .border_color(if active {
            colors.border.opacity(0.85)
        } else {
            gpui::transparent_black()
        })
        .bg(if active {
            active_bg
        } else {
            gpui::transparent_black()
        })
        .when(!active, |d| d.hover(|st| st.text_color(colors.foreground)))
        .on_click(on_click)
        .flex()
        .items_center()
        .gap_1p5()
        .text_size(px(12.0))
        .font_weight(if active {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(if active {
            colors.primary
        } else {
            colors.muted_foreground
        })
        .when_some(icon, |d, ic| {
            d.child(gpui_component::Icon::new(ic).xsmall())
        })
        .child(label.into())
}
