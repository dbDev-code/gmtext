//! Split-pane Settings modal (`Ctrl+,`).
//!
//! [`SettingsModal`] owns visibility and the active section. Preference values
//! and transient flags live in [`state::SettingsState`]. [`shell`] draws the
//! popup chrome, [`sections`] draws the active panel, and [`integration`] owns
//! the default file-opener list plus association actions. [`widgets`] are the
//! shared cards and segmented controls.
//!
//! Sections:
//! 1. General (Language, Session Restore, System Tray close behavior)
//! 2. Appearance (Theme Mode segmented control, miniature live-palette cards)
//! 3. Reading & Typography (Live preview specimen, Font Size stepper, Line Height, Monospace Font, Wrap, Line Numbers)
//! 4. Markdown (Default View Mode, Remote Images, Sync Scroll, Reading Width, Large-doc Threshold)
//! 5. Shortcuts & Data (2-column shortcut grid, Config Path actions, Clear Recent, Reset Defaults)
//! 6. About (Brand identity, Support Environment tiles, GitHub repository)

use std::path::PathBuf;

use gpui::{Context, IntoElement, Render, SharedString, Window, div};

use crate::config::AppConfig;
use crate::i18n::strings;

use state::SettingsState;

pub(super) mod integration;
mod sections;
mod shell;
pub(super) mod state;
pub(super) mod widgets;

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
    pub(super) state: SettingsState,
}

impl SettingsModal {
    pub fn new(config: AppConfig, config_path: PathBuf, _cx: &mut Context<Self>) -> Self {
        Self {
            visible: false,
            section: SettingsSection::General,
            state: SettingsState::new(config, config_path),
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn open(&mut self, config: AppConfig, cx: &mut Context<Self>) {
        self.state.replace_config(config);
        self.state.clear_transients();
        integration::load_status(&mut self.state);
        self.visible = true;
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.visible {
            self.visible = false;
            self.state.clear_transients();
            cx.emit(SettingsEvent::Closed);
            cx.notify();
        }
    }

    pub fn sync_config(&mut self, config: AppConfig, cx: &mut Context<Self>) {
        self.state.replace_config(config);
        cx.notify();
    }

    /// Re-read Windows integration state, e.g. after returning from Default Apps.
    pub fn refresh_integration_status(&mut self, cx: &mut Context<Self>) {
        if integration::reload_status_if_changed(&mut self.state) {
            cx.notify();
        }
    }

    pub(super) fn activate_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        self.section = section;
        self.state.clear_transients();
        cx.notify();
    }

    pub(super) fn commit(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut AppConfig)) {
        let snapshot = self.state.update_config(edit);
        cx.emit(SettingsEvent::ConfigChanged(Box::new(snapshot)));
        cx.notify();
    }

    pub(super) fn show_feedback(
        &mut self,
        message: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.state.set_feedback(message);
        cx.notify();
    }

    pub(super) fn clear_recent(&mut self, cx: &mut Context<Self>) {
        self.state.clear_recent();
        cx.emit(SettingsEvent::ClearRecentFiles);
        cx.notify();
    }

    pub(super) fn confirm_reset_defaults(&mut self, cx: &mut Context<Self>) {
        if self.state.confirm_or_reset_defaults() {
            cx.emit(SettingsEvent::ResetDefaults);
        }
        cx.notify();
    }
}

impl Render for SettingsModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible {
            return div().into_any_element();
        }

        let s = strings(self.state.config.locale);
        let section = self.section;
        let feedback = self.state.feedback.clone();
        let content = sections::render(section, &self.state, s, cx);
        shell::render(section, feedback, s, content, cx)
    }
}
