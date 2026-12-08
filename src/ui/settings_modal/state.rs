//! Preference values and transient flags shared by every settings panel.
//!
//! Navigation chrome (visibility, active section) stays on the modal. Panels
//! read this struct while rendering and change it through the modal's commit
//! helpers so sanitize, feedback, and confirmation stay consistent.

use std::path::PathBuf;

use gpui::SharedString;
use gpui_kit_assets::IconName as LucideIcon;

use crate::config::AppConfig;
use crate::file_assoc::IntegrationStatus;
use crate::i18n::{Strings, strings};
use gmtext::updater::UpdateUiState;

use super::SettingsSection;

#[derive(Debug, Clone)]
pub(super) struct SettingSearchHit {
    pub section: SettingsSection,
    pub section_label: &'static str,
    pub icon: LucideIcon,
    pub title: &'static str,
    pub desc: &'static str,
}

/// Filter every configurable option across all six settings sections by query tokens.
pub(super) fn search_settings(query: &str, s: &Strings) -> Vec<SettingSearchHit> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return Vec::new();
    }

    let mut entries: Vec<(
        SettingsSection,
        &'static str,
        LucideIcon,
        &'static str,
        &'static str,
        &'static str,
    )> = vec![
        (
            SettingsSection::General,
            s.settings_sec_general,
            LucideIcon::Globe,
            s.settings_language,
            s.settings_language_desc,
            "language locale i18n chinese english japanese 语言 界面",
        ),
        (
            SettingsSection::General,
            s.settings_sec_general,
            LucideIcon::FileClock,
            s.settings_restore_session,
            s.settings_restore_session_desc,
            "session restore tabs startup 会话 恢复 标签页",
        ),
        (
            SettingsSection::General,
            s.settings_sec_general,
            LucideIcon::FileCog,
            s.settings_hot_exit,
            s.settings_hot_exit_desc,
            "hot exit draft unsaved crash restore 热暂存 草稿 未保存 恢复",
        ),
        (
            SettingsSection::General,
            s.settings_sec_general,
            LucideIcon::FileCog,
            s.settings_edit_max_mb,
            s.settings_edit_max_mb_desc,
            "edit max file size mb mmap readonly 可编辑 上限 阈值 只读",
        ),
        (
            SettingsSection::General,
            s.settings_sec_general,
            LucideIcon::PanelLeft,
            s.settings_sidebar_open,
            s.settings_sidebar_open_desc,
            "sidebar open startup panel 侧栏 折叠 展开",
        ),
        (
            SettingsSection::General,
            s.settings_sec_general,
            LucideIcon::SlidersHorizontal,
            s.settings_sidebar_width,
            s.settings_sidebar_width_desc,
            "sidebar width size 侧栏 宽度",
        ),
        #[cfg(target_os = "windows")]
        (
            SettingsSection::General,
            s.settings_sec_general,
            LucideIcon::SlidersHorizontal,
            s.settings_close_to_tray,
            s.settings_close_to_tray_desc,
            "tray minimize close windows 托盘 最小化",
        ),
        #[cfg(target_os = "windows")]
        (
            SettingsSection::General,
            s.settings_sec_general,
            LucideIcon::FolderOpen,
            s.settings_file_assoc,
            s.settings_file_assoc_desc,
            "default file opener association context menu explorer 关联 默认 右键",
        ),
        (
            SettingsSection::Appearance,
            s.settings_sec_appearance,
            LucideIcon::Sun,
            s.settings_theme_mode,
            s.settings_theme_mode_desc,
            "theme dark light system mode 主题 深色 浅色 外观",
        ),
        (
            SettingsSection::Appearance,
            s.settings_sec_appearance,
            LucideIcon::Palette,
            s.settings_ui_style,
            s.settings_ui_style_desc,
            "ui style notion vercel airbnb spacex palette 风格 界面 配色 style",
        ),
        (
            SettingsSection::Appearance,
            s.settings_sec_appearance,
            LucideIcon::Type,
            s.settings_ui_font,
            s.settings_ui_font_desc,
            "interface ui font family 字体 界面",
        ),
        (
            SettingsSection::Reading,
            s.settings_sec_reading,
            LucideIcon::Type,
            s.settings_font_size,
            s.settings_font_size_desc,
            "font size zoom px 字号 字体 大小",
        ),
        (
            SettingsSection::Reading,
            s.settings_sec_reading,
            LucideIcon::SlidersHorizontal,
            s.settings_line_height,
            s.settings_line_height_desc,
            "line height spacing ratio 行距 行高",
        ),
        (
            SettingsSection::Reading,
            s.settings_sec_reading,
            LucideIcon::Code,
            s.settings_mono_font,
            s.settings_mono_font_desc,
            "monospace code font family consolas jetbrains cascadia 等宽 源码 字体",
        ),
        (
            SettingsSection::Reading,
            s.settings_sec_reading,
            LucideIcon::TextWrap,
            s.settings_word_wrap,
            s.settings_word_wrap_desc,
            "word wrap soft wrap 换行 自动换行",
        ),
        (
            SettingsSection::Reading,
            s.settings_sec_reading,
            LucideIcon::ListOrdered,
            s.settings_line_numbers,
            s.settings_line_numbers_desc,
            "line numbers gutter 行号",
        ),
        (
            SettingsSection::Reading,
            s.settings_sec_reading,
            LucideIcon::Code,
            s.settings_auto_close,
            s.settings_auto_close_desc,
            "auto close brackets quotes pairs 括号 引号 自动闭合 补全",
        ),
        (
            SettingsSection::Reading,
            s.settings_sec_reading,
            LucideIcon::ListOrdered,
            s.settings_insert_spaces,
            s.settings_insert_spaces_desc,
            "insert spaces indent tabs soft tab 空格 缩进 制表符",
        ),
        (
            SettingsSection::Reading,
            s.settings_sec_reading,
            LucideIcon::SlidersHorizontal,
            s.settings_tab_size,
            s.settings_tab_size_desc,
            "tab size width indent spaces 2 4 8 tab 宽度 缩进",
        ),
        (
            SettingsSection::Reading,
            s.settings_sec_reading,
            LucideIcon::FileCog,
            s.settings_default_line_ending,
            s.settings_default_line_ending_desc,
            "line ending eol lf crlf auto untitled new 行尾 换行符 默认",
        ),
        (
            SettingsSection::Reading,
            s.settings_sec_reading,
            LucideIcon::Scissors,
            s.settings_trim_trailing_ws,
            s.settings_trim_trailing_ws_desc,
            "trim trailing whitespace spaces save clean 清理 行尾 空格 保存",
        ),
        (
            SettingsSection::Reading,
            s.settings_sec_reading,
            LucideIcon::Check,
            s.settings_ensure_final_nl,
            s.settings_ensure_final_nl_desc,
            "ensure final newline eof save 末尾 换行 保存",
        ),
        (
            SettingsSection::Reading,
            s.settings_sec_reading,
            LucideIcon::GitCompareArrows,
            s.settings_default_diff_layout,
            s.settings_default_diff_layout_desc,
            "diff layout side by side unified compare 默认 对比 并排 行内",
        ),
        (
            SettingsSection::Markdown,
            s.settings_sec_markdown,
            LucideIcon::BookOpen,
            s.settings_default_md_mode,
            s.settings_default_md_mode_desc,
            "markdown default view source preview split 源码 预览 分栏",
        ),
        (
            SettingsSection::Markdown,
            s.settings_sec_markdown,
            LucideIcon::FileImage,
            s.settings_load_remote_images,
            s.settings_load_remote_images_desc,
            "remote images http https network svg 远程 图片",
        ),
        (
            SettingsSection::Markdown,
            s.settings_sec_markdown,
            LucideIcon::RefreshCw,
            s.settings_sync_scroll,
            s.settings_sync_scroll_desc,
            "sync scroll split 同步滚动",
        ),
        (
            SettingsSection::Markdown,
            s.settings_sec_markdown,
            LucideIcon::Maximize2,
            s.settings_md_width,
            s.settings_md_width_desc,
            "markdown column max width 阅读 宽度",
        ),
        (
            SettingsSection::Markdown,
            s.settings_sec_markdown,
            LucideIcon::Database,
            s.settings_md_threshold,
            s.settings_md_threshold_desc,
            "huge markdown threshold mb 超大 阈值",
        ),
        (
            SettingsSection::ShortcutsData,
            s.settings_sec_data,
            LucideIcon::Keyboard,
            s.shortcuts_title,
            s.settings_sec_data_desc,
            "shortcuts keybindings bookmark 快捷键 书签",
        ),
        (
            SettingsSection::ShortcutsData,
            s.settings_sec_data,
            LucideIcon::FolderOpen,
            s.settings_config_path,
            s.settings_grp_config_data,
            "config json recent reset clear 配置 路径 清空 重置 默认",
        ),
        (
            SettingsSection::About,
            s.settings_sec_about,
            LucideIcon::Info,
            s.about_support_title,
            s.about_support_desc,
            "about version github license diagnostics 关于 版本 开源",
        ),
        (
            SettingsSection::About,
            s.settings_sec_about,
            LucideIcon::RefreshCw,
            s.about_update_title,
            s.about_update_desc,
            "update upgrade check release download restart 更新 升级 下载 检查",
        ),
        (
            SettingsSection::About,
            s.settings_sec_about,
            LucideIcon::RefreshCw,
            s.about_auto_update,
            s.about_auto_update_desc,
            "auto update check startup 自动 更新 检查",
        ),
    ];

    entries
        .drain(..)
        .filter_map(|(section, section_label, icon, title, desc, kw)| {
            let haystack = format!(
                "{} {} {} {}",
                section_label.to_ascii_lowercase(),
                title.to_ascii_lowercase(),
                desc.to_ascii_lowercase(),
                kw
            );
            tokens
                .iter()
                .all(|tok| haystack.contains(tok))
                .then_some(SettingSearchHit {
                    section,
                    section_label,
                    icon,
                    title,
                    desc,
                })
        })
        .collect()
}

/// Form state for the settings modal.
///
/// Visible to the rest of the UI module because [`super::SettingsModal`]
/// exposes it to settings panels. Fields stay restricted to this module tree.
#[derive(Debug)]
pub(in crate::ui) struct SettingsState {
    pub(super) config: AppConfig,
    pub(super) config_path: PathBuf,
    pub(super) feedback: Option<SharedString>,
    pub(super) confirm_reset: bool,
    pub(super) integration_status: IntegrationStatus,
    pub(super) update_state: UpdateUiState,
}

impl SettingsState {
    pub(super) fn new(config: AppConfig, config_path: PathBuf) -> Self {
        Self {
            config,
            config_path,
            feedback: None,
            confirm_reset: false,
            integration_status: IntegrationStatus::default(),
            update_state: UpdateUiState::Idle,
        }
    }

    /// Replace the working copy without touching feedback or the reset confirmation.
    ///
    /// Used when the shell syncs an external config change into an open modal.
    pub(super) fn replace_config(&mut self, config: AppConfig) {
        self.config = config;
    }

    pub(super) fn clear_transients(&mut self) {
        self.feedback = None;
        self.confirm_reset = false;
    }

    /// Apply a preference edit, sanitize, and drop transient UI flags.
    ///
    /// Returns the snapshot emitted as `SettingsEvent::ConfigChanged`.
    pub(super) fn update_config(&mut self, edit: impl FnOnce(&mut AppConfig)) -> AppConfig {
        edit(&mut self.config);
        self.config.sanitize();
        self.clear_transients();
        self.config.clone()
    }

    pub(super) fn set_feedback(&mut self, message: impl Into<SharedString>) {
        self.feedback = Some(message.into());
    }

    pub(super) fn clear_recent(&mut self) {
        self.config.clear_recent_files();
        self.feedback = Some(strings(self.config.locale).settings_cleared_recent.into());
    }

    /// First call arms the destructive control. The next call resets preferences.
    ///
    /// Recent files, the session, and window geometry are left intact, matching
    /// [`AppConfig::reset_defaults`]. Feedback uses the locale after the reset.
    pub(super) fn confirm_or_reset_defaults(&mut self) -> bool {
        if !self.confirm_reset {
            self.confirm_reset = true;
            return false;
        }
        self.confirm_reset = false;
        self.config.reset_defaults();
        self.feedback = Some(strings(self.config.locale).settings_reset_done.into());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DEFAULT_FONT_SIZE, MAX_FONT_SIZE};
    use crate::i18n::Locale;

    fn state() -> SettingsState {
        SettingsState::new(AppConfig::default(), PathBuf::from("cfg.json"))
    }

    #[test]
    fn update_config_sanitizes_and_clears_transients() {
        let mut state = state();
        state.feedback = Some("note".into());
        state.confirm_reset = true;

        let snapshot = state.update_config(|cfg| cfg.font_size = 1_000.0);

        assert!((snapshot.font_size - MAX_FONT_SIZE).abs() < f32::EPSILON);
        assert!((state.config.font_size - MAX_FONT_SIZE).abs() < f32::EPSILON);
        assert!(state.feedback.is_none());
        assert!(!state.confirm_reset);
    }

    #[test]
    fn replace_config_preserves_feedback_and_confirmation() {
        let mut state = state();
        state.feedback = Some("copied".into());
        state.confirm_reset = true;
        let next = AppConfig {
            font_size: 18.0,
            ..AppConfig::default()
        };

        state.replace_config(next);

        assert!((state.config.font_size - 18.0).abs() < f32::EPSILON);
        assert_eq!(state.feedback.as_deref(), Some("copied"));
        assert!(state.confirm_reset);
    }

    #[test]
    fn clear_recent_keeps_reset_confirmation() {
        let mut state = state();
        state.config.push_recent_file("notes.txt");
        state.confirm_reset = true;

        state.clear_recent();

        assert!(state.config.recent_files.is_empty());
        assert!(state.confirm_reset);
        assert_eq!(
            state.feedback.as_deref(),
            Some(strings(Locale::ZhCn).settings_cleared_recent)
        );
    }

    #[test]
    fn reset_defaults_requires_confirmation_then_restores_preferences() {
        let mut state = state();
        state.config.font_size = 20.0;
        state.config.word_wrap = false;
        state.config.push_recent_file("notes.txt");

        assert!(!state.confirm_or_reset_defaults());
        assert!(state.confirm_reset);
        assert!((state.config.font_size - 20.0).abs() < f32::EPSILON);
        assert_eq!(state.config.recent_files.len(), 1);

        assert!(state.confirm_or_reset_defaults());
        assert!(!state.confirm_reset);
        assert!((state.config.font_size - DEFAULT_FONT_SIZE).abs() < f32::EPSILON);
        assert!(state.config.word_wrap);
        assert_eq!(state.config.recent_files.len(), 1);
        assert_eq!(
            state.feedback.as_deref(),
            Some(strings(Locale::ZhCn).settings_reset_done)
        );
    }

    #[test]
    fn search_settings_matches_bilingual_queries() {
        let zh = strings(Locale::ZhCn);
        let hits = search_settings("字体", zh);
        assert!(!hits.is_empty());
        assert!(hits.iter().any(|h| h.section == SettingsSection::Reading));

        let en_hits = search_settings("theme", strings(Locale::En));
        assert!(
            en_hits
                .iter()
                .any(|h| h.section == SettingsSection::Appearance)
        );

        for query in [
            "Notion", "Vercel", "Airbnb", "SpaceX", "UI", "风格", "style",
        ] {
            assert!(
                search_settings(query, zh)
                    .iter()
                    .any(|h| h.section == SettingsSection::Appearance),
                "search query {query} should reach Appearance"
            );
        }

        for query in ["行尾", "diff", "空格"] {
            assert!(
                search_settings(query, zh)
                    .iter()
                    .any(|h| h.section == SettingsSection::Reading),
                "search query {query} should reach Reading/Editor section"
            );
        }
        assert!(
            search_settings("hot exit", zh)
                .iter()
                .any(|h| h.section == SettingsSection::General),
            "hot exit search should reach General section"
        );

        assert!(search_settings("nonexistent_xyz_token", zh).is_empty());
        assert!(search_settings("   ", zh).is_empty());
    }
}
