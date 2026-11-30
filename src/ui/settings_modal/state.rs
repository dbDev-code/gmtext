//! Preference values and transient flags shared by every settings panel.
//!
//! Navigation chrome (visibility, active section) stays on the modal. Panels
//! read this struct while rendering and change it through the modal's commit
//! helpers so sanitize, feedback, and confirmation stay consistent.

use std::path::PathBuf;

use gpui::SharedString;

use crate::config::AppConfig;
use crate::file_assoc::IntegrationStatus;
use crate::i18n::strings;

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
}

impl SettingsState {
    pub(super) fn new(config: AppConfig, config_path: PathBuf) -> Self {
        Self {
            config,
            config_path,
            feedback: None,
            confirm_reset: false,
            integration_status: IntegrationStatus::default(),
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
}
