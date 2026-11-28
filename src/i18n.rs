//! Internationalization (i18n) support for Gmtext.
//!
//! Provides compile-time checked static string tables for:
//! - Simplified Chinese (`zh-CN`)
//! - English (`en`)
//! - Japanese (`ja`)

use serde::{Deserialize, Serialize};

/// Supported UI locales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Locale {
    /// Simplified Chinese (`简体中文`)
    #[default]
    ZhCn,
    /// English (`English`)
    En,
    /// Japanese (`日本語`)
    Ja,
}

impl Locale {
    /// Returns all supported locales in cycle order.
    pub const fn all() -> &'static [Locale] {
        &[Locale::ZhCn, Locale::En, Locale::Ja]
    }

    /// Returns the BCP-47 language tag.
    pub const fn code(self) -> &'static str {
        match self {
            Locale::ZhCn => "zh-CN",
            Locale::En => "en",
            Locale::Ja => "ja",
        }
    }

    /// Returns the native display label for the locale switcher.
    pub const fn display_name(self) -> &'static str {
        match self {
            Locale::ZhCn => "简体中文",
            Locale::En => "English",
            Locale::Ja => "日本語",
        }
    }

    /// Returns the short badge shown in compact toolbar/status controls.
    pub const fn short_label(self) -> &'static str {
        match self {
            Locale::ZhCn => "中文",
            Locale::En => "EN",
            Locale::Ja => "日本語",
        }
    }

    /// Cycles to the next supported locale.
    pub const fn next(self) -> Self {
        match self {
            Locale::ZhCn => Locale::En,
            Locale::En => Locale::Ja,
            Locale::Ja => Locale::ZhCn,
        }
    }
}

/// Complete, strongly typed UI string bundle.
#[derive(Debug, Clone, Copy)]
pub struct Strings {
    pub app_name: &'static str,
    pub tagline: &'static str,

    // Actions & toolbar
    pub open_file: &'static str,
    pub open_folder: &'static str,
    pub close_tab: &'static str,
    pub reload_file: &'static str,
    pub toggle_sidebar: &'static str,
    pub toggle_wrap: &'static str,
    pub toggle_line_numbers: &'static str,
    pub toggle_sync_scroll: &'static str,
    pub zoom_in: &'static str,
    pub zoom_out: &'static str,
    pub zoom_reset: &'static str,
    pub switch_theme: &'static str,
    pub switch_language: &'static str,
    pub open_settings: &'static str,

    // Theme & color schemes
    pub theme_dark: &'static str,
    pub theme_light: &'static str,
    pub theme_system: &'static str,
    pub scheme_charcoal: &'static str,
    pub scheme_midnight: &'static str,
    pub scheme_paper: &'static str,

    // Markdown view modes
    pub mode_source: &'static str,
    pub mode_preview: &'static str,
    pub mode_split: &'static str,
    pub sync_scroll_on: &'static str,
    pub sync_scroll_off: &'static str,

    // Sidebar
    pub sidebar_files: &'static str,
    pub sidebar_outline: &'static str,
    pub sidebar_no_folder: &'static str,
    pub sidebar_open_folder_hint: &'static str,
    pub sidebar_no_headings: &'static str,
    pub sidebar_not_markdown: &'static str,

    // Welcome screen
    pub welcome_title: &'static str,
    pub welcome_subtitle: &'static str,
    pub welcome_drop_hint: &'static str,
    pub recent_files: &'static str,
    pub clear_recent: &'static str,
    pub no_recent_files: &'static str,
    pub shortcuts_title: &'static str,
    pub shortcut_open_file: &'static str,
    pub shortcut_search: &'static str,
    pub shortcut_goto_line: &'static str,
    pub shortcut_modes: &'static str,
    pub shortcut_wrap: &'static str,
    pub shortcut_sidebar: &'static str,
    pub shortcut_settings: &'static str,

    // Search & Goto line
    pub search_placeholder: &'static str,
    pub search_case_sensitive: &'static str,
    pub search_regex: &'static str,
    pub search_prev: &'static str,
    pub search_next: &'static str,
    pub search_close: &'static str,
    pub search_searching: &'static str,
    pub search_no_matches: &'static str,
    pub search_invalid_regex: &'static str,
    pub goto_line_title: &'static str,
    pub goto_line_placeholder: &'static str,
    pub goto_line_hint: &'static str,

    // Huge file & Markdown notices
    pub huge_md_notice: &'static str,
    pub huge_md_force_render: &'static str,
    pub md_parsing: &'static str,
    pub md_parse_error: &'static str,
    pub line_truncated_badge: &'static str,
    pub copied: &'static str,
    pub copy_code: &'static str,
    pub image_missing: &'static str,
    pub indexing_label: &'static str,
    pub indexed_label: &'static str,

    // Status bar & encoding picker
    pub status_line_col: &'static str,
    pub status_lines: &'static str,
    pub status_wrap_on: &'static str,
    pub status_wrap_off: &'static str,
    pub status_encoding_tip: &'static str,
    pub status_goto_tip: &'static str,
    pub status_ready: &'static str,
    pub status_copied_chars: &'static str,
    pub status_copy_capped: &'static str,
    pub encoding_picker_title: &'static str,

    // Settings modal
    pub settings_title: &'static str,
    pub settings_sec_appearance: &'static str,
    pub settings_sec_reading: &'static str,
    pub settings_sec_markdown: &'static str,
    pub settings_sec_data: &'static str,
    pub settings_theme_mode: &'static str,
    pub settings_theme_mode_desc: &'static str,
    pub settings_color_scheme: &'static str,
    pub settings_color_scheme_desc: &'static str,
    pub settings_language: &'static str,
    pub settings_language_desc: &'static str,
    pub settings_font_size: &'static str,
    pub settings_font_size_desc: &'static str,
    pub settings_line_height: &'static str,
    pub settings_line_height_desc: &'static str,
    pub settings_lh_compact: &'static str,
    pub settings_lh_comfortable: &'static str,
    pub settings_lh_relaxed: &'static str,
    pub settings_word_wrap: &'static str,
    pub settings_word_wrap_desc: &'static str,
    pub settings_line_numbers: &'static str,
    pub settings_line_numbers_desc: &'static str,
    pub settings_default_md_mode: &'static str,
    pub settings_default_md_mode_desc: &'static str,
    pub settings_sync_scroll: &'static str,
    pub settings_sync_scroll_desc: &'static str,
    pub settings_md_threshold: &'static str,
    pub settings_md_threshold_desc: &'static str,
    pub settings_md_width: &'static str,
    pub settings_md_width_desc: &'static str,
    pub settings_width_full: &'static str,
    pub settings_config_path: &'static str,
    pub settings_reset_defaults: &'static str,
    pub settings_reset_done: &'static str,
    pub settings_cleared_recent: &'static str,
    pub settings_close: &'static str,

    // Errors
    pub err_open_failed: &'static str,
}

static ZH_CN: Strings = Strings {
    app_name: "Gmtext",
    tagline: "高性能大文本与 Markdown 阅读器",

    open_file: "打开文件",
    open_folder: "打开文件夹",
    close_tab: "关闭标签",
    reload_file: "重新加载",
    toggle_sidebar: "切换侧栏 (Ctrl+B)",
    toggle_wrap: "自动换行 (Alt+Z)",
    toggle_line_numbers: "显示行号",
    toggle_sync_scroll: "同步滚动",
    zoom_in: "放大字体",
    zoom_out: "缩小字体",
    zoom_reset: "重置字号",
    switch_theme: "切换主题",
    switch_language: "切换语言",
    open_settings: "设置 (Ctrl+,)",

    theme_dark: "深色",
    theme_light: "浅色",
    theme_system: "跟随系统",
    scheme_charcoal: "炭黑 Slate",
    scheme_midnight: "午夜 Indigo",
    scheme_paper: "护眼纸感",

    mode_source: "源码",
    mode_preview: "预览",
    mode_split: "分栏",
    sync_scroll_on: "同步滚动: 开",
    sync_scroll_off: "同步滚动: 关",

    sidebar_files: "文件",
    sidebar_outline: "大纲",
    sidebar_no_folder: "尚未打开文件夹",
    sidebar_open_folder_hint: "点击下方按钮或拖入目录浏览文件",
    sidebar_no_headings: "当前文档没有标题",
    sidebar_not_markdown: "仅 Markdown 文档支持大纲视图",

    welcome_title: "欢迎使用 Gmtext",
    welcome_subtitle: "秒开 GB 级文本与日志 · 流畅 GFM Markdown 三模式阅览",
    welcome_drop_hint: "支持拖拽文件或文件夹到窗口任意位置打开",
    recent_files: "最近打开",
    clear_recent: "清空记录",
    no_recent_files: "暂无最近打开的文件",
    shortcuts_title: "常用快捷键",
    shortcut_open_file: "打开文件",
    shortcut_search: "文档内搜索",
    shortcut_goto_line: "跳转到行",
    shortcut_modes: "源码 / 预览 / 分栏",
    shortcut_wrap: "切换自动换行",
    shortcut_sidebar: "折叠 / 展开侧栏",
    shortcut_settings: "打开设置",

    search_placeholder: "搜索文本或正则表达式...",
    search_case_sensitive: "区分大小写",
    search_regex: "正则表达式",
    search_prev: "上一个 (Shift+F3)",
    search_next: "下一个 (F3)",
    search_close: "关闭 (Esc)",
    search_searching: "搜索中...",
    search_no_matches: "无匹配",
    search_invalid_regex: "正则无效",
    goto_line_title: "跳转到行号",
    goto_line_placeholder: "输入目标行号，按 Enter 跳转...",
    goto_line_hint: "支持范围",

    huge_md_notice: "该 Markdown 文件体积较大，为保证流畅已默认以源码模式打开。",
    huge_md_force_render: "渲染预览",
    md_parsing: "正在后台解析 Markdown...",
    md_parse_error: "Markdown 解析失败",
    line_truncated_badge: "[超长单行已截断显示 (>16KB)]",
    copied: "已复制",
    copy_code: "复制",
    image_missing: "无法加载本地图片",
    indexing_label: "索引中",
    indexed_label: "已索引",

    status_line_col: "行",
    status_lines: "总行数",
    status_wrap_on: "换行: 开",
    status_wrap_off: "换行: 关",
    status_encoding_tip: "点击选择文件编码",
    status_goto_tip: "点击跳转到指定行 (Ctrl+G)",
    status_ready: "就绪",
    status_copied_chars: "已复制选中内容",
    status_copy_capped: "选中内容超过 32MB，已按安全上限截断复制",
    encoding_picker_title: "选择文件编码",

    settings_title: "设置",
    settings_sec_appearance: "外观与语言",
    settings_sec_reading: "阅读与排版",
    settings_sec_markdown: "Markdown",
    settings_sec_data: "快捷键与数据",
    settings_theme_mode: "明暗模式",
    settings_theme_mode_desc: "选择深色、浅色或跟随操作系统外观",
    settings_color_scheme: "护眼配色风格",
    settings_color_scheme_desc: "柔化背景对比度，减少长时间阅读的视觉疲劳",
    settings_language: "界面语言",
    settings_language_desc: "支持简体中文、English、日本語实时切换",
    settings_font_size: "字体大小",
    settings_font_size_desc: "控制正文与 Markdown 预览的基础字号 (10 - 32 px)",
    settings_line_height: "行距倍率",
    settings_line_height_desc: "调整源码与预览段落的垂直呼吸感",
    settings_lh_compact: "紧凑 1.35",
    settings_lh_comfortable: "舒适 1.55",
    settings_lh_relaxed: "宽松 1.80",
    settings_word_wrap: "自动换行",
    settings_word_wrap_desc: "长行自动折行显示（超大文件建议关闭以获得最佳横向滚动性能）",
    settings_line_numbers: "显示行号",
    settings_line_numbers_desc: "在文本视图左侧显示行号槽",
    settings_default_md_mode: "Markdown 默认视图",
    settings_default_md_mode_desc: "打开常规大小 .md 文件时默认使用的阅读模式",
    settings_sync_scroll: "分栏双向同步滚动",
    settings_sync_scroll_desc: "分栏模式下源码与预览滚动自动互相定位",
    settings_md_threshold: "超大 Markdown 保护阈值",
    settings_md_threshold_desc: "超过该体积的 .md 文件将默认以源码模式秒开",
    settings_md_width: "预览最大阅读宽度",
    settings_md_width_desc: "限制 Markdown 预览正文列宽，提升长文聚焦体验",
    settings_width_full: "铺满",
    settings_config_path: "配置文件路径",
    settings_reset_defaults: "恢复默认设置",
    settings_reset_done: "已恢复默认设置",
    settings_cleared_recent: "已清空最近打开记录",
    settings_close: "完成",

    err_open_failed: "打开文件失败",
};

static EN: Strings = Strings {
    app_name: "Gmtext",
    tagline: "High-Performance Huge Text & Markdown Viewer",

    open_file: "Open File",
    open_folder: "Open Folder",
    close_tab: "Close Tab",
    reload_file: "Reload",
    toggle_sidebar: "Toggle Sidebar (Ctrl+B)",
    toggle_wrap: "Word Wrap (Alt+Z)",
    toggle_line_numbers: "Line Numbers",
    toggle_sync_scroll: "Sync Scroll",
    zoom_in: "Zoom In",
    zoom_out: "Zoom Out",
    zoom_reset: "Reset Zoom",
    switch_theme: "Theme",
    switch_language: "Language",
    open_settings: "Settings (Ctrl+,)",

    theme_dark: "Dark",
    theme_light: "Light",
    theme_system: "System",
    scheme_charcoal: "Charcoal",
    scheme_midnight: "Midnight",
    scheme_paper: "Paper",

    mode_source: "Source",
    mode_preview: "Preview",
    mode_split: "Split",
    sync_scroll_on: "Sync Scroll: On",
    sync_scroll_off: "Sync Scroll: Off",

    sidebar_files: "Files",
    sidebar_outline: "Outline",
    sidebar_no_folder: "No folder opened",
    sidebar_open_folder_hint: "Open a folder or drop one here to browse",
    sidebar_no_headings: "No headings in this document",
    sidebar_not_markdown: "Outline is available for Markdown documents",

    welcome_title: "Welcome to Gmtext",
    welcome_subtitle: "Instant GB-scale text viewing · Crisp GFM Markdown Source / Preview / Split",
    welcome_drop_hint: "Drag and drop files or folders anywhere to open",
    recent_files: "Recent Files",
    clear_recent: "Clear",
    no_recent_files: "No recent files yet",
    shortcuts_title: "Shortcuts",
    shortcut_open_file: "Open File",
    shortcut_search: "Find in File",
    shortcut_goto_line: "Go to Line",
    shortcut_modes: "Source / Preview / Split",
    shortcut_wrap: "Toggle Word Wrap",
    shortcut_sidebar: "Toggle Sidebar",
    shortcut_settings: "Open Settings",

    search_placeholder: "Find text or regex...",
    search_case_sensitive: "Match Case",
    search_regex: "Regular Expression",
    search_prev: "Previous (Shift+F3)",
    search_next: "Next (F3)",
    search_close: "Close (Esc)",
    search_searching: "Searching...",
    search_no_matches: "No matches",
    search_invalid_regex: "Invalid regex",
    goto_line_title: "Go to Line",
    goto_line_placeholder: "Enter line number and press Enter...",
    goto_line_hint: "Range",

    huge_md_notice: "Large Markdown file detected; opened in Source mode to stay responsive.",
    huge_md_force_render: "Render Preview",
    md_parsing: "Parsing Markdown in background...",
    md_parse_error: "Markdown parse error",
    line_truncated_badge: "[Long line truncated (>16KB)]",
    copied: "Copied",
    copy_code: "Copy",
    image_missing: "Image not found",
    indexing_label: "Indexing",
    indexed_label: "Indexed",

    status_line_col: "Ln",
    status_lines: "Lines",
    status_wrap_on: "Wrap: On",
    status_wrap_off: "Wrap: Off",
    status_encoding_tip: "Click to select encoding",
    status_goto_tip: "Click to jump to line (Ctrl+G)",
    status_ready: "Ready",
    status_copied_chars: "Selection copied",
    status_copy_capped: "Selection exceeded 32MB safety cap and was truncated",
    encoding_picker_title: "Select File Encoding",

    settings_title: "Settings",
    settings_sec_appearance: "Appearance & Language",
    settings_sec_reading: "Reading & Typography",
    settings_sec_markdown: "Markdown",
    settings_sec_data: "Shortcuts & Data",
    settings_theme_mode: "Appearance",
    settings_theme_mode_desc: "Choose Dark, Light, or follow OS appearance",
    settings_color_scheme: "Color Palette",
    settings_color_scheme_desc: "Soft calibrated contrast for long reading sessions",
    settings_language: "Interface Language",
    settings_language_desc: "Switch between Chinese, English, and Japanese live",
    settings_font_size: "Font Size",
    settings_font_size_desc: "Base size for text viewport and Markdown preview (10 - 32 px)",
    settings_line_height: "Line Height",
    settings_line_height_desc: "Vertical spacing ratio for lines and paragraphs",
    settings_lh_compact: "Compact 1.35",
    settings_lh_comfortable: "Comfortable 1.55",
    settings_lh_relaxed: "Relaxed 1.80",
    settings_word_wrap: "Word Wrap",
    settings_word_wrap_desc: "Wrap long lines automatically (off is fastest on huge files)",
    settings_line_numbers: "Line Numbers",
    settings_line_numbers_desc: "Display line number gutter on the left",
    settings_default_md_mode: "Default Markdown Mode",
    settings_default_md_mode_desc: "Initial view mode when opening normal Markdown files",
    settings_sync_scroll: "Sync Split Scroll",
    settings_sync_scroll_desc: "Keep Source and Preview panes synchronized while scrolling",
    settings_md_threshold: "Huge Markdown Threshold",
    settings_md_threshold_desc: "Markdown files above this size open in fast Source mode first",
    settings_md_width: "Preview Max Width",
    settings_md_width_desc: "Constrained reading column width for comfortable scanning",
    settings_width_full: "Full",
    settings_config_path: "Config File Path",
    settings_reset_defaults: "Reset to Defaults",
    settings_reset_done: "Settings reset to defaults",
    settings_cleared_recent: "Recent files cleared",
    settings_close: "Done",

    err_open_failed: "Failed to open file",
};

static JA: Strings = Strings {
    app_name: "Gmtext",
    tagline: "高速・大容量テキスト & Markdown ビューアー",

    open_file: "ファイルを開く",
    open_folder: "フォルダーを開く",
    close_tab: "タブを閉じる",
    reload_file: "再読み込み",
    toggle_sidebar: "サイドバー切替 (Ctrl+B)",
    toggle_wrap: "折り返し (Alt+Z)",
    toggle_line_numbers: "行番号",
    toggle_sync_scroll: "スクロール同期",
    zoom_in: "拡大",
    zoom_out: "縮小",
    zoom_reset: "サイズ初期化",
    switch_theme: "テーマ",
    switch_language: "言語",
    open_settings: "設定 (Ctrl+,)",

    theme_dark: "ダーク",
    theme_light: "ライト",
    theme_system: "システム",
    scheme_charcoal: "チャコール",
    scheme_midnight: "ミッドナイト",
    scheme_paper: "ペーパー",

    mode_source: "ソース",
    mode_preview: "プレビュー",
    mode_split: "分割",
    sync_scroll_on: "スクロール同期: オン",
    sync_scroll_off: "スクロール同期: オフ",

    sidebar_files: "ファイル",
    sidebar_outline: "アウトライン",
    sidebar_no_folder: "フォルダー未選択",
    sidebar_open_folder_hint: "フォルダーを開くかドロップして参照",
    sidebar_no_headings: "見出しが見つかりません",
    sidebar_not_markdown: "アウトラインは Markdown 文書のみ対応です",

    welcome_title: "Gmtext へようこそ",
    welcome_subtitle: "GB 級テキストの高速表示 · GFM Markdown ソース / プレビュー / 分割切替",
    welcome_drop_hint: "ファイルやフォルダーをウィンドウにドロップして開けます",
    recent_files: "最近開いたファイル",
    clear_recent: "履歴を消去",
    no_recent_files: "履歴はありません",
    shortcuts_title: "主なショートカット",
    shortcut_open_file: "ファイルを開く",
    shortcut_search: "検索",
    shortcut_goto_line: "指定行へ移動",
    shortcut_modes: "ソース / プレビュー / 分割",
    shortcut_wrap: "折り返し切替",
    shortcut_sidebar: "サイドバー切替",
    shortcut_settings: "設定を開く",

    search_placeholder: "テキストまたは正規表現を検索...",
    search_case_sensitive: "大文字・小文字を区別",
    search_regex: "正規表現",
    search_prev: "前へ (Shift+F3)",
    search_next: "次へ (F3)",
    search_close: "閉じる (Esc)",
    search_searching: "検索中...",
    search_no_matches: "一致なし",
    search_invalid_regex: "無効な正規表現",
    goto_line_title: "指定行へ移動",
    goto_line_placeholder: "行番号を入力して Enter を押してください...",
    goto_line_hint: "範囲",

    huge_md_notice: "大容量の Markdown ファイルのため、高速なソースモードで開きました。",
    huge_md_force_render: "プレビュー表示",
    md_parsing: "バックグラウンドで Markdown を解析中...",
    md_parse_error: "Markdown の解析に失敗しました",
    line_truncated_badge: "[長大行を省略表示 (>16KB)]",
    copied: "コピー済",
    copy_code: "コピー",
    image_missing: "画像を読み込めません",
    indexing_label: "索引作成中",
    indexed_label: "索引完了",

    status_line_col: "行",
    status_lines: "総行数",
    status_wrap_on: "折り返し: オン",
    status_wrap_off: "折り返し: オフ",
    status_encoding_tip: "クリックして文字コードを選択",
    status_goto_tip: "クリックして指定行へ移動 (Ctrl+G)",
    status_ready: "準備完了",
    status_copied_chars: "選択範囲をコピーしました",
    status_copy_capped: "32MB 上限を超えたため一部のみコピーしました",
    encoding_picker_title: "文字コードを選択",

    settings_title: "設定",
    settings_sec_appearance: "外観と言語",
    settings_sec_reading: "表示と組版",
    settings_sec_markdown: "Markdown",
    settings_sec_data: "ショートカットとデータ",
    settings_theme_mode: "テーマモード",
    settings_theme_mode_desc: "ダーク、ライト、または OS の外観に追従",
    settings_color_scheme: "カラーパレット",
    settings_color_scheme_desc: "長時間の閲覧に適した目に優しい配色",
    settings_language: "表示言語",
    settings_language_desc: "中国語・英語・日本語をリアルタイムに切り替え",
    settings_font_size: "フォントサイズ",
    settings_font_size_desc: "テキストと Markdown プレビューの基本サイズ (10 - 32 px)",
    settings_line_height: "行間倍率",
    settings_line_height_desc: "行や段落の垂直方向の間隔を調整",
    settings_lh_compact: "狭い 1.35",
    settings_lh_comfortable: "標準 1.55",
    settings_lh_relaxed: "広い 1.80",
    settings_word_wrap: "右端で折り返す",
    settings_word_wrap_desc: "長い行を自動折り返し（巨大ファイルではオフ推奨）",
    settings_line_numbers: "行番号を表示",
    settings_line_numbers_desc: "テキスト表示の左側に行番号を表示します",
    settings_default_md_mode: "Markdown の既定モード",
    settings_default_md_mode_desc: "通常サイズの .md ファイルを開いた時の初期表示",
    settings_sync_scroll: "分割スクロール同期",
    settings_sync_scroll_desc: "分割モードでソースとプレビューを連動させます",
    settings_md_threshold: "大容量 Markdown 保護しきい値",
    settings_md_threshold_desc: "このサイズを超える .md は高速なソースモードで開きます",
    settings_md_width: "プレビュー最大幅",
    settings_md_width_desc: "読みやすい文章カラムの最大幅を指定します",
    settings_width_full: "全幅",
    settings_config_path: "設定ファイルの場所",
    settings_reset_defaults: "初期設定に戻す",
    settings_reset_done: "設定を初期化しました",
    settings_cleared_recent: "最近の履歴を消去しました",
    settings_close: "完了",

    err_open_failed: "ファイルを開けませんでした",
};

/// Returns the static string table for the given locale.
pub const fn strings(locale: Locale) -> &'static Strings {
    match locale {
        Locale::ZhCn => &ZH_CN,
        Locale::En => &EN,
        Locale::Ja => &JA,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_locales_have_non_empty_strings() {
        for &locale in Locale::all() {
            let s = strings(locale);
            let fields = [
                s.app_name,
                s.tagline,
                s.open_file,
                s.open_folder,
                s.close_tab,
                s.reload_file,
                s.toggle_sidebar,
                s.toggle_wrap,
                s.toggle_line_numbers,
                s.toggle_sync_scroll,
                s.zoom_in,
                s.zoom_out,
                s.zoom_reset,
                s.switch_theme,
                s.switch_language,
                s.open_settings,
                s.theme_dark,
                s.theme_light,
                s.theme_system,
                s.scheme_charcoal,
                s.scheme_midnight,
                s.scheme_paper,
                s.mode_source,
                s.mode_preview,
                s.mode_split,
                s.sync_scroll_on,
                s.sync_scroll_off,
                s.sidebar_files,
                s.sidebar_outline,
                s.sidebar_no_folder,
                s.sidebar_open_folder_hint,
                s.sidebar_no_headings,
                s.sidebar_not_markdown,
                s.welcome_title,
                s.welcome_subtitle,
                s.welcome_drop_hint,
                s.recent_files,
                s.clear_recent,
                s.no_recent_files,
                s.shortcuts_title,
                s.shortcut_open_file,
                s.shortcut_search,
                s.shortcut_goto_line,
                s.shortcut_modes,
                s.shortcut_wrap,
                s.shortcut_sidebar,
                s.shortcut_settings,
                s.search_placeholder,
                s.search_case_sensitive,
                s.search_regex,
                s.search_prev,
                s.search_next,
                s.search_close,
                s.search_searching,
                s.search_no_matches,
                s.search_invalid_regex,
                s.goto_line_title,
                s.goto_line_placeholder,
                s.goto_line_hint,
                s.huge_md_notice,
                s.huge_md_force_render,
                s.md_parsing,
                s.md_parse_error,
                s.line_truncated_badge,
                s.copied,
                s.copy_code,
                s.image_missing,
                s.indexing_label,
                s.indexed_label,
                s.status_line_col,
                s.status_lines,
                s.status_wrap_on,
                s.status_wrap_off,
                s.status_encoding_tip,
                s.status_goto_tip,
                s.status_ready,
                s.status_copied_chars,
                s.status_copy_capped,
                s.encoding_picker_title,
                s.settings_title,
                s.settings_sec_appearance,
                s.settings_sec_reading,
                s.settings_sec_markdown,
                s.settings_sec_data,
                s.settings_theme_mode,
                s.settings_theme_mode_desc,
                s.settings_color_scheme,
                s.settings_color_scheme_desc,
                s.settings_language,
                s.settings_language_desc,
                s.settings_font_size,
                s.settings_font_size_desc,
                s.settings_line_height,
                s.settings_line_height_desc,
                s.settings_lh_compact,
                s.settings_lh_comfortable,
                s.settings_lh_relaxed,
                s.settings_word_wrap,
                s.settings_word_wrap_desc,
                s.settings_line_numbers,
                s.settings_line_numbers_desc,
                s.settings_default_md_mode,
                s.settings_default_md_mode_desc,
                s.settings_sync_scroll,
                s.settings_sync_scroll_desc,
                s.settings_md_threshold,
                s.settings_md_threshold_desc,
                s.settings_md_width,
                s.settings_md_width_desc,
                s.settings_width_full,
                s.settings_config_path,
                s.settings_reset_defaults,
                s.settings_reset_done,
                s.settings_cleared_recent,
                s.settings_close,
                s.err_open_failed,
            ];
            for (idx, val) in fields.iter().enumerate() {
                assert!(
                    !val.trim().is_empty(),
                    "Locale {:?} field #{} is empty",
                    locale,
                    idx
                );
            }
        }
    }

    #[test]
    fn locale_cycle_and_serde_roundtrip() {
        assert_eq!(Locale::ZhCn.next(), Locale::En);
        assert_eq!(Locale::En.next(), Locale::Ja);
        assert_eq!(Locale::Ja.next(), Locale::ZhCn);

        for &locale in Locale::all() {
            let json = serde_json::to_string(&locale).unwrap();
            let back: Locale = serde_json::from_str(&json).unwrap();
            assert_eq!(back, locale);
        }
    }
}
