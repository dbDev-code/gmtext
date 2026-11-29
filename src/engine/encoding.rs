//! Character encoding detection and line-level decoding.
//!
//! Uses a fast BOM check + 64 KB UTF-8 validation fast path before falling back
//! to `chardetng` + `encoding_rs` for GB18030/GBK, Shift_JIS, EUC-JP, UTF-16, and Windows-1252.

use std::borrow::Cow;

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{EUC_JP, GB18030, SHIFT_JIS, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};
use serde::{Deserialize, Serialize};

/// Supported text encodings for viewing and manual switching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TextEncoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Gb18030,
    ShiftJis,
    EucJp,
    Windows1252,
}

impl TextEncoding {
    /// Returns all encodings in UI cycle order.
    pub const fn all() -> &'static [TextEncoding] {
        &[
            TextEncoding::Utf8,
            TextEncoding::Utf8Bom,
            TextEncoding::Utf16Le,
            TextEncoding::Utf16Be,
            TextEncoding::Gb18030,
            TextEncoding::ShiftJis,
            TextEncoding::EucJp,
            TextEncoding::Windows1252,
        ]
    }

    /// Returns the human-readable encoding label shown in the status bar.
    pub const fn display_name(self) -> &'static str {
        match self {
            TextEncoding::Utf8 => "UTF-8",
            TextEncoding::Utf8Bom => "UTF-8 BOM",
            TextEncoding::Utf16Le => "UTF-16 LE",
            TextEncoding::Utf16Be => "UTF-16 BE",
            TextEncoding::Gb18030 => "GB18030 / GBK",
            TextEncoding::ShiftJis => "Shift_JIS",
            TextEncoding::EucJp => "EUC-JP",
            TextEncoding::Windows1252 => "Windows-1252",
        }
    }

    /// Cycles to the next supported encoding.
    pub const fn next(self) -> Self {
        match self {
            TextEncoding::Utf8 => TextEncoding::Utf8Bom,
            TextEncoding::Utf8Bom => TextEncoding::Utf16Le,
            TextEncoding::Utf16Le => TextEncoding::Utf16Be,
            TextEncoding::Utf16Be => TextEncoding::Gb18030,
            TextEncoding::Gb18030 => TextEncoding::ShiftJis,
            TextEncoding::ShiftJis => TextEncoding::EucJp,
            TextEncoding::EucJp => TextEncoding::Windows1252,
            TextEncoding::Windows1252 => TextEncoding::Utf8,
        }
    }

    /// Returns the leading BOM length if `data` starts with the BOM matching this encoding.
    pub fn bom_len(self, data: &[u8]) -> usize {
        match self {
            TextEncoding::Utf8Bom if data.starts_with(&[0xEF, 0xBB, 0xBF]) => 3,
            TextEncoding::Utf16Le if data.starts_with(&[0xFF, 0xFE]) => 2,
            TextEncoding::Utf16Be if data.starts_with(&[0xFE, 0xFF]) => 2,
            _ => 0,
        }
    }

    /// Returns `true` when this encoding uses 2-byte UTF-16 code units.
    pub const fn is_utf16(self) -> bool {
        matches!(self, TextEncoding::Utf16Le | TextEncoding::Utf16Be)
    }

    /// Returns `true` when bytes can be scanned directly as UTF-8.
    pub const fn is_utf8_compatible(self) -> bool {
        matches!(self, TextEncoding::Utf8 | TextEncoding::Utf8Bom)
    }
}

/// Detects the most likely encoding from a leading file sample (up to 64 KB recommended).
pub fn detect_encoding(sample: &[u8]) -> TextEncoding {
    if sample.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return TextEncoding::Utf8Bom;
    }
    if sample.starts_with(&[0xFF, 0xFE]) {
        return TextEncoding::Utf16Le;
    }
    if sample.starts_with(&[0xFE, 0xFF]) {
        return TextEncoding::Utf16Be;
    }

    let probe = &sample[..sample.len().min(64 * 1024)];
    if probe.is_empty() {
        return TextEncoding::Utf8;
    }

    // Check heuristic UTF-16 without BOM (lots of NUL bytes on even/odd offsets).
    if let Some(utf16) = sniff_bomless_utf16(probe) {
        return utf16;
    }

    // Fast path: valid UTF-8 (allowing a single truncated multi-byte sequence at probe end).
    if is_valid_utf8_prefix(probe) {
        return TextEncoding::Utf8;
    }

    // Fallback to chardetng statistical detection.
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Deny);
    detector.feed(probe, sample.len() <= 64 * 1024);
    let enc = detector.guess(None, Utf8Detection::Allow);

    if enc == UTF_8 {
        TextEncoding::Utf8
    } else if enc == GB18030 {
        TextEncoding::Gb18030
    } else if enc == SHIFT_JIS {
        TextEncoding::ShiftJis
    } else if enc == EUC_JP {
        TextEncoding::EucJp
    } else if enc == UTF_16LE {
        TextEncoding::Utf16Le
    } else if enc == UTF_16BE {
        TextEncoding::Utf16Be
    } else if enc == WINDOWS_1252 {
        TextEncoding::Windows1252
    } else {
        // Default legacy East-Asian / fallback to GB18030 when non-ASCII fails UTF-8,
        // or Windows1252 if chardetng returned another single-byte ISO family.
        if enc.name().starts_with("GB") {
            TextEncoding::Gb18030
        } else {
            TextEncoding::Windows1252
        }
    }
}

/// Checks if `bytes` is valid UTF-8, ignoring a potentially incomplete trailing codepoint
/// caused by slicing a huge file at an arbitrary 64 KB boundary.
fn is_valid_utf8_prefix(bytes: &[u8]) -> bool {
    match std::str::from_utf8(bytes) {
        Ok(_) => true,
        Err(err) => err.error_len().is_none() && err.valid_up_to() + 4 >= bytes.len(),
    }
}

fn sniff_bomless_utf16(probe: &[u8]) -> Option<TextEncoding> {
    if probe.len() < 8 {
        return None;
    }
    let pairs = (probe.len() / 2).min(1024);
    let mut even_nul = 0usize;
    let mut odd_nul = 0usize;
    for i in 0..pairs {
        if probe[i * 2] == 0 {
            even_nul += 1;
        }
        if probe[i * 2 + 1] == 0 {
            odd_nul += 1;
        }
    }
    if odd_nul * 4 > pairs && even_nul * 20 < pairs {
        return Some(TextEncoding::Utf16Le);
    }
    if even_nul * 4 > pairs && odd_nul * 20 < pairs {
        return Some(TextEncoding::Utf16Be);
    }
    None
}

/// Heuristically detects whether a leading byte sample is binary (non-text) data.
pub fn is_likely_binary(sample: &[u8]) -> bool {
    let probe = &sample[..sample.len().min(8192)];
    if probe.is_empty() {
        return false;
    }
    if probe.starts_with(&[0xEF, 0xBB, 0xBF])
        || probe.starts_with(&[0xFF, 0xFE])
        || probe.starts_with(&[0xFE, 0xFF])
    {
        return false;
    }
    if sniff_bomless_utf16(probe).is_some() {
        return false;
    }
    if probe.contains(&0) {
        return true;
    }
    let ctrl_count = probe
        .iter()
        .filter(|&&b| b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r' | 0x0C | 0x1B))
        .count();
    ctrl_count * 10 > probe.len()
}

/// Decodes a single line byte slice into UTF-8 text.
///
/// For valid UTF-8, returns `Cow::Borrowed` with zero allocation.
pub fn decode_line<'a>(bytes: &'a [u8], enc: TextEncoding) -> Cow<'a, str> {
    match enc {
        TextEncoding::Utf8 | TextEncoding::Utf8Bom => String::from_utf8_lossy(bytes),
        TextEncoding::Utf16Le => {
            let (cow, _, _) = UTF_16LE.decode(bytes);
            cow
        }
        TextEncoding::Utf16Be => {
            let (cow, _, _) = UTF_16BE.decode(bytes);
            cow
        }
        TextEncoding::Gb18030 => {
            let (cow, _, _) = GB18030.decode(bytes);
            cow
        }
        TextEncoding::ShiftJis => {
            let (cow, _, _) = SHIFT_JIS.decode(bytes);
            cow
        }
        TextEncoding::EucJp => {
            let (cow, _, _) = EUC_JP.decode(bytes);
            cow
        }
        TextEncoding::Windows1252 => {
            let (cow, _, _) = WINDOWS_1252.decode(bytes);
            cow
        }
    }
}

/// Truncates `s` to at most `max_bytes` along a valid UTF-8 char boundary.
pub fn floor_char_boundary(s: &str, max_bytes: usize) -> usize {
    if max_bytes >= s.len() {
        return s.len();
    }
    let mut idx = max_bytes;
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

/// Largest index `<= idx` that starts a UTF-8 code point in raw `bytes`.
///
/// `idx == bytes.len()` stays at the end. Continuation bytes walk back at most
/// three positions, matching [`str::floor_char_boundary`] for valid UTF-8.
pub fn floor_utf8_boundary(bytes: &[u8], mut idx: usize) -> usize {
    if idx >= bytes.len() {
        return bytes.len();
    }
    let min = idx.saturating_sub(3);
    while idx > min && (bytes[idx] & 0b1100_0000) == 0b1000_0000 {
        idx -= 1;
    }
    idx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_boms_and_utf8() {
        assert_eq!(detect_encoding(b"\xEF\xBB\xBFhello"), TextEncoding::Utf8Bom);
        assert_eq!(detect_encoding(b"\xFF\xFEh\x00"), TextEncoding::Utf16Le);
        assert_eq!(detect_encoding(b"\xFE\xFF\x00h"), TextEncoding::Utf16Be);
        assert_eq!(
            detect_encoding("你好世界 Hello 世界".as_bytes()),
            TextEncoding::Utf8
        );
    }

    #[test]
    fn detects_utf8_with_truncated_probe_tail() {
        let mut buf = "a".repeat(65534).into_bytes();
        // '中' is E4 B8 AD; append first 2 bytes at boundary 65536
        buf.extend_from_slice(&[0xE4, 0xB8, 0xAD]);
        assert_eq!(detect_encoding(&buf), TextEncoding::Utf8);
    }

    #[test]
    fn detects_and_decodes_gb18030_and_shift_jis() {
        let (gbk_bytes, _, _) =
            GB18030.encode("这是一段测试中文文本，用于验证GBK编码自动检测与解码。");
        let detected = detect_encoding(&gbk_bytes);
        assert_eq!(detected, TextEncoding::Gb18030);
        assert_eq!(
            decode_line(&gbk_bytes, detected),
            "这是一段测试中文文本，用于验证GBK编码自动检测与解码。"
        );

        let (sjis_bytes, _, _) =
            SHIFT_JIS.encode("これは日本語のテスト文字列です。高速ビューアー。");
        let detected_jp = detect_encoding(&sjis_bytes);
        assert_eq!(detected_jp, TextEncoding::ShiftJis);
        assert_eq!(
            decode_line(&sjis_bytes, detected_jp),
            "これは日本語のテスト文字列です。高速ビューアー。"
        );
    }

    #[test]
    fn decodes_utf16_le_and_be() {
        let text = "Hello 中文 日本語";
        let le: Vec<u8> = text.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let be: Vec<u8> = text.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        assert_eq!(decode_line(&le, TextEncoding::Utf16Le), text);
        assert_eq!(decode_line(&be, TextEncoding::Utf16Be), text);
    }

    #[test]
    fn detects_binary_vs_text_samples() {
        assert!(!is_likely_binary(b""));
        assert!(!is_likely_binary("你好世界\nHello world\t!\n".as_bytes()));
        assert!(!is_likely_binary(b"\xFF\xFEh\x00i\x00"));
        let (gbk, _, _) = GB18030.encode("中文文本测试内容，不是二进制文件。");
        assert!(!is_likely_binary(&gbk));

        // PNG / ELF / ZIP-like headers with NUL or control bytes
        assert!(is_likely_binary(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"));
        assert!(is_likely_binary(b"\x7fELF\x02\x01\x01\x00\x00\x00\x00\x00"));
        let mut ctrl = vec![0x01u8; 64];
        ctrl.extend_from_slice(b"abc");
        assert!(is_likely_binary(&ctrl));
    }
}
