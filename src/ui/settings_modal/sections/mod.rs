//! Content panels for the settings modal. The shell shows whichever one is active.

mod about;
mod appearance;
mod general;
mod markdown;
mod reading;
mod shortcuts;

use gpui::{AnyElement, Context};

use crate::i18n::Strings;

use super::state::SettingsState;
use super::{SettingsModal, SettingsSection};

pub(super) fn render(
    section: SettingsSection,
    state: &SettingsState,
    s: &Strings,
    cx: &mut Context<SettingsModal>,
) -> AnyElement {
    match section {
        SettingsSection::General => general::render(state, s, cx),
        SettingsSection::Appearance => appearance::render(state, s, cx),
        SettingsSection::Reading => reading::render(state, s, cx),
        SettingsSection::Markdown => markdown::render(state, s, cx),
        SettingsSection::ShortcutsData => shortcuts::render(state, s, cx),
        SettingsSection::About => about::render(state, s, cx),
    }
}
