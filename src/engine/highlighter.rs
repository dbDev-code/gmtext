//! Viewport-only LRU syntax highlighter using pure-Rust `syntect` + `two-face`.
//!
//! - Uses VSCode-like color palettes (`VisualStudioDarkPlus` / `Github`) from `two-face`.
//! - Recognizes filenames (`Dockerfile`, `Makefile`, `.env`, `Cargo.lock`, ...),
//!   extended aliases (`.mts`, `.jsonc`, `.mdx`, `.ps1`, ...), and first-line shebangs.
//! - Provides dedicated fast zero-regex log level & timestamp highlighting for `.log` files.
//! - Supports manual language switching via [`ViewportHighlighter::with_language_name`].

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, LazyLock};

use lru::LruCache;
use parking_lot::Mutex;
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Style, Theme};
use syntect::parsing::{SyntaxReference, SyntaxSet};
use two_face::theme::EmbeddedThemeName;

use crate::engine::document::Document;

const LINE_CACHE_CAP: usize = 2048;
const WARMUP_LOOKBACK_LINES: usize = 8;

static EMPTY_SPANS: LazyLock<Arc<Vec<LineSpan>>> = LazyLock::new(|| Arc::new(Vec::new()));

/// Lightweight syntax span decoupled from GPUI types for easy unit testing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineSpan {
    pub byte_range: Range<usize>,
    /// Packed `0xRRGGBB` color.
    pub rgb: u32,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Debug, Clone, Copy)]
enum HighlightMode {
    PlainText,
    Log,
    Syntect(&'static SyntaxReference),
}

struct SyntaxAssets {
    syntaxes: SyntaxSet,
    dark_theme: Theme,
    light_theme: Theme,
    language_names: Vec<String>,
}

static SYNTAX_ASSETS: LazyLock<SyntaxAssets> = LazyLock::new(|| {
    let syntaxes = two_face::syntax::extra_newlines();
    let themes = two_face::theme::extra();
    #[allow(deprecated)]
    let dark_theme = themes.get(EmbeddedThemeName::VisualStudioDarkPlus).clone();
    let light_theme = themes.get(EmbeddedThemeName::Github).clone();

    let mut names = BTreeSet::new();
    for syntax in syntaxes.syntaxes() {
        let name = syntax.name.trim();
        if !name.is_empty() && !name.eq_ignore_ascii_case("Plain Text") {
            names.insert(name.to_string());
        }
    }
    let mut language_names = vec!["Plain Text".to_string(), "Log".to_string()];
    language_names.extend(names);

    SyntaxAssets {
        syntaxes,
        dark_theme,
        light_theme,
        language_names,
    }
});

type LineHighlightCache = LruCache<(usize, bool), Arc<Vec<LineSpan>>>;

/// Per-document viewport syntax highlighter with LRU line cache.
pub struct ViewportHighlighter {
    mode: HighlightMode,
    cache: Mutex<LineHighlightCache>,
}

impl std::fmt::Debug for ViewportHighlighter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewportHighlighter")
            .field("language", &self.language_name())
            .finish()
    }
}

impl ViewportHighlighter {
    /// Creates a highlighter matched to `path` and optional first-line content (shebang / XML).
    pub fn for_document(doc: &Document) -> Self {
        let first_line = doc.read_line(0).map(|l| l.text);
        Self::detect(doc.path(), first_line.as_deref())
    }

    /// Creates a highlighter matched to `path` (extension/filename only).
    pub fn for_path(path: &Path) -> Self {
        Self::detect(path, None)
    }

    /// Creates a highlighter explicitly set to a language display name (`"Plain Text"`, `"Log"`,
    /// or any syntax name/token supported by `two-face`).
    pub fn with_language_name(name: &str) -> Self {
        let trimmed = name.trim();
        let mode = if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("plain text") {
            HighlightMode::PlainText
        } else if trimmed.eq_ignore_ascii_case("log") {
            HighlightMode::Log
        } else {
            let assets = &*SYNTAX_ASSETS;
            assets
                .syntaxes
                .find_syntax_by_name(trimmed)
                .or_else(|| {
                    assets
                        .syntaxes
                        .syntaxes()
                        .iter()
                        .find(|s| s.name.eq_ignore_ascii_case(trimmed))
                })
                .or_else(|| assets.syntaxes.find_syntax_by_token(trimmed))
                .filter(|s| !s.name.eq_ignore_ascii_case("Plain Text"))
                .map(HighlightMode::Syntect)
                .unwrap_or(HighlightMode::PlainText)
        };
        Self {
            mode,
            cache: Mutex::new(LruCache::new(NonZeroUsize::new(LINE_CACHE_CAP).unwrap())),
        }
    }

    /// Lists all selectable syntax language names (cached, `Plain Text` and `Log` first).
    pub fn available_languages() -> &'static [String] {
        &SYNTAX_ASSETS.language_names
    }

    fn detect(path: &Path, first_line: Option<&str>) -> Self {
        let assets = &*SYNTAX_ASSETS;
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let mode = if ext == "log" {
            HighlightMode::Log
        } else if ext == "txt" {
            HighlightMode::PlainText
        } else if let Some(syntax) = detect_by_filename(&file_name, &assets.syntaxes) {
            HighlightMode::Syntect(syntax)
        } else if !ext.is_empty() {
            let mapped = map_extension_alias(&ext);
            assets
                .syntaxes
                .find_syntax_by_extension(mapped)
                .or_else(|| assets.syntaxes.find_syntax_by_token(mapped))
                .or_else(|| assets.syntaxes.find_syntax_by_extension(&ext))
                .or_else(|| assets.syntaxes.find_syntax_by_token(&ext))
                .filter(|s| !s.name.eq_ignore_ascii_case("Plain Text"))
                .map(HighlightMode::Syntect)
                .unwrap_or(HighlightMode::PlainText)
        } else if let Some(line0) = first_line {
            detect_by_first_line(line0, &assets.syntaxes)
                .map(HighlightMode::Syntect)
                .unwrap_or(HighlightMode::PlainText)
        } else {
            HighlightMode::PlainText
        };

        Self {
            mode,
            cache: Mutex::new(LruCache::new(NonZeroUsize::new(LINE_CACHE_CAP).unwrap())),
        }
    }

    /// Returns the human-readable language label shown in the status bar.
    pub fn language_name(&self) -> &'static str {
        match self.mode {
            HighlightMode::PlainText => "Plain Text",
            HighlightMode::Log => "Log",
            HighlightMode::Syntect(s) => s.name.as_str(),
        }
    }

    /// Returns whether syntax or log highlighting is active for this file.
    pub fn is_active(&self) -> bool {
        !matches!(self.mode, HighlightMode::PlainText)
    }

    /// Returns whether `line_idx` already has a cached span slice (always `true` for `PlainText`).
    pub fn is_cached(&self, line_idx: usize, is_dark: bool) -> bool {
        match self.mode {
            HighlightMode::PlainText => true,
            HighlightMode::Log | HighlightMode::Syntect(_) => {
                self.cache.lock().contains(&(line_idx, is_dark))
            }
        }
    }

    /// Highlights `line_idx` (`line_text`) on demand, caching the result in an LRU cache.
    pub fn highlight_line(
        &self,
        doc: &Document,
        line_idx: usize,
        line_text: &str,
        is_dark: bool,
    ) -> Arc<Vec<LineSpan>> {
        if line_text.is_empty() || line_text.len() > 8 * 1024 {
            return Arc::clone(&EMPTY_SPANS);
        }

        let syntax = match self.mode {
            HighlightMode::PlainText => return Arc::clone(&EMPTY_SPANS),
            HighlightMode::Log => {
                if let Some(cached) = self.cache.lock().get(&(line_idx, is_dark)) {
                    return Arc::clone(cached);
                }
                let arc = Arc::new(highlight_log_line(line_text, is_dark));
                self.cache.lock().put((line_idx, is_dark), Arc::clone(&arc));
                return arc;
            }
            HighlightMode::Syntect(syntax) => syntax,
        };

        if let Some(cached) = self.cache.lock().get(&(line_idx, is_dark)) {
            return Arc::clone(cached);
        }

        let assets = &*SYNTAX_ASSETS;
        let theme = if is_dark {
            &assets.dark_theme
        } else {
            &assets.light_theme
        };
        let mut hl = HighlightLines::new(syntax, theme);

        let warmup_start = line_idx.saturating_sub(WARMUP_LOOKBACK_LINES);
        for prev_idx in warmup_start..line_idx {
            if let Some(prev) = doc.read_line(prev_idx)
                && prev.text.len() <= 8 * 1024
            {
                let _ = hl.highlight_line(&prev.text, &assets.syntaxes);
            }
        }

        let spans = match hl.highlight_line(line_text, &assets.syntaxes) {
            Ok(ranges) => convert_styles(line_text, &ranges),
            Err(_) => Vec::new(),
        };

        let arc = Arc::new(spans);
        self.cache.lock().put((line_idx, is_dark), Arc::clone(&arc));
        arc
    }

    /// Pre-highlights an entire visible line range with a single `HighlightLines` pass,
    /// avoiding O(N * lookback) redundant re-parses when scrolling uncached blocks.
    pub fn highlight_range(&self, doc: &Document, range: Range<usize>, is_dark: bool) {
        if range.is_empty() {
            return;
        }
        match self.mode {
            HighlightMode::PlainText => {}
            HighlightMode::Log => {
                let mut missing = Vec::new();
                {
                    let guard = self.cache.lock();
                    for line_idx in range {
                        if !guard.contains(&(line_idx, is_dark)) {
                            missing.push(line_idx);
                        }
                    }
                }
                if missing.is_empty() {
                    return;
                }
                let mut computed = Vec::with_capacity(missing.len());
                for line_idx in missing {
                    let spans = match doc.read_line(line_idx) {
                        Some(line) if !line.text.is_empty() && line.text.len() <= 8 * 1024 => {
                            Arc::new(highlight_log_line(&line.text, is_dark))
                        }
                        _ => Arc::clone(&EMPTY_SPANS),
                    };
                    computed.push((line_idx, spans));
                }
                let mut guard = self.cache.lock();
                for (line_idx, spans) in computed {
                    guard.put((line_idx, is_dark), spans);
                }
            }
            HighlightMode::Syntect(syntax) => {
                let (first_missing, last_missing) = {
                    let guard = self.cache.lock();
                    let mut first = None;
                    let mut last = 0usize;
                    for ix in range {
                        if !guard.contains(&(ix, is_dark)) {
                            if first.is_none() {
                                first = Some(ix);
                            }
                            last = ix;
                        }
                    }
                    let Some(first_ix) = first else {
                        return;
                    };
                    (first_ix, last)
                };

                let assets = &*SYNTAX_ASSETS;
                let theme = if is_dark {
                    &assets.dark_theme
                } else {
                    &assets.light_theme
                };
                let mut hl = HighlightLines::new(syntax, theme);

                let warmup_start = first_missing.saturating_sub(WARMUP_LOOKBACK_LINES);
                for prev_idx in warmup_start..first_missing {
                    if let Some(prev) = doc.read_line(prev_idx)
                        && prev.text.len() <= 8 * 1024
                    {
                        let _ = hl.highlight_line(&prev.text, &assets.syntaxes);
                    }
                }

                let mut computed: Vec<(usize, Arc<Vec<LineSpan>>)> =
                    Vec::with_capacity(last_missing - first_missing + 1);
                for line_idx in first_missing..=last_missing {
                    let spans = match doc.read_line(line_idx) {
                        Some(line) if !line.text.is_empty() && line.text.len() <= 8 * 1024 => {
                            match hl.highlight_line(&line.text, &assets.syntaxes) {
                                Ok(ranges) => Arc::new(convert_styles(&line.text, &ranges)),
                                Err(_) => Arc::clone(&EMPTY_SPANS),
                            }
                        }
                        _ => Arc::clone(&EMPTY_SPANS),
                    };
                    computed.push((line_idx, spans));
                }

                let mut guard = self.cache.lock();
                for (line_idx, spans) in computed {
                    guard.put((line_idx, is_dark), spans);
                }
            }
        }
    }

    /// Highlights an in-memory sequence of lines (`\n`-free strings), carrying parser state across lines.
    pub fn highlight_lines(&self, lines: &[&str], is_dark: bool) -> Vec<Vec<LineSpan>> {
        const MAX_LINE_BYTES: usize = 4096;
        match self.mode {
            HighlightMode::PlainText => vec![Vec::new(); lines.len()],
            HighlightMode::Log => lines
                .iter()
                .map(|line| {
                    if line.len() > MAX_LINE_BYTES {
                        Vec::new()
                    } else {
                        highlight_log_line(line, is_dark)
                    }
                })
                .collect(),
            HighlightMode::Syntect(syntax) => {
                let assets = &*SYNTAX_ASSETS;
                let theme = if is_dark {
                    &assets.dark_theme
                } else {
                    &assets.light_theme
                };
                let mut hl = HighlightLines::new(syntax, theme);
                lines
                    .iter()
                    .map(|line| {
                        if line.is_empty() || line.len() > MAX_LINE_BYTES {
                            Vec::new()
                        } else {
                            match hl.highlight_line(line, &assets.syntaxes) {
                                Ok(ranges) => convert_styles(line, &ranges),
                                Err(_) => Vec::new(),
                            }
                        }
                    })
                    .collect()
            }
        }
    }

    /// Clears cached line spans (e.g., after encoding change).
    pub fn clear_cache(&self) {
        self.cache.lock().clear();
    }
}

fn map_extension_alias(ext: &str) -> &str {
    match ext {
        "mts" | "cts" => "ts",
        "mjs" | "cjs" => "js",
        "jsonc" | "json5" | "jsonl" | "ndjson" => "json",
        "mdx" => "md",
        "cfg" | "conf" | "properties" => "ini",
        "ps1" | "psm1" | "psd1" => "ps1",
        "vue" | "svelte" => "html",
        "hcl" | "tf" => "tf",
        "yml" => "yaml",
        _ => ext,
    }
}

fn find_syntax<'a>(syntaxes: &'a SyntaxSet, tokens: &[&str]) -> Option<&'a SyntaxReference> {
    for tok in tokens {
        if let Some(s) = syntaxes
            .find_syntax_by_name(tok)
            .or_else(|| syntaxes.find_syntax_by_extension(tok))
            .or_else(|| syntaxes.find_syntax_by_token(tok))
            && !s.name.eq_ignore_ascii_case("Plain Text")
        {
            return Some(s);
        }
    }
    None
}

fn detect_by_filename<'a>(
    lower_name: &str,
    syntaxes: &'a SyntaxSet,
) -> Option<&'a SyntaxReference> {
    if lower_name == ".env" || lower_name.starts_with(".env.") {
        return find_syntax(syntaxes, &["Bourne Again Shell (bash)", "sh", "ini"]);
    }
    match lower_name {
        "makefile" | "gnumakefile" => find_syntax(syntaxes, &["Makefile", "makefile"]),
        "dockerfile" | "containerfile" => find_syntax(syntaxes, &["Dockerfile", "dockerfile"]),
        "cmakelists.txt" => find_syntax(syntaxes, &["CMake", "cmake"]),
        "cargo.lock" | "poetry.lock" => find_syntax(syntaxes, &["TOML", "toml"]),
        "gemfile" | "rakefile" | "vagrantfile" => find_syntax(syntaxes, &["Ruby", "rb"]),
        "jenkinsfile" => find_syntax(syntaxes, &["Groovy", "groovy"]),
        ".editorconfig" => find_syntax(syntaxes, &["INI", "ini"]),
        ".bashrc" | ".zshrc" | ".profile" | ".bash_profile" | ".zprofile" => {
            find_syntax(syntaxes, &["Bourne Again Shell (bash)", "sh"])
        }
        _ => None,
    }
}

fn detect_by_first_line<'a>(line0: &str, syntaxes: &'a SyntaxSet) -> Option<&'a SyntaxReference> {
    let trimmed = line0.trim();
    if let Some(shebang) = trimmed.strip_prefix("#!") {
        let lower = shebang.to_ascii_lowercase();
        let interp = if lower.contains("python") {
            &["Python", "py"][..]
        } else if lower.contains("node") || lower.contains("deno") || lower.contains("bun") {
            &["JavaScript", "js"][..]
        } else if lower.contains("bash")
            || lower.contains("zsh")
            || lower.ends_with("/sh")
            || lower.contains(" sh")
        {
            &["Bourne Again Shell (bash)", "sh"][..]
        } else if lower.contains("pwsh") || lower.contains("powershell") {
            &["PowerShell", "ps1"][..]
        } else if lower.contains("ruby") {
            &["Ruby", "rb"][..]
        } else if lower.contains("perl") {
            &["Perl", "pl"][..]
        } else if lower.contains("php") {
            &["PHP", "php"][..]
        } else if lower.contains("lua") {
            &["Lua", "lua"][..]
        } else {
            &[][..]
        };
        if !interp.is_empty() {
            return find_syntax(syntaxes, interp);
        }
    }
    if trimmed.starts_with("<?xml") {
        return find_syntax(syntaxes, &["XML", "xml"]);
    }
    if trimmed.starts_with("<!DOCTYPE html")
        || trimmed.starts_with("<!doctype html")
        || trimmed.starts_with("<html")
    {
        return find_syntax(syntaxes, &["HTML", "html"]);
    }
    if (trimmed.starts_with('{') && trimmed.ends_with('}'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']'))
        || trimmed == "{"
    {
        return find_syntax(syntaxes, &["JSON", "json"]);
    }
    None
}

/// Highlights timestamps, log levels (`ERROR`/`WARN`/`INFO`/`DEBUG`), and `[tag]` tokens in a log line.
pub fn highlight_log_line(line: &str, is_dark: bool) -> Vec<LineSpan> {
    let mut spans = Vec::new();
    let bytes = line.as_bytes();
    let len = bytes.len();
    if len == 0 {
        return spans;
    }

    let ts_rgb = if is_dark { 0x4ec9b0 } else { 0x0f766e };
    let err_rgb = if is_dark { 0xf87171 } else { 0xdc2626 };
    let warn_rgb = if is_dark { 0xfbbf24 } else { 0xd97706 };
    let info_rgb = if is_dark { 0x60a5fa } else { 0x2563eb };
    let debug_rgb = if is_dark { 0x9ca3af } else { 0x6b7280 };
    let tag_rgb = if is_dark { 0xc084fc } else { 0x7e22ce };

    let mut i = 0usize;
    // Detect leading ISO-8601 or YYYY-MM-DD HH:MM:SS timestamp.
    if len >= 19
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[2].is_ascii_digit()
        && bytes[3].is_ascii_digit()
        && (bytes[4] == b'-' || bytes[4] == b'/')
    {
        let mut end = 0;
        while end < len
            && end < 36
            && (bytes[end].is_ascii_digit()
                || matches!(
                    bytes[end],
                    b'-' | b'/' | b':' | b'.' | b',' | b'T' | b'Z' | b'+' | b' '
                ))
        {
            end += 1;
        }
        while end > 0 && bytes[end - 1] == b' ' {
            end -= 1;
        }
        if end >= 10 && line.is_char_boundary(end) {
            spans.push(LineSpan {
                byte_range: 0..end,
                rgb: ts_rgb,
                bold: false,
                italic: false,
            });
            i = end;
        }
    }

    while i < len {
        let b = bytes[i];
        if b == b'['
            && let Some(rel_end) = bytes[i + 1..].iter().position(|&c| c == b']')
        {
            let end = i + 1 + rel_end + 1;
            if end - i <= 40 && line.is_char_boundary(i) && line.is_char_boundary(end) {
                let inner = line[i + 1..end - 1].trim();
                let (rgb, bold) =
                    match log_level_color(inner, err_rgb, warn_rgb, info_rgb, debug_rgb) {
                        Some((c, bd)) => (c, bd),
                        None => (tag_rgb, false),
                    };
                spans.push(LineSpan {
                    byte_range: i..end,
                    rgb,
                    bold,
                    italic: false,
                });
                i = end;
                continue;
            }
        }

        if b.is_ascii_alphabetic() {
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_';
            let mut end = i + 1;
            while end < len && bytes[end].is_ascii_alphabetic() {
                end += 1;
            }
            let next_ok = end == len || !bytes[end].is_ascii_alphanumeric() && bytes[end] != b'_';
            if prev_ok && next_ok && end - i <= 10 {
                let word = &line[i..end];
                if let Some((rgb, bold)) =
                    log_level_color(word, err_rgb, warn_rgb, info_rgb, debug_rgb)
                {
                    spans.push(LineSpan {
                        byte_range: i..end,
                        rgb,
                        bold,
                        italic: false,
                    });
                }
            }
            i = end;
            continue;
        }

        // Advance safely over multi-byte UTF-8 characters.
        if b < 0x80 {
            i += 1;
        } else if let Some(ch) = line[i..].chars().next() {
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    spans
}

fn log_level_color(
    token: &str,
    err_rgb: u32,
    warn_rgb: u32,
    info_rgb: u32,
    debug_rgb: u32,
) -> Option<(u32, bool)> {
    match token.to_ascii_uppercase().as_str() {
        "ERROR" | "ERR" | "FATAL" | "CRITICAL" | "CRIT" | "PANIC" | "SEVERE" => {
            Some((err_rgb, true))
        }
        "WARN" | "WARNING" => Some((warn_rgb, true)),
        "INFO" | "NOTICE" => Some((info_rgb, true)),
        "DEBUG" | "TRACE" => Some((debug_rgb, false)),
        _ => None,
    }
}

/// Highlights a complete Markdown fenced code block (`lang` + `code`).
pub fn highlight_code_block(lang: Option<&str>, code: &str, is_dark: bool) -> Vec<LineSpan> {
    let assets = &*SYNTAX_ASSETS;
    let syntax = lang
        .and_then(|token| {
            let clean = token.split_whitespace().next().unwrap_or("");
            let clean_lower = clean.to_ascii_lowercase();
            let mapped = map_extension_alias(&clean_lower);
            assets
                .syntaxes
                .find_syntax_by_token(mapped)
                .or_else(|| assets.syntaxes.find_syntax_by_token(clean))
        })
        .unwrap_or_else(|| assets.syntaxes.find_syntax_plain_text());

    if syntax.name.eq_ignore_ascii_case("Plain Text") || code.len() > 256 * 1024 {
        return Vec::new();
    }

    let theme = if is_dark {
        &assets.dark_theme
    } else {
        &assets.light_theme
    };
    let mut hl = HighlightLines::new(syntax, theme);
    let mut all_spans = Vec::new();
    let mut offset = 0usize;

    for segment in code.split_inclusive('\n') {
        if let Ok(ranges) = hl.highlight_line(segment, &assets.syntaxes) {
            let mut local = convert_styles(segment, &ranges);
            for span in &mut local {
                span.byte_range.start += offset;
                span.byte_range.end += offset;
            }
            all_spans.extend(local);
        }
        offset += segment.len();
    }
    all_spans
}

fn convert_styles(line: &str, styles: &[(Style, &str)]) -> Vec<LineSpan> {
    let mut out = Vec::with_capacity(styles.len());
    let mut pos = 0usize;
    for (style, text) in styles {
        let len = text.len();
        if len > 0 && pos + len <= line.len() {
            let fg = style.foreground;
            let rgb = ((fg.r as u32) << 16) | ((fg.g as u32) << 8) | (fg.b as u32);
            out.push(LineSpan {
                byte_range: pos..pos + len,
                rgb,
                bold: style.font_style.contains(FontStyle::BOLD),
                italic: style.font_style.contains(FontStyle::ITALIC),
            });
        }
        pos += len;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_rust_line_and_code_block() {
        let doc = Document::from_bytes("main.rs", b"fn main() {\n    let x = 42;\n}\n".to_vec());
        let hl = ViewportHighlighter::for_document(&doc);
        assert!(hl.is_active());
        assert_eq!(hl.language_name(), "Rust");

        let spans = hl.highlight_line(&doc, 1, "    let x = 42;", true);
        assert!(!spans.is_empty());

        let hl2 = ViewportHighlighter::for_path(doc.path());
        hl2.highlight_range(&doc, 0..3, true);
        assert!(
            !hl2.highlight_line(&doc, 1, "    let x = 42;", true)
                .is_empty()
        );

        let block_spans = highlight_code_block(Some("rust"), "let a = \"hi\";\n", true);
        assert!(!block_spans.is_empty());
    }

    #[test]
    fn detects_special_filenames_aliases_shebang_and_logs() {
        let dockerfile = ViewportHighlighter::for_path(Path::new("Dockerfile"));
        assert!(dockerfile.is_active());

        let makefile = ViewportHighlighter::for_path(Path::new("Makefile"));
        assert!(makefile.is_active());

        let env_file = ViewportHighlighter::for_path(Path::new(".env.local"));
        assert!(env_file.is_active());

        let mts = ViewportHighlighter::for_path(Path::new("index.mts"));
        assert!(mts.is_active());

        let jsonc = ViewportHighlighter::for_path(Path::new("settings.jsonc"));
        assert!(jsonc.is_active());

        let py_script = Document::from_bytes(
            "run_task",
            b"#!/usr/bin/env python3\nprint('ok')\n".to_vec(),
        );
        let py_hl = ViewportHighlighter::for_document(&py_script);
        assert_eq!(py_hl.language_name(), "Python");

        let log_doc = Document::from_bytes(
            "app.log",
            b"2026-11-28 23:00:00 [ERROR] database connection failed\n".to_vec(),
        );
        let log_hl = ViewportHighlighter::for_document(&log_doc);
        assert_eq!(log_hl.language_name(), "Log");
        let log_spans = log_hl.highlight_line(
            &log_doc,
            0,
            "2026-11-28 23:00:00 [ERROR] database connection failed",
            true,
        );
        assert!(log_spans.len() >= 2);
    }

    #[test]
    fn manual_language_override_and_catalog_work() {
        let langs = ViewportHighlighter::available_languages();
        assert_eq!(langs[0], "Plain Text");
        assert_eq!(langs[1], "Log");
        assert!(langs.iter().any(|l| l == "Rust"));

        let rust_hl = ViewportHighlighter::with_language_name("Rust");
        assert_eq!(rust_hl.language_name(), "Rust");

        let plain_hl = ViewportHighlighter::with_language_name("Plain Text");
        assert!(!plain_hl.is_active());
    }

    #[test]
    fn highlight_range_caches_blank_and_oversized_lines() {
        let mut long_line = "a".repeat(9000);
        long_line.push('\n');
        let content = format!("# Title\n\n{long_line}end\n");

        let md_doc = Document::from_bytes("notes.md", content.as_bytes().to_vec());
        let md_hl = ViewportHighlighter::for_document(&md_doc);
        md_hl.highlight_range(&md_doc, 0..md_doc.total_lines(), true);
        for ix in 0..md_doc.total_lines() {
            assert!(
                md_hl.is_cached(ix, true),
                "syntax line {ix} should be cached even when blank or oversized"
            );
        }

        let log_doc = Document::from_bytes("app.log", content.into_bytes());
        let log_hl = ViewportHighlighter::for_document(&log_doc);
        log_hl.highlight_range(&log_doc, 0..log_doc.total_lines(), false);
        for ix in 0..log_doc.total_lines() {
            assert!(
                log_hl.is_cached(ix, false),
                "log line {ix} should be cached even when blank or oversized"
            );
        }
    }

    #[test]
    fn highlight_lines_handles_multiline_code_and_oversized_lines() {
        let hl = ViewportHighlighter::for_path(Path::new("main.rs"));
        let long = "x".repeat(5000);
        let spans = hl.highlight_lines(&["fn main() {", "    let x = 42;", &long, "}"], true);
        assert_eq!(spans.len(), 4);
        assert!(!spans[0].is_empty());
        assert!(!spans[1].is_empty());
        assert!(spans[2].is_empty());
    }
}
