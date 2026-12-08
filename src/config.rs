//! User preference persistence for Gmtext.
//!
//! Stores preferences as atomic JSON in the OS-standard config directory
//! (e.g., `%APPDATA%\gmtext\Gmtext\config\config.json` on Windows).

use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::i18n::Locale;

/// Maximum number of recent files remembered.
pub const MAX_RECENT_FILES: usize = 20;

/// Minimum allowed font size in logical pixels.
pub const MIN_FONT_SIZE: f32 = 10.0;

/// Maximum allowed font size in logical pixels.
pub const MAX_FONT_SIZE: f32 = 32.0;

/// Default font size in logical pixels.
pub const DEFAULT_FONT_SIZE: f32 = 14.0;

/// Default line height multiplier.
pub const DEFAULT_LINE_HEIGHT: f32 = 1.55;

/// Default large-Markdown preview threshold in MB.
pub const DEFAULT_MD_THRESHOLD_MB: u64 = 10;

/// Default Markdown preview maximum reading width in logical pixels.
pub const DEFAULT_MD_MAX_WIDTH: u32 = 860;

/// Default maximum file size (MiB) that opens in the editable engine.
pub const DEFAULT_EDIT_MAX_MB: u64 = 10;

/// Default visual tab width used by the raw editor.
pub const DEFAULT_TAB_SIZE: u8 = 4;

/// User-selected theme mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ThemePreference {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemePreference {
    /// Cycles Dark -> Light -> System -> Dark.
    pub const fn next(self) -> Self {
        match self {
            ThemePreference::Dark => ThemePreference::Light,
            ThemePreference::Light => ThemePreference::System,
            ThemePreference::System => ThemePreference::Dark,
        }
    }
}

/// Visual UI style. Independent from [`ThemePreference`] (dark/light/system).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum UiStyle {
    #[default]
    Notion,
    Vercel,
    Airbnb,
    #[serde(rename = "spacex", alias = "space-x")]
    SpaceX,
}

impl UiStyle {
    /// Fixed display order used by the settings page.
    pub const fn all() -> &'static [UiStyle] {
        &[
            UiStyle::Notion,
            UiStyle::Vercel,
            UiStyle::Airbnb,
            UiStyle::SpaceX,
        ]
    }

    /// Original brand name shown in the settings page.
    pub const fn label(self) -> &'static str {
        match self {
            UiStyle::Notion => "Notion",
            UiStyle::Vercel => "Vercel",
            UiStyle::Airbnb => "Airbnb",
            UiStyle::SpaceX => "SpaceX",
        }
    }

    /// Parses current values and gracefully folds every legacy or unknown
    /// value into [`UiStyle::Notion`].
    fn from_config_value(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "vercel" => UiStyle::Vercel,
            "airbnb" => UiStyle::Airbnb,
            "spacex" | "space-x" => UiStyle::SpaceX,
            _ => UiStyle::Notion,
        }
    }
}

/// Accepts the old `color_scheme` field and old palette names without failing
/// the whole config load.
fn deserialize_ui_style_compat<'de, D>(deserializer: D) -> Result<UiStyle, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct UiStyleVisitor;

    impl<'de> serde::de::Visitor<'de> for UiStyleVisitor {
        type Value = UiStyle;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a UI style name")
        }

        fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
            Ok(UiStyle::from_config_value(value))
        }

        fn visit_string<E: serde::de::Error>(self, value: String) -> Result<Self::Value, E> {
            Ok(UiStyle::from_config_value(&value))
        }

        fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            Ok(UiStyle::default())
        }

        fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            Ok(UiStyle::default())
        }

        fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
            Ok(UiStyle::default())
        }

        fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
            Ok(UiStyle::default())
        }

        fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
            Ok(UiStyle::default())
        }

        fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
            Ok(UiStyle::default())
        }

        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> Result<Self::Value, A::Error> {
            while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
            Ok(UiStyle::default())
        }

        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> Result<Self::Value, A::Error> {
            while map
                .next_entry::<serde::de::IgnoredAny, serde::de::IgnoredAny>()?
                .is_some()
            {}
            Ok(UiStyle::default())
        }
    }

    deserializer.deserialize_any(UiStyleVisitor)
}

/// Default open mode for `.md` files (kept decoupled from `markdown` module for serde).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DefaultMdMode {
    Source,
    #[default]
    Preview,
    Split,
}

/// Default line ending for newly created untitled documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DefaultLineEnding {
    #[default]
    Auto,
    Lf,
    CrLf,
}

impl DefaultLineEnding {
    /// Resolves `Auto` to the OS convention and explicit values directly.
    pub const fn resolve(self) -> crate::engine::buffer::LineEnding {
        match self {
            DefaultLineEnding::Auto => {
                if cfg!(windows) {
                    crate::engine::buffer::LineEnding::CrLf
                } else {
                    crate::engine::buffer::LineEnding::Lf
                }
            }
            DefaultLineEnding::Lf => crate::engine::buffer::LineEnding::Lf,
            DefaultLineEnding::CrLf => crate::engine::buffer::LineEnding::CrLf,
        }
    }
}

/// Default layout for newly opened diff tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DefaultDiffLayout {
    #[default]
    SideBySide,
    Unified,
}

/// Persisted open tab state for restoring the previous session.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SessionTabState {
    pub path: PathBuf,
    pub active_line: usize,
    pub view_mode: Option<DefaultMdMode>,
}

impl Default for SessionTabState {
    fn default() -> Self {
        Self {
            path: PathBuf::new(),
            active_line: 0,
            view_mode: None,
        }
    }
}

/// Maximum number of session tabs persisted across restarts.
pub const MAX_SESSION_TABS: usize = 24;

/// Persisted desktop window position, dimensions, and maximized state.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WindowGeometry {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl Default for WindowGeometry {
    fn default() -> Self {
        Self {
            x: 120.0,
            y: 80.0,
            width: 1280.0,
            height: 820.0,
            maximized: false,
        }
    }
}

/// Persisted application preferences and MRU history.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppConfig {
    pub locale: Locale,
    pub theme_mode: ThemePreference,
    #[serde(
        alias = "color_scheme",
        deserialize_with = "deserialize_ui_style_compat"
    )]
    pub ui_style: UiStyle,
    pub font_size: f32,
    pub line_height: f32,
    pub mono_font_family: Option<String>,
    pub ui_font_family: Option<String>,
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    pub sidebar_open: bool,
    pub sidebar_width: f32,
    pub sync_scroll: bool,
    pub default_md_mode: DefaultMdMode,
    pub load_remote_images: bool,
    pub restore_session: bool,
    /// Silently persist unsaved buffers and restore them on the next launch.
    pub hot_exit: bool,
    /// Files up to this size open in the editable Rope engine; larger ones stay read-only.
    pub edit_max_file_mb: u64,
    /// Automatically close brackets and quotes while editing.
    pub auto_close_brackets: bool,
    /// Visual tab width (2, 4 or 8).
    pub tab_size: u8,
    /// Insert spaces instead of a literal tab character.
    pub insert_spaces: bool,
    /// Default line ending for newly created untitled documents.
    pub default_line_ending: DefaultLineEnding,
    /// Strip trailing spaces and tabs from every line before saving.
    pub trim_trailing_whitespace: bool,
    /// Ensure non-empty files end with a trailing newline before saving.
    pub ensure_final_newline: bool,
    /// Default presentation mode for newly opened diff tabs.
    pub default_diff_layout: DefaultDiffLayout,
    pub close_to_tray: bool,
    /// Silently check for newer GitHub Releases once per 24h after startup.
    pub auto_check_updates: bool,
    /// Epoch seconds of the most recent update check attempt.
    pub last_update_check: Option<u64>,
    pub md_huge_threshold_mb: u64,
    pub md_max_width: u32,
    pub recent_files: Vec<PathBuf>,
    pub recent_opened_at: HashMap<String, u64>,
    pub recent_folder: Option<PathBuf>,
    pub session_tabs: Vec<SessionTabState>,
    pub session_active_tab: Option<usize>,
    pub window_state: Option<WindowGeometry>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            locale: Locale::ZhCn,
            theme_mode: ThemePreference::Dark,
            ui_style: UiStyle::Notion,
            font_size: DEFAULT_FONT_SIZE,
            line_height: DEFAULT_LINE_HEIGHT,
            mono_font_family: None,
            ui_font_family: None,
            word_wrap: true,
            show_line_numbers: true,
            sidebar_open: true,
            sidebar_width: 240.0,
            sync_scroll: true,
            default_md_mode: DefaultMdMode::Preview,
            // Off by default: opening a document must not contact its author's server.
            load_remote_images: false,
            restore_session: true,
            hot_exit: true,
            edit_max_file_mb: DEFAULT_EDIT_MAX_MB,
            auto_close_brackets: true,
            tab_size: DEFAULT_TAB_SIZE,
            insert_spaces: true,
            default_line_ending: DefaultLineEnding::Auto,
            trim_trailing_whitespace: false,
            ensure_final_newline: false,
            default_diff_layout: DefaultDiffLayout::SideBySide,
            close_to_tray: false,
            auto_check_updates: true,
            last_update_check: None,
            md_huge_threshold_mb: DEFAULT_MD_THRESHOLD_MB,
            md_max_width: DEFAULT_MD_MAX_WIDTH,
            recent_files: Vec::new(),
            recent_opened_at: HashMap::new(),
            recent_folder: None,
            session_tabs: Vec::new(),
            session_active_tab: None,
            window_state: None,
        }
    }
}

impl AppConfig {
    /// Clamps numeric fields to safe bounds.
    pub fn sanitize(&mut self) {
        if !self.font_size.is_finite() {
            self.font_size = DEFAULT_FONT_SIZE;
        }
        self.font_size = self.font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);

        if !self.line_height.is_finite() {
            self.line_height = DEFAULT_LINE_HEIGHT;
        }
        self.line_height = self.line_height.clamp(1.2, 2.2);

        if !self.sidebar_width.is_finite() {
            self.sidebar_width = 240.0;
        }
        self.sidebar_width = self.sidebar_width.clamp(160.0, 520.0);

        self.md_huge_threshold_mb = self.md_huge_threshold_mb.clamp(1, 128);
        if self.md_max_width != 0 {
            self.md_max_width = self.md_max_width.clamp(600, 2400);
        }

        self.edit_max_file_mb = self.edit_max_file_mb.clamp(1, 64);
        if !matches!(self.tab_size, 2 | 4 | 8) {
            self.tab_size = DEFAULT_TAB_SIZE;
        }

        if let Some(mono) = &mut self.mono_font_family
            && mono.trim().is_empty()
        {
            self.mono_font_family = None;
        }
        if let Some(ui) = &mut self.ui_font_family
            && ui.trim().is_empty()
        {
            self.ui_font_family = None;
        }

        if let Some(ws) = &mut self.window_state {
            if !ws.width.is_finite()
                || !ws.height.is_finite()
                || !ws.x.is_finite()
                || !ws.y.is_finite()
            {
                self.window_state = None;
            } else {
                ws.width = ws.width.clamp(760.0, 7680.0);
                ws.height = ws.height.clamp(520.0, 4320.0);
                ws.x = ws.x.clamp(-3840.0, 7680.0);
                ws.y = ws.y.clamp(-2160.0, 4320.0);
            }
        }

        // Deduplicate recent files preserving MRU order and cap length.
        let mut deduped = Vec::with_capacity(self.recent_files.len().min(MAX_RECENT_FILES));
        for path in &self.recent_files {
            if !deduped.contains(path) {
                deduped.push(path.clone());
                if deduped.len() >= MAX_RECENT_FILES {
                    break;
                }
            }
        }
        self.recent_files = deduped;
        self.recent_opened_at.retain(|k, _| {
            self.recent_files
                .iter()
                .any(|p| p.to_string_lossy() == k.as_str())
        });

        let mut deduped_tabs: Vec<SessionTabState> =
            Vec::with_capacity(self.session_tabs.len().min(MAX_SESSION_TABS));
        for tab in &self.session_tabs {
            if !tab.path.as_os_str().is_empty()
                && !deduped_tabs
                    .iter()
                    .any(|existing| existing.path == tab.path)
            {
                deduped_tabs.push(tab.clone());
                if deduped_tabs.len() >= MAX_SESSION_TABS {
                    break;
                }
            }
        }
        self.session_tabs = deduped_tabs;
        if let Some(active) = self.session_active_tab
            && active >= self.session_tabs.len()
        {
            self.session_active_tab = if self.session_tabs.is_empty() {
                None
            } else {
                Some(self.session_tabs.len() - 1)
            };
        }
    }

    /// Resets preference fields to defaults while keeping recent file history intact.
    pub fn reset_defaults(&mut self) {
        let recent_files = std::mem::take(&mut self.recent_files);
        let recent_opened_at = std::mem::take(&mut self.recent_opened_at);
        let recent_folder = self.recent_folder.take();
        let session_tabs = std::mem::take(&mut self.session_tabs);
        let session_active_tab = self.session_active_tab.take();
        let window_state = self.window_state.take();
        *self = Self::default();
        self.recent_files = recent_files;
        self.recent_opened_at = recent_opened_at;
        self.recent_folder = recent_folder;
        self.session_tabs = session_tabs;
        self.session_active_tab = session_active_tab;
        self.window_state = window_state;
    }

    /// Moves or inserts `path` to the front of `recent_files` and caps at [`MAX_RECENT_FILES`].
    pub fn push_recent_file(&mut self, path: impl Into<PathBuf>) {
        let path = path.into();
        let key = path.to_string_lossy().into_owned();
        self.recent_files.retain(|p| p != &path);
        self.recent_files.insert(0, path);
        self.recent_files.truncate(MAX_RECENT_FILES);
        if let Ok(dur) = SystemTime::now().duration_since(UNIX_EPOCH) {
            self.recent_opened_at.insert(key, dur.as_secs());
        }
        self.recent_opened_at.retain(|k, _| {
            self.recent_files
                .iter()
                .any(|p| p.to_string_lossy() == k.as_str())
        });
    }

    /// Removes a single entry from `recent_files` and its recorded timestamp.
    pub fn remove_recent_file(&mut self, path: &Path) {
        self.recent_files.retain(|p| p != path);
        let key = path.to_string_lossy();
        self.recent_opened_at.remove(key.as_ref());
    }

    /// Removes all recent files.
    pub fn clear_recent_files(&mut self) {
        self.recent_files.clear();
        self.recent_opened_at.clear();
    }
}

/// Manages loading and saving [`AppConfig`].
#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    /// Creates a store backed by the OS-standard application config directory.
    pub fn new_default() -> Self {
        Self {
            path: default_config_path(),
        }
    }

    /// Creates a store targeting a specific file path (useful for tests).
    pub fn with_path(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Returns the backing config file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Loads config from disk; falls back to [`AppConfig::default`] when missing or malformed.
    pub fn load(&self) -> AppConfig {
        match fs::read_to_string(&self.path) {
            Ok(raw) => match serde_json::from_str::<AppConfig>(&raw) {
                Ok(mut cfg) => {
                    cfg.sanitize();
                    cfg
                }
                Err(err) => {
                    tracing::warn!("Invalid config at {:?}, using defaults: {}", self.path, err);
                    AppConfig::default()
                }
            },
            // First run: follow the OS language; a written config keeps the user's choice.
            Err(err) if err.kind() == ErrorKind::NotFound => AppConfig {
                locale: Locale::system_or_default(),
                ..AppConfig::default()
            },
            Err(_) => AppConfig::default(),
        }
    }

    /// Atomically saves config to disk via a temporary file + rename.
    pub fn save(&self, config: &AppConfig) -> anyhow::Result<()> {
        let mut sanitized = config.clone();
        sanitized.sanitize();

        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create config dir {:?}", parent))?;
        }

        let json =
            serde_json::to_string_pretty(&sanitized).context("Failed to serialize AppConfig")?;
        let tmp_path = self.path.with_extension("json.tmp");
        fs::write(&tmp_path, json)
            .with_context(|| format!("Failed to write temp config {:?}", tmp_path))?;

        if let Err(err) = fs::rename(&tmp_path, &self.path) {
            if self.path.exists() {
                let _ = fs::remove_file(&self.path);
                fs::rename(&tmp_path, &self.path)
                    .with_context(|| format!("Failed to replace config {:?}", self.path))?;
            } else {
                return Err(err).with_context(|| format!("Failed to save config {:?}", self.path));
            }
        }
        Ok(())
    }
}

/// Resolves the default configuration file path for Gmtext.
pub fn default_config_path() -> PathBuf {
    if let Some(dirs) = ProjectDirs::from("com", "gmtext", "Gmtext") {
        dirs.config_dir().join("config.json")
    } else {
        PathBuf::from("gmtext-config.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn config_roundtrip_and_sanitization() {
        let dir = tempdir().unwrap();
        let store = ConfigStore::with_path(dir.path().join("nested").join("config.json"));

        assert_eq!(
            store.load(),
            AppConfig {
                locale: Locale::system_or_default(),
                ..AppConfig::default()
            }
        );

        let mut cfg = AppConfig {
            locale: Locale::Ja,
            theme_mode: ThemePreference::Light,
            ui_style: UiStyle::Airbnb,
            font_size: 48.0,
            line_height: 5.0,
            mono_font_family: Some("Cascadia Code".into()),
            ui_font_family: None,
            word_wrap: true,
            show_line_numbers: false,
            sidebar_open: false,
            sidebar_width: 999.0,
            sync_scroll: false,
            default_md_mode: DefaultMdMode::Preview,
            load_remote_images: false,
            restore_session: false,
            hot_exit: false,
            edit_max_file_mb: 100,
            auto_close_brackets: false,
            tab_size: 3,
            insert_spaces: false,
            default_line_ending: DefaultLineEnding::Lf,
            trim_trailing_whitespace: true,
            ensure_final_newline: true,
            default_diff_layout: DefaultDiffLayout::Unified,
            close_to_tray: true,
            auto_check_updates: false,
            last_update_check: Some(123456),
            md_huge_threshold_mb: 999,
            md_max_width: 100,
            recent_files: vec![],
            recent_opened_at: HashMap::new(),
            recent_folder: Some(PathBuf::from("d:/notes")),
            session_tabs: vec![SessionTabState {
                path: PathBuf::from("d:/notes/a.md"),
                active_line: 42,
                view_mode: Some(DefaultMdMode::Preview),
            }],
            session_active_tab: Some(0),
            window_state: Some(WindowGeometry {
                x: 40.0,
                y: 50.0,
                width: 1400.0,
                height: 900.0,
                maximized: true,
            }),
        };
        cfg.push_recent_file("a.md");
        cfg.push_recent_file("b.txt");
        cfg.push_recent_file("a.md");

        store.save(&cfg).unwrap();
        let loaded = store.load();

        assert_eq!(loaded.locale, Locale::Ja);
        assert_eq!(loaded.theme_mode, ThemePreference::Light);
        assert_eq!(loaded.ui_style, UiStyle::Airbnb);
        assert_eq!(loaded.font_size, MAX_FONT_SIZE);
        assert_eq!(loaded.line_height, 2.2);
        assert_eq!(loaded.sidebar_width, 520.0);
        assert_eq!(loaded.default_md_mode, DefaultMdMode::Preview);
        assert_eq!(loaded.md_huge_threshold_mb, 128);
        assert_eq!(loaded.md_max_width, 600);
        assert!(!loaded.hot_exit);
        assert_eq!(loaded.edit_max_file_mb, 64);
        assert!(!loaded.auto_close_brackets);
        assert_eq!(loaded.tab_size, DEFAULT_TAB_SIZE);
        assert!(!loaded.insert_spaces);
        assert_eq!(loaded.default_line_ending, DefaultLineEnding::Lf);
        assert!(loaded.trim_trailing_whitespace);
        assert!(loaded.ensure_final_newline);
        assert_eq!(loaded.default_diff_layout, DefaultDiffLayout::Unified);
        assert!(loaded.word_wrap);
        assert!(!loaded.show_line_numbers);
        assert_eq!(
            loaded.recent_files,
            vec![PathBuf::from("a.md"), PathBuf::from("b.txt")]
        );
        assert!(loaded.recent_opened_at.contains_key("a.md"));
        assert!(loaded.recent_opened_at.contains_key("b.txt"));
    }

    #[test]
    fn new_install_defaults_word_wrap_on_and_explicit_off_is_preserved() {
        assert!(AppConfig::default().word_wrap);

        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        let store = ConfigStore::with_path(&path);

        assert!(store.load().word_wrap);

        fs::write(&path, r#"{"locale":"en","word_wrap":false}"#).unwrap();
        let loaded = store.load();
        assert_eq!(loaded.locale, Locale::En);
        assert!(!loaded.word_wrap);
        store.save(&loaded).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains("\"word_wrap\": false"));
        assert!(!store.load().word_wrap);

        fs::write(&path, r#"{"word_wrap":true,"font_size":15.0}"#).unwrap();
        let enabled = store.load();
        assert!(enabled.word_wrap);
        assert_eq!(enabled.font_size, 15.0);

        // `#[serde(default)]` fills a missing field from `AppConfig::default()`.
        // That is not a rewrite of an explicit `false`.
        fs::write(&path, r#"{"locale":"ja","font_size":16.0}"#).unwrap();
        let legacy = store.load();
        assert_eq!(legacy.locale, Locale::Ja);
        assert!(legacy.word_wrap);
        let untouched = fs::read_to_string(&path).unwrap();
        assert!(!untouched.contains("word_wrap"));
    }

    #[test]
    fn backward_compatible_legacy_json_loads_cleanly() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, r#"{"locale":"en","font_size":16.0}"#).unwrap();
        let store = ConfigStore::with_path(&path);
        let cfg = store.load();
        assert_eq!(cfg.locale, Locale::En);
        assert_eq!(cfg.font_size, 16.0);
        assert_eq!(cfg.ui_style, UiStyle::Notion);
        assert_eq!(cfg.default_md_mode, DefaultMdMode::Preview);
        assert!(!cfg.load_remote_images);
        assert!(cfg.restore_session);
        assert!(cfg.hot_exit);
        assert_eq!(cfg.edit_max_file_mb, DEFAULT_EDIT_MAX_MB);
        assert!(cfg.auto_close_brackets);
        assert_eq!(cfg.tab_size, DEFAULT_TAB_SIZE);
        assert!(cfg.insert_spaces);
        assert_eq!(cfg.default_line_ending, DefaultLineEnding::Auto);
        assert!(!cfg.trim_trailing_whitespace);
        assert!(!cfg.ensure_final_newline);
        assert_eq!(cfg.default_diff_layout, DefaultDiffLayout::SideBySide);
        assert!(!cfg.close_to_tray);
    }

    #[test]
    fn edit_preferences_are_sanitized() {
        let mut cfg = AppConfig {
            edit_max_file_mb: 0,
            tab_size: 7,
            ..AppConfig::default()
        };
        cfg.sanitize();
        assert_eq!(cfg.edit_max_file_mb, 1);
        assert_eq!(cfg.tab_size, DEFAULT_TAB_SIZE);

        cfg.edit_max_file_mb = 999;
        cfg.tab_size = 8;
        cfg.sanitize();
        assert_eq!(cfg.edit_max_file_mb, 64);
        assert_eq!(cfg.tab_size, 8);
    }

    #[test]
    fn legacy_color_scheme_values_migrate_to_notion() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        let store = ConfigStore::with_path(&path);

        for legacy in ["charcoal", "midnight", "paper", "something-new"] {
            fs::write(
                &path,
                format!(r#"{{"locale":"ja","font_size":17.0,"color_scheme":"{legacy}"}}"#),
            )
            .unwrap();
            let cfg = store.load();
            assert_eq!(cfg.ui_style, UiStyle::Notion, "legacy value {legacy}");
            assert_eq!(cfg.locale, Locale::Ja);
            assert_eq!(cfg.font_size, 17.0);
        }
    }

    #[test]
    fn malformed_ui_style_values_do_not_reset_other_preferences() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        let store = ConfigStore::with_path(&path);

        fs::write(
            &path,
            r#"{"locale":"en","font_size":15.0,"ui_style":["vercel"]}"#,
        )
        .unwrap();
        let cfg = store.load();
        assert_eq!(cfg.ui_style, UiStyle::Notion);
        assert_eq!(cfg.locale, Locale::En);
        assert_eq!(cfg.font_size, 15.0);
    }

    #[test]
    fn ui_style_accepts_new_names_and_space_x_alias() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        let store = ConfigStore::with_path(&path);

        for (raw, expected) in [
            ("notion", UiStyle::Notion),
            ("vercel", UiStyle::Vercel),
            ("airbnb", UiStyle::Airbnb),
            ("spacex", UiStyle::SpaceX),
            ("space-x", UiStyle::SpaceX),
        ] {
            fs::write(&path, format!(r#"{{"ui_style":"{raw}"}}"#)).unwrap();
            assert_eq!(store.load().ui_style, expected, "ui_style {raw}");
        }
    }

    #[test]
    fn ui_style_order_is_fixed() {
        assert_eq!(
            UiStyle::all(),
            &[
                UiStyle::Notion,
                UiStyle::Vercel,
                UiStyle::Airbnb,
                UiStyle::SpaceX,
            ]
        );
    }

    #[test]
    fn recent_files_capped_at_20() {
        let mut cfg = AppConfig::default();
        for i in 0..30 {
            cfg.push_recent_file(format!("file_{i}.txt"));
        }
        assert_eq!(cfg.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(cfg.recent_files[0], PathBuf::from("file_29.txt"));
        assert_eq!(cfg.recent_files[19], PathBuf::from("file_10.txt"));
    }

    #[test]
    fn remove_recent_file_clears_entry_and_timestamp() {
        let mut cfg = AppConfig::default();
        cfg.push_recent_file("first.txt");
        cfg.push_recent_file("second.rs");
        cfg.push_recent_file("third.log");

        cfg.remove_recent_file(Path::new("second.rs"));
        assert_eq!(
            cfg.recent_files,
            vec![PathBuf::from("third.log"), PathBuf::from("first.txt")]
        );
        assert!(!cfg.recent_opened_at.contains_key("second.rs"));
        assert!(cfg.recent_opened_at.contains_key("third.log"));
        assert!(cfg.recent_opened_at.contains_key("first.txt"));
    }

    #[test]
    fn corrupted_config_falls_back_to_default() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, "{ invalid json !!!").unwrap();
        let store = ConfigStore::with_path(&path);
        assert_eq!(store.load(), AppConfig::default());
    }
}
