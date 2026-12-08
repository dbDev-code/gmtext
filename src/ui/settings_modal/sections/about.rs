//! About section: hero identity card, support environment, and repository link.

use gpui::{
    AnyElement, ClipboardItem, Context, InteractiveElement as _, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, StyledImage as _, div, img,
    prelude::FluentBuilder as _, px, relative,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Disableable as _;
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_kit_assets::IconName as LucideIcon;

use crate::i18n::{Strings, strings};
use crate::ui::styles::{active_style_spec, card_shadows};
use gmtext::updater::{ManualUpdateReason, UpdateUiState};

use super::super::SettingsModal;
use super::super::state::SettingsState;
use super::super::widgets::{card_switch_row, settings_card};

pub(super) fn render(
    state: &SettingsState,
    s: &Strings,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let spec = active_style_spec(cx);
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

    let tech_badges = ["Rust 2024", "GPUI", "MIT"];

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .p_4()
                .rounded(px(spec.card_radius))
                .border_1()
                .border_color(colors.primary.opacity(0.28))
                .bg(colors.popover)
                .when(spec.enable_shadow, |d| d.shadow(card_shadows(&spec)))
                .flex()
                .items_center()
                .justify_between()
                .gap_3p5()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_3p5()
                        .child(
                            img("brand/gmtext.png")
                                .w(px(44.0))
                                .h(px(44.0))
                                .object_fit(gpui::ObjectFit::Contain)
                                .rounded(px(spec.card_radius))
                                .flex_shrink_0(),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_size(px(15.5))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(colors.foreground)
                                                .child(s.app_name),
                                        )
                                        .child(
                                            div()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded(px(spec.badge_radius))
                                                .when(spec.wireframe_badges, |d| {
                                                    d.bg(gpui::transparent_black())
                                                        .border_1()
                                                        .border_color(colors.border)
                                                        .text_color(colors.foreground)
                                                })
                                                .when(
                                                    !spec.wireframe_badges
                                                        && spec.restrained_chrome_accent,
                                                    |d| {
                                                        d.bg(colors.muted)
                                                            .border_1()
                                                            .border_color(colors.border)
                                                            .text_color(colors.foreground)
                                                    },
                                                )
                                                .when(
                                                    !spec.wireframe_badges
                                                        && !spec.restrained_chrome_accent,
                                                    |d| {
                                                        d.bg(colors.primary.opacity(0.14))
                                                            .text_color(colors.primary)
                                                    },
                                                )
                                                .text_size(px(11.0))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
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
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .children(tech_badges.into_iter().map(|badge| {
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(spec.badge_radius))
                                .bg(colors.muted)
                                .border_1()
                                .border_color(colors.border)
                                .text_size(px(10.5))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(colors.muted_foreground)
                                .child(badge)
                        })),
                ),
        )
        .child(render_update_card(state, s, cx))
        .child(
            div()
                .p_4()
                .rounded(px(spec.card_radius))
                .border_1()
                .border_color(colors.border)
                .bg(colors.popover)
                .when(spec.enable_shadow, |d| d.shadow(card_shadows(&spec)))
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
                                .cursor_pointer()
                                .icon(LucideIcon::Copy)
                                .label(s.about_copy_support)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        support_payload.clone(),
                                    ));
                                    let copied =
                                        strings(this.state.config.locale).about_support_copied;
                                    this.show_feedback(copied, cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .gap_2()
                        .children(
                            info_tiles
                                .into_iter()
                                .enumerate()
                                .map(|(ix, (label, val))| {
                                    div()
                                        .flex_1()
                                        .min_w(px(if ix == 2 { 210.0 } else { 0.0 }))
                                        .px_2p5()
                                        .py_2()
                                        .rounded(px(spec.control_radius))
                                        .border_1()
                                        .border_color(colors.border)
                                        .bg(colors.muted)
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
        .child(
            div()
                .id("about-github-card")
                .p_4()
                .rounded(px(spec.card_radius))
                .border_1()
                .border_color(colors.border)
                .bg(colors.popover)
                .when(spec.enable_shadow, |d| d.shadow(card_shadows(&spec)))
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
                                .rounded(px(spec.control_radius))
                                .bg(colors.muted)
                                .border_1()
                                .border_color(colors.border)
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(colors.foreground)
                                .child(
                                    gpui_component::Icon::new(LucideIcon::Github).size(px(18.0)),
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

fn render_update_card(
    state: &SettingsState,
    s: &Strings,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    let colors = cx.theme().colors;
    let spec = active_style_spec(cx);

    let (status_line, is_error, is_accent): (String, bool, bool) = match &state.update_state {
        UpdateUiState::Idle => (s.about_update_desc.to_owned(), false, false),
        UpdateUiState::Checking => (s.about_checking_updates.to_owned(), false, true),
        UpdateUiState::UpToDate => (
            format!("{} (v{})", s.about_up_to_date, env!("CARGO_PKG_VERSION")),
            false,
            false,
        ),
        UpdateUiState::Available(info) => (
            format!("{}: {}", s.about_update_available, info.version),
            false,
            true,
        ),
        UpdateUiState::Downloading {
            downloaded, total, ..
        } => {
            let dl_mb = *downloaded as f64 / (1024.0 * 1024.0);
            let progress_text = match total {
                Some(tot) if *tot > 0 => {
                    let tot_mb = *tot as f64 / (1024.0 * 1024.0);
                    format!("{} ({dl_mb:.1} / {tot_mb:.1} MiB)", s.about_updating)
                }
                _ => format!("{} ({dl_mb:.1} MiB)", s.about_updating),
            };
            (progress_text, false, true)
        }
        UpdateUiState::ReadyToRestart { version, .. } => {
            (format!("{} ({version})", s.about_update_ready), false, true)
        }
        UpdateUiState::ManualRequired { reason, .. } => {
            let detail = match reason {
                ManualUpdateReason::DevBuild => s.about_update_reason_dev_build,
                ManualUpdateReason::UnsupportedPlatform => {
                    s.about_update_reason_unsupported_platform
                }
                ManualUpdateReason::MissingChecksum => s.about_update_reason_missing_checksum,
                ManualUpdateReason::ReadOnlyDir => s.about_update_reason_readonly_dir,
            };
            (
                format!("{} — {detail}", s.about_update_manual_hint),
                false,
                false,
            )
        }
        UpdateUiState::Failed(err) => (format!("{}: {err}", s.about_update_failed), true, false),
    };

    let controls: AnyElement = match &state.update_state {
        UpdateUiState::Checking => Button::new("about-check-updates")
            .small()
            .outline()
            .disabled(true)
            .icon(LucideIcon::RefreshCw)
            .label(s.about_checking_updates)
            .into_any_element(),
        UpdateUiState::Available(info) => {
            let release_url = info.release_url.clone();
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    Button::new("about-open-release")
                        .small()
                        .outline()
                        .cursor_pointer()
                        .icon(LucideIcon::ExternalLink)
                        .tooltip(s.about_open_release_page)
                        .on_click(move |_, _, _| {
                            let _ = open::that(&release_url);
                        }),
                )
                .child(
                    Button::new("about-start-update")
                        .small()
                        .primary()
                        .cursor_pointer()
                        .icon(LucideIcon::Download)
                        .label(s.about_update_now)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.start_update(cx);
                        })),
                )
                .into_any_element()
        }
        UpdateUiState::Downloading { .. } => Button::new("about-cancel-update")
            .small()
            .outline()
            .cursor_pointer()
            .icon(LucideIcon::Close)
            .label(s.about_cancel_update)
            .on_click(cx.listener(|this, _, _, cx| {
                this.cancel_update(cx);
            }))
            .into_any_element(),
        UpdateUiState::ReadyToRestart { .. } => Button::new("about-restart-update")
            .small()
            .primary()
            .cursor_pointer()
            .icon(LucideIcon::RefreshCw)
            .label(s.about_restart_now)
            .on_click(cx.listener(|this, _, _, cx| {
                this.restart_to_apply_update(cx);
            }))
            .into_any_element(),
        UpdateUiState::ManualRequired { info, .. } => {
            let release_url = info.release_url.clone();
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    Button::new("about-recheck-manual")
                        .small()
                        .outline()
                        .cursor_pointer()
                        .icon(LucideIcon::RefreshCw)
                        .tooltip(s.about_check_updates)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.check_for_updates(cx);
                        })),
                )
                .child(
                    Button::new("about-manual-release")
                        .small()
                        .primary()
                        .cursor_pointer()
                        .icon(LucideIcon::ExternalLink)
                        .label(s.about_open_release_page)
                        .on_click(move |_, _, _| {
                            let _ = open::that(&release_url);
                        }),
                )
                .into_any_element()
        }
        UpdateUiState::Idle | UpdateUiState::UpToDate | UpdateUiState::Failed(_) => {
            Button::new("about-check-updates")
                .small()
                .outline()
                .cursor_pointer()
                .icon(LucideIcon::RefreshCw)
                .label(s.about_check_updates)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.check_for_updates(cx);
                }))
                .into_any_element()
        }
    };

    let progress_ratio = match &state.update_state {
        UpdateUiState::Downloading {
            downloaded,
            total: Some(total),
            ..
        } if *total > 0 => Some((*downloaded as f32 / *total as f32).clamp(0.02, 1.0)),
        _ => None,
    };

    let summary_text = state
        .update_state
        .available_info()
        .map(|info| info.summary.trim().to_owned())
        .filter(|text| !text.is_empty());

    let top_row = div()
        .px_4()
        .py_3p5()
        .flex()
        .flex_col()
        .gap_2p5()
        .child(
            div()
                .flex()
                .items_center()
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
                                .child(s.about_update_title),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(if is_error {
                                    colors.danger
                                } else if is_accent {
                                    colors.primary
                                } else {
                                    colors.muted_foreground
                                })
                                .child(status_line),
                        ),
                )
                .child(div().flex_shrink_0().child(controls)),
        )
        .when_some(progress_ratio, |d, ratio| {
            d.child(
                div()
                    .w_full()
                    .h(px(6.0))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(colors.muted)
                    .child(
                        div()
                            .h_full()
                            .w(relative(ratio))
                            .rounded_full()
                            .bg(colors.primary),
                    ),
            )
        })
        .when_some(summary_text, |d, text| {
            d.child(
                div()
                    .p_2p5()
                    .rounded(px(spec.control_radius))
                    .border_1()
                    .border_color(colors.border.opacity(0.75))
                    .bg(colors.muted.opacity(0.6))
                    .text_size(px(11.5))
                    .line_height(px(17.0))
                    .text_color(colors.foreground.opacity(0.9))
                    .child(text),
            )
        })
        .into_any_element();

    let auto_row = card_switch_row(
        "about-auto-update",
        Some(LucideIcon::RefreshCw),
        s.about_auto_update,
        s.about_auto_update_desc,
        state.config.auto_check_updates,
        &colors,
        &spec,
        cx.listener(|this, checked: &bool, _, cx| {
            let enabled = *checked;
            this.commit(cx, |c| c.auto_check_updates = enabled);
        }),
    );

    settings_card(None, &colors, &spec, vec![top_row, auto_row]).into_any_element()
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
