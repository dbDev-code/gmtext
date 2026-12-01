//! About section: hero identity card, support environment, and repository link.

use gpui::{
    AnyElement, ClipboardItem, Context, InteractiveElement as _, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, StyledImage as _, div, img,
    prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable as _;
use gpui_component::button::Button;
use gpui_kit_assets::IconName as LucideIcon;

use crate::i18n::{Strings, strings};
use crate::ui::styles::{active_style_spec, card_shadows};

use super::super::SettingsModal;
use super::super::state::SettingsState;

pub(super) fn render(
    _state: &SettingsState,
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
