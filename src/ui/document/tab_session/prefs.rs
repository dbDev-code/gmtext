//! Viewer preference snapshot derived from the app config.

use super::*;

/// Snapshot of user viewer preferences applied to a tab session.
#[derive(Debug, Clone, Copy)]
pub struct ViewerPrefs {
    pub font_size: f32,
    pub line_height: f32,
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    pub sync_scroll_enabled: bool,
    pub default_md_mode: DefaultMdMode,
    pub load_remote_images: bool,
    pub md_huge_threshold_mb: u64,
    pub md_max_width: u32,
    pub edit_max_file_mb: u64,
    pub auto_close_brackets: bool,
    pub tab_size: u8,
    pub insert_spaces: bool,
    pub default_line_ending: DefaultLineEnding,
    pub trim_trailing_whitespace: bool,
    pub ensure_final_newline: bool,
    pub locale: Locale,
}

impl ViewerPrefs {
    /// The one place that maps app settings onto what a tab actually reads.
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            font_size: config.font_size,
            line_height: config.line_height,
            word_wrap: config.word_wrap,
            show_line_numbers: config.show_line_numbers,
            sync_scroll_enabled: config.sync_scroll,
            default_md_mode: config.default_md_mode,
            load_remote_images: config.load_remote_images,
            md_huge_threshold_mb: config.md_huge_threshold_mb,
            md_max_width: config.md_max_width,
            edit_max_file_mb: config.edit_max_file_mb,
            auto_close_brackets: config.auto_close_brackets,
            tab_size: config.tab_size,
            insert_spaces: config.insert_spaces,
            default_line_ending: config.default_line_ending,
            trim_trailing_whitespace: config.trim_trailing_whitespace,
            ensure_final_newline: config.ensure_final_newline,
            locale: config.locale,
        }
    }

    pub(super) fn editor_prefs(self) -> crate::ui::document::editor_view::EditorPrefs {
        crate::ui::document::editor_view::EditorPrefs {
            font_size: self.font_size,
            line_height: self.line_height,
            word_wrap: self.word_wrap,
            show_line_numbers: self.show_line_numbers,
            auto_close_brackets: self.auto_close_brackets,
            tab_size: self.tab_size,
            insert_spaces: self.insert_spaces,
        }
    }

    pub(super) fn text_prefs(self) -> TextViewportPrefs {
        TextViewportPrefs {
            font_size: self.font_size,
            line_height_ratio: self.line_height,
            word_wrap: self.word_wrap,
            show_line_numbers: self.show_line_numbers,
            locale: self.locale,
        }
    }

    pub(super) fn markdown_prefs(self) -> MarkdownPrefs {
        MarkdownPrefs {
            font_size: self.font_size,
            line_height: self.line_height,
            max_width: self.md_max_width,
            locale: self.locale,
            load_remote_images: self.load_remote_images,
        }
    }
}
