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

use gpui::{
    AppContext as _, Context, Entity, IntoElement, Render, ScrollHandle, SharedString,
    Subscription, Window, div, point, px,
};
use gpui_component::input::{InputEvent, InputState};

use crate::config::AppConfig;
use crate::i18n::strings;
use gmtext::updater::UpdateUiState;

use state::{SettingSearchHit, SettingsState, search_settings};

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
    CheckForUpdates,
    StartUpdate,
    CancelUpdate,
    RestartToApplyUpdate,
    Closed,
}

impl gpui::EventEmitter<SettingsEvent> for SettingsModal {}

/// Centered split-pane Settings Modal view.
pub struct SettingsModal {
    visible: bool,
    section: SettingsSection,
    search_input: Entity<InputState>,
    _sub_search: Subscription,
    form_scroll_handle: ScrollHandle,
    pub(super) state: SettingsState,
}

impl SettingsModal {
    pub fn new(
        config: AppConfig,
        config_path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = strings(config.locale).settings_search_placeholder;
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let sub_search = cx.subscribe_in(&search_input, window, Self::on_search_event);
        Self {
            visible: false,
            section: SettingsSection::General,
            search_input,
            _sub_search: sub_search,
            form_scroll_handle: ScrollHandle::new(),
            state: SettingsState::new(config, config_path),
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn open(&mut self, config: AppConfig, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = strings(config.locale).settings_search_placeholder;
        self.state.replace_config(config);
        self.state.clear_transients();
        self.form_scroll_handle.set_offset(point(px(0.0), px(0.0)));
        self.search_input.update(cx, |inp, cx| {
            inp.set_placeholder(placeholder, window, cx);
            inp.set_value("", window, cx);
        });
        integration::load_status(&mut self.state);
        self.visible = true;
        cx.notify();
    }

    pub fn open_section(
        &mut self,
        section: SettingsSection,
        config: AppConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.section = section;
        self.open(config, window, cx);
    }

    pub fn set_update_state(&mut self, state: UpdateUiState, cx: &mut Context<Self>) {
        if self.state.update_state != state {
            self.state.update_state = state;
            cx.notify();
        }
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input.update(cx, |inp, cx| {
            inp.focus(window, cx);
            inp.select_all(window, cx);
        });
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

    pub fn sync_config(&mut self, config: AppConfig, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = strings(config.locale).settings_search_placeholder;
        self.state.replace_config(config);
        self.search_input.update(cx, |inp, cx| {
            inp.set_placeholder(placeholder, window, cx);
        });
        cx.notify();
    }

    fn on_search_event(
        &mut self,
        _state: &Entity<InputState>,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::Change) {
            cx.notify();
        }
    }

    pub(super) fn search_query(&self, cx: &gpui::App) -> String {
        self.search_input.read(cx).value().to_string()
    }

    pub(super) fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.form_scroll_handle.set_offset(point(px(0.0), px(0.0)));
        self.search_input.update(cx, |inp, cx| {
            inp.set_value("", window, cx);
        });
        cx.notify();
    }

    pub(super) fn jump_to_search_hit(
        &mut self,
        section: SettingsSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.section = section;
        self.state.clear_transients();
        self.form_scroll_handle.set_offset(point(px(0.0), px(0.0)));
        self.search_input.update(cx, |inp, cx| {
            inp.set_value("", window, cx);
        });
        cx.notify();
    }

    /// Re-read Windows integration state, e.g. after returning from Default Apps.
    pub fn refresh_integration_status(&mut self, cx: &mut Context<Self>) {
        if integration::reload_status_if_changed(&mut self.state) {
            cx.notify();
        }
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

    pub(super) fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::CheckForUpdates);
    }

    pub(super) fn start_update(&mut self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::StartUpdate);
    }

    pub(super) fn cancel_update(&mut self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::CancelUpdate);
    }

    pub(super) fn restart_to_apply_update(&mut self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::RestartToApplyUpdate);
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
        let query = self.search_query(cx);
        let hits: Option<Vec<SettingSearchHit>> = if query.trim().is_empty() {
            None
        } else {
            Some(search_settings(&query, s))
        };
        let content = sections::render(section, &self.state, s, cx);
        let has_update_badge = matches!(
            self.state.update_state,
            UpdateUiState::Available(_)
                | UpdateUiState::ReadyToRestart { .. }
                | UpdateUiState::ManualRequired { .. }
        );
        shell::render(
            section,
            feedback,
            has_update_badge,
            &self.search_input,
            &self.form_scroll_handle,
            !query.trim().is_empty(),
            hits,
            s,
            content,
            cx,
        )
    }
}
