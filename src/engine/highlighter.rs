//! Viewport-only LRU syntax highlighter using pure-Rust `syntect` + `two-face`.
//!
//! Highlights only the lines visible in the viewport (with a small lookback warm-up
//! for multi-line constructs) so 100 MB+ source/log files stay fast with zero startup lag.

use std::num::NonZeroUsize;
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, LazyLock};

use lru::LruCache;
use parking_lot::Mutex;
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Style, Theme, ThemeSet};
use syntect::parsing::{SyntaxReference, SyntaxSet};

use crate::engine::document::Document;

const LINE_CACHE_CAP: usize = 2048;
const WARMUP_LOOKBACK_LINES: usize = 8;

/// Lightweight syntax span decoupled from GPUI types for easy unit testing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineSpan {
    pub byte_range: Range<usize>,
    /// Packed `0xRRGGBB` color.
    pub rgb: u32,
    pub bold: bool,
    pub italic: bool,
}

struct SyntaxAssets {
    syntaxes: SyntaxSet,
    dark_theme: Theme,
    light_theme: Theme,
}

static SYNTAX_ASSETS: LazyLock<SyntaxAssets> = LazyLock::new(|| {
    let syntaxes = two_face::syntax::extra_newlines();
    let themes = ThemeSet::load_defaults();
    let dark_theme = themes
        .themes
        .get("base16-ocean.dark")
        .or_else(|| themes.themes.values().next())
        .cloned()
        .expect("syntect default themes should not be empty");
    let light_theme = themes
        .themes
        .get("InspiredGitHub")
        .or_else(|| themes.themes.get("base16-ocean.light"))
        .or_else(|| themes.themes.values().next())
        .cloned()
        .expect("syntect default themes should not be empty");
    SyntaxAssets {
        syntaxes,
        dark_theme,
        light_theme,
    }
});

type LineHighlightCache = LruCache<(usize, bool), Arc<Vec<LineSpan>>>;

/// Per-document viewport syntax highlighter with LRU line cache.
pub struct ViewportHighlighter {
    syntax: Option<&'static SyntaxReference>,
    cache: Mutex<LineHighlightCache>,
}

impl std::fmt::Debug for ViewportHighlighter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewportHighlighter")
            .field("syntax", &self.syntax.map(|s| s.name.as_str()))
            .finish()
    }
}

impl ViewportHighlighter {
    /// Creates a highlighter matched to `path`'s extension (if recognized).
    pub fn for_path(path: &Path) -> Self {
        let assets = &*SYNTAX_ASSETS;
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let syntax = if ext.is_empty() {
            None
        } else {
            assets.syntaxes.find_syntax_by_extension(ext).or_else(|| {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|name| assets.syntaxes.find_syntax_by_token(name))
            })
        };
        // Skip highlighting for plain `.txt` / `.log` to keep raw logs maximally crisp and fast.
        let syntax = syntax.filter(|s| !s.name.eq_ignore_ascii_case("Plain Text"));

        Self {
            syntax,
            cache: Mutex::new(LruCache::new(NonZeroUsize::new(LINE_CACHE_CAP).unwrap())),
        }
    }

    /// Returns whether syntax highlighting is active for this file type.
    pub fn is_active(&self) -> bool {
        self.syntax.is_some()
    }

    /// Highlights `line_idx` (`line_text`) on demand, caching the result in an LRU cache.
    pub fn highlight_line(
        &self,
        doc: &Document,
        line_idx: usize,
        line_text: &str,
        is_dark: bool,
    ) -> Arc<Vec<LineSpan>> {
        let Some(syntax) = self.syntax else {
            return Arc::new(Vec::new());
        };
        if line_text.is_empty() || line_text.len() > 8 * 1024 {
            return Arc::new(Vec::new());
        }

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

        // Warm up highlighter state from up to 8 preceding lines.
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
        let Some(syntax) = self.syntax else {
            return;
        };
        if range.is_empty() {
            return;
        }

        // Fast check: skip parser setup completely if every line in range is already cached.
        {
            let guard = self.cache.lock();
            if (range.clone()).all(|ix| guard.contains(&(ix, is_dark))) {
                return;
            }
        }

        let assets = &*SYNTAX_ASSETS;
        let theme = if is_dark {
            &assets.dark_theme
        } else {
            &assets.light_theme
        };
        let mut hl = HighlightLines::new(syntax, theme);

        let warmup_start = range.start.saturating_sub(WARMUP_LOOKBACK_LINES);
        for prev_idx in warmup_start..range.start {
            if let Some(prev) = doc.read_line(prev_idx)
                && prev.text.len() <= 8 * 1024
            {
                let _ = hl.highlight_line(&prev.text, &assets.syntaxes);
            }
        }

        let mut computed: Vec<(usize, Arc<Vec<LineSpan>>)> = Vec::with_capacity(range.len());
        for line_idx in range {
            let Some(line) = doc.read_line(line_idx) else {
                continue;
            };
            if line.text.is_empty() || line.text.len() > 8 * 1024 {
                continue;
            }
            let spans = match hl.highlight_line(&line.text, &assets.syntaxes) {
                Ok(ranges) => convert_styles(&line.text, &ranges),
                Err(_) => Vec::new(),
            };
            computed.push((line_idx, Arc::new(spans)));
        }

        let mut guard = self.cache.lock();
        for (line_idx, spans) in computed {
            guard.put((line_idx, is_dark), spans);
        }
    }

    /// Clears cached line spans (e.g., after encoding change).
    pub fn clear_cache(&self) {
        self.cache.lock().clear();
    }
}

/// Highlights a complete Markdown fenced code block (`lang` + `code`).
pub fn highlight_code_block(lang: Option<&str>, code: &str, is_dark: bool) -> Vec<LineSpan> {
    let assets = &*SYNTAX_ASSETS;
    let syntax = lang
        .and_then(|token| {
            let clean = token.split_whitespace().next().unwrap_or("");
            assets.syntaxes.find_syntax_by_token(clean)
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
        let hl = ViewportHighlighter::for_path(doc.path());
        assert!(hl.is_active());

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
}
