//! Read-only in-memory JSON formatting helper for `.json` files.

use std::path::Path;

/// Maximum JSON file size formatted in memory (`5 MiB`) so huge files stay fast and bounded.
pub const MAX_JSON_PRETTY_BYTES: usize = 5 * 1024 * 1024;

/// Returns `true` when `path` has a `.json` extension (case-insensitive).
pub fn is_json_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
}

/// Parses `raw` as JSON (stripping an optional UTF-8 BOM) and returns pretty-printed JSON with a
/// trailing newline.
pub fn pretty_format_json(raw: &str) -> Result<String, serde_json::Error> {
    let trimmed = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let value: serde_json::Value = serde_json::from_str(trimmed)?;
    let mut formatted = serde_json::to_string_pretty(&value)?;
    formatted.push('\n');
    Ok(formatted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_formats_minified_and_bom_cjk_json() {
        let raw = "\u{feff}{\"b\":[1,2],\"a\":\"你好\"}";
        let out = pretty_format_json(raw).expect("valid json");
        assert!(out.starts_with("{\n"));
        assert!(out.contains("\"你好\""));
        assert!(out.ends_with('\n'));
    }

    #[test]
    fn invalid_json_returns_error() {
        assert!(pretty_format_json("{broken").is_err());
    }

    #[test]
    fn json_extension_detection_is_case_insensitive() {
        assert!(is_json_path(Path::new("payload.json")));
        assert!(is_json_path(Path::new("PAYLOAD.JSON")));
        assert!(!is_json_path(Path::new("notes.jsonl")));
        assert!(!is_json_path(Path::new("readme.md")));
    }
}
