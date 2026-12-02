//! Text-buffer helpers shared by the editable engine.
//!
//! Line-ending detection and normalization, encoding-faithful save bytes,
//! atomic file replacement, and cheap text statistics. This module has no GPUI
//! dependency so every rule is testable without a window.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;
use encoding_rs::{EUC_JP, GB18030, SHIFT_JIS, WINDOWS_1252};
use serde::{Deserialize, Serialize};

use crate::engine::encoding::TextEncoding;

/// Physical line terminator used when saving a buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum LineEnding {
    #[default]
    Lf,
    CrLf,
}

impl LineEnding {
    /// Cycles LF -> CRLF -> LF.
    pub const fn next(self) -> Self {
        match self {
            LineEnding::Lf => LineEnding::CrLf,
            LineEnding::CrLf => LineEnding::Lf,
        }
    }

    /// Short status-bar label.
    pub const fn display_name(self) -> &'static str {
        match self {
            LineEnding::Lf => "LF",
            LineEnding::CrLf => "CRLF",
        }
    }
}

/// Status-bar counters for the editable buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextStats {
    pub lines: usize,
    /// Unicode scalar values, not bytes.
    pub chars: usize,
    /// Latin runs split on whitespace plus one count per CJK character.
    pub words: usize,
    pub bytes: usize,
}

/// Detects the first line terminator in `sample` for a known encoding.
///
/// Falls back to the platform convention when the sample has no newline.
pub fn detect_line_ending(sample: &[u8], encoding: TextEncoding) -> LineEnding {
    if encoding.is_utf16() {
        let le = encoding == TextEncoding::Utf16Le;
        let units = sample.len() / 2;
        let mut previous: Option<u16> = None;
        for i in 0..units {
            let offset = i * 2;
            let unit = if le {
                u16::from_le_bytes([sample[offset], sample[offset + 1]])
            } else {
                u16::from_be_bytes([sample[offset], sample[offset + 1]])
            };
            if unit == u16::from(b'\n') {
                return if previous == Some(u16::from(b'\r')) {
                    LineEnding::CrLf
                } else {
                    LineEnding::Lf
                };
            }
            previous = Some(unit);
        }
        return platform_default_ending();
    }

    for (idx, &byte) in sample.iter().enumerate() {
        if byte == b'\n' {
            return if idx > 0 && sample[idx - 1] == b'\r' {
                LineEnding::CrLf
            } else {
                LineEnding::Lf
            };
        }
    }
    platform_default_ending()
}

const fn platform_default_ending() -> LineEnding {
    if cfg!(windows) {
        LineEnding::CrLf
    } else {
        LineEnding::Lf
    }
}

/// Canonicalizes CRLF and lone CR to LF before the text enters the editor.
pub fn normalize_to_lf(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    out
}

/// Applies optional save hygiene transforms (`trim_trailing_whitespace`,
/// `ensure_final_newline`) on normalized LF text.
pub fn apply_save_hygiene(
    lf_text: &str,
    trim_trailing_whitespace: bool,
    ensure_final_newline: bool,
) -> String {
    let normalized = normalize_to_lf(lf_text);
    if !trim_trailing_whitespace && !ensure_final_newline {
        return normalized;
    }

    let mut out = if trim_trailing_whitespace {
        let mut trimmed = String::with_capacity(normalized.len());
        let mut lines = normalized.split('\n').peekable();
        while let Some(line) = lines.next() {
            trimmed.push_str(line.trim_end_matches([' ', '\t']));
            if lines.peek().is_some() {
                trimmed.push('\n');
            }
        }
        trimmed
    } else {
        normalized
    };

    if ensure_final_newline && !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }

    out
}

/// Encodes `lf_text` with the requested encoding and line ending.
///
/// Returns `(bytes, had_unmappable_chars)`. Unmappable characters become
/// decimal character references because that is `encoding_rs`'s documented
/// replacement behaviour; the flag lets the caller warn before saving.
pub fn encode_for_save(
    lf_text: &str,
    encoding: TextEncoding,
    line_ending: LineEnding,
) -> (Vec<u8>, bool) {
    let normalized = normalize_to_lf(lf_text);
    let text = match line_ending {
        LineEnding::Lf => normalized,
        LineEnding::CrLf => {
            let mut out = String::with_capacity(normalized.len() + normalized.len() / 16);
            for ch in normalized.chars() {
                if ch == '\n' {
                    out.push('\r');
                }
                out.push(ch);
            }
            out
        }
    };

    match encoding {
        TextEncoding::Utf8 => (text.into_bytes(), false),
        TextEncoding::Utf8Bom => {
            let mut bytes = Vec::with_capacity(3 + text.len());
            bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            bytes.extend_from_slice(text.as_bytes());
            (bytes, false)
        }
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
            let little_endian = encoding == TextEncoding::Utf16Le;
            let mut bytes = Vec::with_capacity(2 + text.len() * 2);
            if little_endian {
                bytes.extend_from_slice(&[0xFF, 0xFE]);
            } else {
                bytes.extend_from_slice(&[0xFE, 0xFF]);
            }
            for unit in text.encode_utf16() {
                let raw = if little_endian {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                };
                bytes.extend_from_slice(&raw);
            }
            (bytes, false)
        }
        TextEncoding::Gb18030 => encode_legacy(&text, GB18030),
        TextEncoding::ShiftJis => encode_legacy(&text, SHIFT_JIS),
        TextEncoding::EucJp => encode_legacy(&text, EUC_JP),
        TextEncoding::Windows1252 => encode_legacy(&text, WINDOWS_1252),
    }
}

fn encode_legacy(text: &str, encoding: &'static encoding_rs::Encoding) -> (Vec<u8>, bool) {
    let (cow, _, had_errors) = encoding.encode(text);
    (cow.into_owned(), had_errors)
}

/// Writes `bytes` to a sibling temporary file, fsyncs it, and atomically
/// renames it over `path`.
///
/// A crash leaves either the old file or the new file, never a half-written
/// original.
pub fn atomic_write_file(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("buffer");
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();

    let mut last_error = None;
    for attempt in 0..8 {
        let tmp_path: PathBuf =
            parent.join(format!(".{file_name}.gmtext.{pid}.{nanos}.{attempt}.tmp"));
        match write_temp(&tmp_path, bytes) {
            Ok(()) => {
                if let Err(err) = replace_file(&tmp_path, path) {
                    let _ = fs::remove_file(&tmp_path);
                    return Err(err).with_context(|| format!("Failed to replace {:?}", path));
                }
                return Ok(());
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {
                last_error = Some(err);
            }
            Err(err) => {
                return Err(err).with_context(|| format!("Failed to write {:?}", tmp_path));
            }
        }
    }

    Err(anyhow::anyhow!(
        "Failed to create a unique temporary file next to {:?}: {}",
        path,
        last_error
            .map(|e| e.to_string())
            .unwrap_or_else(|| "unknown error".to_owned())
    ))
}

fn write_temp(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    if let Err(err) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(err);
    }
    Ok(())
}

fn replace_file(tmp_path: &Path, path: &Path) -> std::io::Result<()> {
    match fs::rename(tmp_path, path) {
        Ok(()) => Ok(()),
        Err(err) => {
            // Windows normally replaces atomically, but antivirus or a locked
            // target can still fail. Retry after removing the destination.
            if path.exists() {
                fs::remove_file(path)?;
                fs::rename(tmp_path, path)
            } else {
                Err(err)
            }
        }
    }
}

/// Computes status-bar counters in a single pass without allocating a copy.
pub fn compute_text_stats(text: &str) -> TextStats {
    let mut words = 0usize;
    let mut chars = 0usize;
    let mut newlines = 0usize;
    let mut in_latin_word = false;
    for ch in text.chars() {
        chars += 1;
        if ch == '\n' {
            newlines += 1;
        }
        if is_cjk(ch) {
            if in_latin_word {
                words += 1;
                in_latin_word = false;
            }
            words += 1;
        } else if ch.is_whitespace() {
            if in_latin_word {
                words += 1;
                in_latin_word = false;
            }
        } else {
            in_latin_word = true;
        }
    }
    if in_latin_word {
        words += 1;
    }

    TextStats {
        lines: newlines + 1,
        chars,
        words,
        bytes: text.len(),
    }
}

/// True for scripts where a single character is a meaningful reading unit.
pub fn is_cjk(ch: char) -> bool {
    matches!(ch as u32,
        0x2E80..=0x2EFF
        | 0x3000..=0x303F
        | 0x3040..=0x30FF
        | 0x3100..=0x312F
        | 0x3130..=0x318F
        | 0x31A0..=0x31BF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xAC00..=0xD7AF
        | 0xF900..=0xFAFF
        | 0x20000..=0x2FA1F
    )
}

const FNV1A_OFFSET_BASIS: u64 = 0xcbf29ce484222325;
const FNV1A_PRIME: u64 = 0x100000001b3;

/// FNV-1a 64-bit fingerprint for cheap external-change comparison.
pub fn content_fingerprint(bytes: &[u8]) -> u64 {
    let mut hash = FNV1A_OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV1A_PRIME);
    }
    hash
}

/// Streams a reader through a 64 KiB buffer and computes the exact same FNV-1a
/// 64-bit fingerprint as [`content_fingerprint`] without reading the whole file
/// into RAM.
pub fn content_fingerprint_reader<R: Read>(reader: &mut R) -> std::io::Result<u64> {
    let mut hash = FNV1A_OFFSET_BASIS;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        for &byte in &buf[..n] {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(FNV1A_PRIME);
        }
    }
    Ok(hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn sample_encodings() -> Vec<(TextEncoding, &'static str)> {
        vec![
            (TextEncoding::Utf8, "第一行\nsecond line\n中文混排\n"),
            (TextEncoding::Utf8Bom, "第一行\nsecond line\n中文混排\n"),
            (TextEncoding::Gb18030, "第一行\nsecond line\n中文混排\n"),
            (TextEncoding::ShiftJis, "第一行\n日本語テスト\n"),
            (TextEncoding::EucJp, "第一行\n日本語テスト\n"),
            (TextEncoding::Windows1252, "café\nnaïve\n"),
        ]
    }

    #[test]
    fn encoding_and_line_ending_roundtrip() {
        for (encoding, text) in sample_encodings() {
            for ending in [LineEnding::Lf, LineEnding::CrLf] {
                let (bytes, had_errors) = encode_for_save(text, encoding, ending);
                assert!(!had_errors, "{encoding:?} should encode the sample");
                let bom = encoding.bom_len(&bytes);
                let decoded = crate::engine::encoding::decode_line(&bytes[bom..], encoding);
                let expected = match ending {
                    LineEnding::Lf => text.to_owned(),
                    LineEnding::CrLf => text.replace('\n', "\r\n"),
                };
                assert_eq!(decoded, expected, "{encoding:?} {ending:?}");
                assert_eq!(detect_line_ending(&bytes, encoding), ending);
            }
        }
    }

    #[test]
    fn utf16_roundtrip_saves_a_bom_and_detects_crlf() {
        let text = "hello\n中文\n";
        for encoding in [TextEncoding::Utf16Le, TextEncoding::Utf16Be] {
            let (bytes, errors) = encode_for_save(text, encoding, LineEnding::CrLf);
            assert!(!errors);
            assert_eq!(
                &bytes[..2],
                if encoding == TextEncoding::Utf16Le {
                    &[0xFF, 0xFE]
                } else {
                    &[0xFE, 0xFF]
                }
            );
            assert_eq!(detect_line_ending(&bytes, encoding), LineEnding::CrLf);
        }
    }

    #[test]
    fn line_ending_detection_handles_lf_lone_cr_and_no_newline() {
        assert_eq!(
            detect_line_ending(b"a\r\nb", TextEncoding::Utf8),
            LineEnding::CrLf
        );
        assert_eq!(
            detect_line_ending(b"a\nb", TextEncoding::Utf8),
            LineEnding::Lf
        );
        assert_eq!(
            detect_line_ending(b"a\rb", TextEncoding::Utf8),
            platform_default_ending()
        );
        assert_eq!(
            detect_line_ending(b"", TextEncoding::Utf8),
            platform_default_ending()
        );
    }

    #[test]
    fn normalization_converts_all_line_endings() {
        assert_eq!(normalize_to_lf("a\r\nb\rc\n"), "a\nb\nc\n");
        assert_eq!(normalize_to_lf("plain"), "plain");
    }

    #[test]
    fn stats_count_cjk_characters_as_words() {
        let stats = compute_text_stats("hello 世界\nfoo bar");
        assert_eq!(stats.lines, 2);
        assert_eq!(stats.chars, 16);
        assert_eq!(stats.words, 5); // hello, 世, 界, foo, bar
        assert_eq!(stats.bytes, "hello 世界\nfoo bar".len());

        let empty = compute_text_stats("");
        assert_eq!(empty.lines, 1);
        assert_eq!(empty.chars, 0);
        assert_eq!(empty.words, 0);
    }

    #[test]
    fn fingerprint_changes_with_content() {
        assert_eq!(content_fingerprint(b"abc"), content_fingerprint(b"abc"));
        assert_ne!(content_fingerprint(b"abc"), content_fingerprint(b"abd"));
    }

    #[test]
    fn fingerprint_reader_matches_slice_across_multiple_chunks() {
        let mut payload = Vec::with_capacity(200_000);
        for i in 0..200_000u32 {
            payload.push((i.wrapping_mul(31) ^ (i >> 3)) as u8);
        }
        let mut cursor = std::io::Cursor::new(&payload);
        let streamed = content_fingerprint_reader(&mut cursor).unwrap();
        assert_eq!(streamed, content_fingerprint(&payload));
    }

    #[test]
    fn atomic_write_replaces_existing_file_without_temp_leftovers() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("note.txt");
        fs::write(&path, "old").unwrap();

        atomic_write_file(&path, b"new contents").unwrap();

        assert_eq!(fs::read(&path).unwrap(), b"new contents");
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temporary files remain: {leftovers:?}"
        );
    }

    #[test]
    fn save_hygiene_trims_trailing_whitespace_and_ensures_final_newline() {
        let sample = "  hello \t \nworld\t\n  keep inner  spaces  ";
        assert_eq!(apply_save_hygiene(sample, false, false), sample);

        assert_eq!(
            apply_save_hygiene(sample, true, false),
            "  hello\nworld\n  keep inner  spaces"
        );

        assert_eq!(
            apply_save_hygiene(sample, false, true),
            "  hello \t \nworld\t\n  keep inner  spaces  \n"
        );

        assert_eq!(
            apply_save_hygiene(sample, true, true),
            "  hello\nworld\n  keep inner  spaces\n"
        );

        assert_eq!(apply_save_hygiene("already\n", true, true), "already\n");
        assert_eq!(apply_save_hygiene("", true, true), "");
    }
}
