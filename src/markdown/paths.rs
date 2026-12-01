//! Local-path, link, and image resolution for Markdown preview.
//!
//! Remote `http`/`https` images are classified and never downloaded. Only a
//! local file that passes a size, dimension, and decode check is marked safe
//! to hand to GPUI. GPUI's `img` element divides by the decoded height and
//! uploads the bitmap to the GPU; a 0×0 image panics layout, and an oversized
//! bitmap can abort the process.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use parking_lot::Mutex;

use crate::pathnorm::normalize_lexical;

const MAX_IMAGE_DIM_CACHE: usize = 2048;

type ImageDimMap = HashMap<PathBuf, Option<(u32, u32)>>;

static IMAGE_DIM_CACHE: LazyLock<Mutex<ImageDimMap>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Returns cached intrinsic `(width, height)` pixels for a resolved image path without touching disk.
pub fn cached_image_dimensions(path: &Path) -> Option<(u32, u32)> {
    IMAGE_DIM_CACHE.lock().get(path).copied().flatten()
}

fn store_image_dimensions(path: &Path, dims: Option<(u32, u32)>) {
    let mut guard = IMAGE_DIM_CACHE.lock();
    if guard.len() >= MAX_IMAGE_DIM_CACHE && !guard.contains_key(path) {
        guard.clear();
    }
    guard.insert(path.to_path_buf(), dims);
}

/// Probes intrinsic `(width, height)` pixels from disk on a background thread and caches them.
pub fn cache_image_dimensions_from_disk(path: &Path) -> Option<(u32, u32)> {
    if let Some(cached) = IMAGE_DIM_CACHE.lock().get(path).copied() {
        return cached;
    }
    let dims = if looks_like_svg(path) {
        parse_svg_dimensions(path)
    } else {
        catch_unwind(AssertUnwindSafe(|| image::image_dimensions(path)))
            .ok()
            .and_then(Result::ok)
            .filter(|&(w, h)| w > 0 && h > 0)
    };
    store_image_dimensions(path, dims);
    dims
}

/// Returns `true` when `path` has an `.svg` extension (case-insensitive).
pub fn is_svg_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
}

/// Returns `true` when `path` is a supported standalone image format
/// (`png`, `jpg`, `jpeg`, `gif`, `webp`, `bmp`, `ico`, `tif`, `tiff`, `svg`).
pub fn is_standalone_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff" | "svg"
            )
        })
}

/// Validation result for standalone image tab previews.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StandaloneImageStatus {
    Loading,
    Ready {
        path: PathBuf,
        dimensions: Option<(u32, u32)>,
        file_size: u64,
    },
    TooLarge {
        file_size: u64,
    },
    Unsupported,
    Missing,
}

/// Inspects a local image file on disk using the same dimension/size/decode safety gates as Markdown previews.
pub fn inspect_standalone_image(path: &Path) -> StandaloneImageStatus {
    let Ok(meta) = std::fs::metadata(path) else {
        return StandaloneImageStatus::Missing;
    };
    let file_size = meta.len();
    match inspect_local_image(path) {
        ImageInspect::Ready => StandaloneImageStatus::Ready {
            path: path.to_path_buf(),
            dimensions: cached_image_dimensions(path),
            file_size,
        },
        ImageInspect::TooLarge => StandaloneImageStatus::TooLarge { file_size },
        ImageInspect::Missing => StandaloneImageStatus::Missing,
        ImageInspect::Unsupported => StandaloneImageStatus::Unsupported,
    }
}

/// Longest local image this preview will decode (20 MB).
pub const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

/// Largest width or height passed to the GPU, in pixels.
pub const MAX_IMAGE_EDGE: u32 = 8192;

/// Largest decoded bitmap, in pixels (about 64 MB of RGBA).
pub const MAX_IMAGE_PIXELS: u64 = 16 * 1024 * 1024;

/// SVG files stay smaller because they are parsed again inside GPUI.
pub const MAX_SVG_BYTES: u64 = 512 * 1024;

/// Validation error when inspecting downloaded remote image bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageBytesError {
    Empty,
    TooLarge,
    Unsupported,
}

/// Where a Markdown link should go. Nothing in this enum triggers a network fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    /// `#heading` inside the current document.
    Anchor(String),
    /// An existing file. `fragment` is the text after `#`, if any.
    LocalFile {
        path: PathBuf,
        fragment: Option<String>,
    },
    /// An existing directory.
    LocalDirectory(PathBuf),
    /// A local path that is not on disk.
    Missing(PathBuf),
    /// `http` or `https`. The preview does not download it.
    Remote(String),
    /// `mailto:`.
    External(String),
    /// Empty, `javascript:`, `data:`, or any other scheme we refuse to hand to the OS.
    Ignored,
}

/// How a Markdown image should be drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedImage {
    /// Local file that decoded successfully and fits the GPU budget.
    Local(PathBuf),
    /// `http`/`https` URL. Not fetched.
    Remote(String),
    /// Path does not exist.
    Missing(String),
    /// Present, but not a supported image, or the decoder failed.
    Unsupported(String),
    /// Present, but larger than [`MAX_IMAGE_BYTES`], [`MAX_IMAGE_EDGE`], or [`MAX_IMAGE_PIXELS`].
    TooLarge(String),
}

/// A local path split out of a Markdown URL, before the existence check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalPath {
    pub path: PathBuf,
    pub fragment: Option<String>,
}

/// Classifies a Markdown link without opening it and without network I/O.
pub fn classify_link(url: &str, base_dir: Option<&Path>) -> LinkTarget {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return LinkTarget::Ignored;
    }
    if let Some(fragment) = trimmed.strip_prefix('#') {
        let fragment = percent_decode(fragment);
        if fragment.trim().is_empty() {
            return LinkTarget::Ignored;
        }
        return LinkTarget::Anchor(fragment);
    }

    match known_scheme(trimmed) {
        Some("http" | "https") => return LinkTarget::Remote(trimmed.to_string()),
        Some("mailto") => return LinkTarget::External(trimmed.to_string()),
        Some("file") | None => {}
        Some(_) => return LinkTarget::Ignored,
    }

    let Some(local) = resolve_local_path(trimmed, base_dir) else {
        return LinkTarget::Ignored;
    };
    if local.path.is_dir() {
        LinkTarget::LocalDirectory(local.path)
    } else if local.path.is_file() {
        LinkTarget::LocalFile {
            path: local.path,
            fragment: local.fragment,
        }
    } else {
        LinkTarget::Missing(local.path)
    }
}

/// Resolves an image URL to a display decision. Remote URLs are not fetched.
pub fn resolve_markdown_image(url: &str, base_dir: Option<&Path>) -> ResolvedImage {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return ResolvedImage::Missing(trimmed.to_string());
    }
    match known_scheme(trimmed) {
        Some("http" | "https") => return ResolvedImage::Remote(trimmed.to_string()),
        Some("file") | None => {}
        Some(_) => return ResolvedImage::Unsupported(trimmed.to_string()),
    }

    let Some(local) = resolve_local_path(trimmed, base_dir) else {
        return ResolvedImage::Missing(trimmed.to_string());
    };
    match inspect_local_image(&local.path) {
        ImageInspect::Ready => ResolvedImage::Local(local.path),
        ImageInspect::Missing => ResolvedImage::Missing(display_path(&local.path)),
        ImageInspect::Unsupported => ResolvedImage::Unsupported(display_path(&local.path)),
        ImageInspect::TooLarge => ResolvedImage::TooLarge(display_path(&local.path)),
    }
}

/// Resolves a local file or `file:` URL against `base_dir`.
///
/// Windows drive paths (`C:\...`, `C:/...`) stay absolute on every host so a
/// Linux test can lock the same spelling Windows will open. UNC shares, `\\?\`
/// and `file://host/...` are refused: they would reach the network or a device.
pub fn resolve_local_path(raw: &str, base_dir: Option<&Path>) -> Option<LocalPath> {
    let trimmed = trim_wrapping(raw.trim());
    if trimmed.is_empty() {
        return None;
    }
    if matches!(
        known_scheme(trimmed),
        Some("http" | "https" | "mailto" | "javascript" | "data" | "vbscript")
    ) {
        return None;
    }

    let (path_part, fragment) = split_fragment(trimmed);
    let path_part = strip_query(path_part);
    if path_part.is_empty() {
        return None;
    }
    let decoded = percent_decode(path_part);
    if decoded.is_empty() {
        return None;
    }

    let path = if let Some(file_path) = file_url_to_path(&decoded) {
        // `file://host/share/x` resolves to `\\host\share\x`: refuse instead of
        // dialling SMB, which would leak the user's NTLM hash to the document author.
        if is_network_or_device_path(&file_path.to_string_lossy()) {
            return None;
        }
        file_path
    } else {
        if is_network_or_device_path(&decoded) {
            return None;
        }
        let normalized = normalize_separators(&decoded);
        if is_absolute_local(&normalized) {
            PathBuf::from(&normalized)
        } else {
            let relative = PathBuf::from(&normalized);
            match base_dir {
                Some(dir) => dir.join(relative),
                None => relative,
            }
        }
    };
    let fragment = fragment
        .map(percent_decode)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Some(LocalPath {
        path: normalize_lexical(&path),
        fragment,
    })
}

/// `true` when both dimensions fit the GPU budget.
pub fn dimensions_allowed(width: u32, height: u32) -> bool {
    width > 0
        && height > 0
        && width <= MAX_IMAGE_EDGE
        && height <= MAX_IMAGE_EDGE
        && u64::from(width).saturating_mul(u64::from(height)) <= MAX_IMAGE_PIXELS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImageInspect {
    Ready,
    Missing,
    Unsupported,
    TooLarge,
}

fn inspect_local_image(path: &Path) -> ImageInspect {
    let meta = match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return ImageInspect::Unsupported,
        Err(_) => return ImageInspect::Missing,
    };
    if meta.len() == 0 {
        return ImageInspect::Unsupported;
    }
    if looks_like_svg(path) {
        if meta.len() > MAX_SVG_BYTES {
            return ImageInspect::TooLarge;
        }
        store_image_dimensions(path, parse_svg_dimensions(path));
        return ImageInspect::Ready;
    }
    if meta.len() > MAX_IMAGE_BYTES {
        return ImageInspect::TooLarge;
    }
    if !has_raster_signature(path) {
        return ImageInspect::Unsupported;
    }

    let dims = catch_unwind(AssertUnwindSafe(|| image::image_dimensions(path)));
    let Ok(Ok((width, height))) = dims else {
        return ImageInspect::Unsupported;
    };
    if width == 0 || height == 0 {
        return ImageInspect::Unsupported;
    }
    if !dimensions_allowed(width, height) {
        return ImageInspect::TooLarge;
    }

    let decoded = catch_unwind(AssertUnwindSafe(|| {
        image::open(path).map(|img| img.width() > 0 && img.height() > 0)
    }));
    match decoded {
        Ok(Ok(true)) => {
            store_image_dimensions(path, Some((width, height)));
            ImageInspect::Ready
        }
        _ => ImageInspect::Unsupported,
    }
}

fn parse_svg_dimensions(path: &Path) -> Option<(u32, u32)> {
    let mut file = File::open(path).ok()?;
    let mut buf = [0u8; 4096];
    let n = file.read(&mut buf).ok()?;
    let head = String::from_utf8_lossy(&buf[..n]);
    let svg_pos = head.to_ascii_lowercase().find("<svg")?;
    let tag_rest = &head[svg_pos..];
    let tag_end = tag_rest.find('>')?;
    let tag = &tag_rest[..tag_end];

    let w = extract_svg_attr(tag, "width").and_then(parse_svg_length);
    let h = extract_svg_attr(tag, "height").and_then(parse_svg_length);
    if let (Some(w), Some(h)) = (w, h) {
        return Some((w, h));
    }

    let vb = extract_svg_attr(tag, "viewbox")?;
    let mut nums = vb
        .split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|s| !s.is_empty());
    let _min_x: f32 = nums.next()?.parse().ok()?;
    let _min_y: f32 = nums.next()?.parse().ok()?;
    let vw: f32 = nums.next()?.parse().ok()?;
    let vh: f32 = nums.next()?.parse().ok()?;
    if vw >= 1.0 && vh >= 1.0 {
        Some((vw.round() as u32, vh.round() as u32))
    } else {
        None
    }
}

fn extract_svg_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let needle = format!("{name}=");
    let mut search_from = 0usize;
    while let Some(pos) = lower[search_from..].find(&needle) {
        let abs = search_from + pos;
        let prev_ok = abs == 0 || !lower.as_bytes()[abs - 1].is_ascii_alphanumeric();
        let val_start = abs + needle.len();
        if prev_ok
            && let Some(quote) = tag[val_start..].chars().next()
            && (quote == '"' || quote == '\'')
        {
            let inner = &tag[val_start + 1..];
            if let Some(end) = inner.find(quote) {
                return Some(inner[..end].trim());
            }
        }
        search_from = abs + needle.len();
    }
    None
}

fn parse_svg_length(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.ends_with('%') {
        return None;
    }
    let num_str = trimmed
        .strip_suffix("px")
        .or_else(|| trimmed.strip_suffix("PX"))
        .unwrap_or(trimmed)
        .trim();
    let val: f32 = num_str.parse().ok()?;
    if val >= 1.0 && val.is_finite() {
        Some(val.round() as u32)
    } else {
        None
    }
}

fn looks_like_svg(path: &Path) -> bool {
    let ext_ok = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"));
    if !ext_ok {
        return false;
    }
    let mut buf = [0u8; 512];
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let Ok(n) = file.read(&mut buf) else {
        return false;
    };
    let head = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
    head.contains("<svg") || head.contains("<?xml")
}

fn has_raster_signature(path: &Path) -> bool {
    let mut buf = [0u8; 16];
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let Ok(n) = file.read(&mut buf) else {
        return false;
    };
    has_raster_signature_bytes(&buf[..n])
}

fn has_raster_signature_bytes(b: &[u8]) -> bool {
    b.starts_with(&[0x89, b'P', b'N', b'G'])
        || b.starts_with(&[0xFF, 0xD8, 0xFF])
        || b.starts_with(b"GIF87a")
        || b.starts_with(b"GIF89a")
        || (b.len() >= 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP")
        || b.starts_with(b"BM")
        || b.starts_with(b"II*\0")
        || b.starts_with(b"MM\0*")
        || b.starts_with(&[0x00, 0x00, 0x01, 0x00])
}

/// Validates downloaded image bytes (SVG or raster) and returns a safe canonical extension.
pub fn validate_image_bytes(
    bytes: &[u8],
    url_hint: &str,
    content_type: Option<&str>,
) -> Result<&'static str, ImageBytesError> {
    if bytes.is_empty() {
        return Err(ImageBytesError::Empty);
    }

    let ct_lower = content_type
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    let head_len = bytes.len().min(512);
    let head_lower = String::from_utf8_lossy(&bytes[..head_len]).to_ascii_lowercase();
    let url_no_query = strip_query(split_fragment(url_hint).0);
    let url_is_svg = url_no_query.to_ascii_lowercase().ends_with(".svg");
    let looks_svg_body = head_lower.contains("<svg")
        || (head_lower.contains("<?xml") && (ct_lower.contains("svg") || url_is_svg));

    if ct_lower == "image/svg+xml" || looks_svg_body {
        if bytes.len() as u64 > MAX_SVG_BYTES {
            return Err(ImageBytesError::TooLarge);
        }
        if head_lower.contains("<svg")
            || String::from_utf8_lossy(&bytes[..bytes.len().min(4096)])
                .to_ascii_lowercase()
                .contains("<svg")
        {
            return Ok("svg");
        }
        return Err(ImageBytesError::Unsupported);
    }

    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err(ImageBytesError::TooLarge);
    }

    if !has_raster_signature_bytes(bytes) {
        return Err(ImageBytesError::Unsupported);
    }

    let ext = match image::guess_format(bytes) {
        Ok(image::ImageFormat::Png) => "png",
        Ok(image::ImageFormat::Jpeg) => "jpg",
        Ok(image::ImageFormat::Gif) => "gif",
        Ok(image::ImageFormat::WebP) => "webp",
        Ok(image::ImageFormat::Bmp) => "bmp",
        Ok(image::ImageFormat::Tiff) => "tiff",
        Ok(image::ImageFormat::Ico) => "ico",
        _ => return Err(ImageBytesError::Unsupported),
    };

    let decoded = catch_unwind(AssertUnwindSafe(|| image::load_from_memory(bytes)));
    let Ok(Ok(img)) = decoded else {
        return Err(ImageBytesError::Unsupported);
    };
    if !dimensions_allowed(img.width(), img.height()) {
        return Err(ImageBytesError::TooLarge);
    }
    Ok(ext)
}

fn display_path(path: &Path) -> String {
    path.display().to_string()
}

fn trim_wrapping(raw: &str) -> &str {
    let mut s = raw.trim();
    if s.len() >= 2 {
        let bytes = s.as_bytes();
        let (open, close) = (bytes[0], bytes[bytes.len() - 1]);
        if (open == b'<' && close == b'>') || (open == b'"' && close == b'"') {
            s = s[1..s.len() - 1].trim();
        }
    }
    s
}

fn split_fragment(raw: &str) -> (&str, Option<&str>) {
    match raw.split_once('#') {
        Some((path, fragment)) => (path, Some(fragment)),
        None => (raw, None),
    }
}

fn strip_query(raw: &str) -> &str {
    raw.split_once('?').map(|(path, _)| path).unwrap_or(raw)
}

/// Scheme name when `url` has a scheme that is not a Windows drive letter.
fn known_scheme(url: &str) -> Option<&str> {
    let bytes = url.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() {
        return None;
    }
    let mut i = 1;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'+' | b'-' | b'.'))
    {
        i += 1;
    }
    if i > 1 && i < bytes.len() && bytes[i] == b':' {
        Some(&url[..i])
    } else {
        None
    }
}

fn file_url_to_path(url: &str) -> Option<PathBuf> {
    let rest = strip_ascii_prefix(url, "file:")?;
    let (host, path) = if let Some(after_authority) = rest.strip_prefix("//") {
        if let Some(path) = after_authority.strip_prefix('/') {
            (None, path)
        } else {
            let (host, path) = after_authority.split_once('/')?;
            let host = if host.is_empty() || host.eq_ignore_ascii_case("localhost") {
                None
            } else {
                Some(host)
            };
            (host, path)
        }
    } else {
        (None, rest.trim_start_matches('/'))
    };

    if let Some(host) = host {
        let share = path.trim_start_matches(['/', '\\']).replace('/', "\\");
        return Some(PathBuf::from(format!("\\\\{host}\\{share}")));
    }
    Some(url_path_to_local(path))
}

fn url_path_to_local(path: &str) -> PathBuf {
    let path = path.trim_start_matches('/');
    let bytes = path.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b'|' && bytes[2] == b'/' {
        let mut drive = path.to_string();
        drive.replace_range(1..2, ":");
        return PathBuf::from(normalize_separators(&drive));
    }
    if is_windows_drive(path) {
        return PathBuf::from(normalize_separators(path));
    }
    if path.starts_with('/') {
        PathBuf::from(path)
    } else {
        // `file:///home/a.png` keeps the leading slash that `strip_prefix` removed
        // only when the remainder is not a Windows drive. Callers pass the path
        // *without* that slash when the authority was empty (`/home/...` → `home/...`).
        // A leading slash is re-added for POSIX absolute paths.
        let mut absolute = String::from("/");
        absolute.push_str(&normalize_separators(path));
        PathBuf::from(absolute)
    }
}

fn is_absolute_local(path: &str) -> bool {
    Path::new(path).is_absolute() || is_windows_drive(path) || is_unc(path)
}

fn is_windows_drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'/' || bytes[2] == b'\\')
}

fn is_unc(path: &str) -> bool {
    path.starts_with("\\\\") || path.starts_with("//")
}

/// UNC shares (`\\host\share`), device namespaces (`\\?\`, `\\.\`) and `//host`
/// would make Windows reach the network or a device from a document's own text.
fn is_network_or_device_path(path: &str) -> bool {
    is_unc(path)
}

fn normalize_separators(path: &str) -> String {
    if path.starts_with("\\\\") {
        path.to_string()
    } else {
        path.replace('\\', "/")
    }
}

fn strip_ascii_prefix<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    if value.len() >= prefix.len() && value[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&value[prefix.len()..])
    } else {
        None
    }
}

/// Decodes `%XX` UTF-8 percent-escapes. Invalid sequences are left unchanged.
pub fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn write_png(path: &Path) {
        let image = image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        image.save(path).unwrap();
    }

    #[test]
    fn windows_drive_file_url_and_backslash_stay_absolute() {
        let base = Path::new("docs");
        let drive = resolve_local_path("file:///C:/img/a%20b.png", Some(base)).unwrap();
        assert_eq!(drive.path, PathBuf::from("C:/img/a b.png"));
        assert!(drive.fragment.is_none());

        let localhost = resolve_local_path("file://localhost/D:/code/a.png", Some(base)).unwrap();
        assert_eq!(localhost.path, PathBuf::from("D:/code/a.png"));

        let legacy = resolve_local_path("file:///C|/img/a.png", Some(base)).unwrap();
        assert_eq!(legacy.path, PathBuf::from("C:/img/a.png"));

        let backslash = resolve_local_path(r"D:\code4s\gmtext\a.png", Some(base)).unwrap();
        assert_eq!(backslash.path, PathBuf::from("D:/code4s/gmtext/a.png"));

        let relative = resolve_local_path(r"images\pic.png", Some(base)).unwrap();
        assert_eq!(relative.path, base.join("images").join("pic.png"));

        // A document's own text must never make Windows dial SMB or a device path.
        assert!(resolve_local_path(r"\\server\share\a.png", Some(base)).is_none());
        assert!(resolve_local_path(r"\\?\C:\x.png", Some(base)).is_none());
        assert!(resolve_local_path("file://server/share/a.png", Some(base)).is_none());
    }

    #[test]
    fn file_url_fragment_query_and_posix_absolute() {
        let link = resolve_local_path("file:///home/user/note.md#Intro", None).unwrap();
        assert_eq!(link.path, PathBuf::from("/home/user/note.md"));
        assert_eq!(link.fragment.as_deref(), Some("Intro"));

        let query = resolve_local_path("./a.png?raw=1", Some(Path::new("docs"))).unwrap();
        assert_eq!(query.path, PathBuf::from("docs").join("a.png"));
    }

    #[test]
    fn classifies_anchors_remote_missing_and_unsafe_schemes() {
        let dir = tempdir().unwrap();
        let md = dir.path().join("other.md");
        fs::write(&md, b"# Hi\n").unwrap();

        assert_eq!(
            classify_link("#Hello World", Some(dir.path())),
            LinkTarget::Anchor("Hello World".into())
        );
        assert!(matches!(
            classify_link("https://example.com/a.png", Some(dir.path())),
            LinkTarget::Remote(_)
        ));
        assert!(matches!(
            classify_link("mailto:a@example.com", None),
            LinkTarget::External(_)
        ));
        assert_eq!(
            classify_link("javascript:alert(1)", Some(dir.path())),
            LinkTarget::Ignored
        );
        match classify_link("other.md#Section", Some(dir.path())) {
            LinkTarget::LocalFile { path, fragment } => {
                assert_eq!(path, md);
                assert_eq!(fragment.as_deref(), Some("Section"));
            }
            other => panic!("expected local file, got {other:?}"),
        }
        assert!(matches!(
            classify_link("missing.md", Some(dir.path())),
            LinkTarget::Missing(_)
        ));
        assert!(matches!(
            classify_link(".", Some(dir.path())),
            LinkTarget::LocalDirectory(_)
        ));
    }

    #[test]
    fn local_image_remote_and_garbage_are_distinct() {
        let dir = tempdir().unwrap();
        let png = dir.path().join("tiny.png");
        write_png(&png);
        fs::write(dir.path().join("note.png"), b"not really a png").unwrap();
        fs::write(dir.path().join("empty.png"), b"").unwrap();

        assert_eq!(
            resolve_markdown_image("./tiny.png", Some(dir.path())),
            ResolvedImage::Local(png)
        );
        assert!(matches!(
            resolve_markdown_image("https://example.com/a.png", Some(dir.path())),
            ResolvedImage::Remote(_)
        ));
        assert!(matches!(
            resolve_markdown_image("./missing.png", Some(dir.path())),
            ResolvedImage::Missing(_)
        ));
        assert!(matches!(
            resolve_markdown_image("note.png", Some(dir.path())),
            ResolvedImage::Unsupported(_)
        ));
        assert!(matches!(
            resolve_markdown_image("empty.png", Some(dir.path())),
            ResolvedImage::Unsupported(_)
        ));
        assert!(matches!(
            resolve_markdown_image("data:image/png;base64,aaaa", Some(dir.path())),
            ResolvedImage::Unsupported(_)
        ));
    }

    #[test]
    fn dimension_gate_rejects_zero_and_huge_bitmaps() {
        assert!(dimensions_allowed(1, 1));
        assert!(dimensions_allowed(4000, 3000));
        assert!(!dimensions_allowed(0, 10));
        assert!(!dimensions_allowed(10, 0));
        assert!(!dimensions_allowed(9000, 100));
        assert!(!dimensions_allowed(5000, 5000));
    }

    #[test]
    fn validate_image_bytes_handles_svg_png_and_corrupt() {
        assert_eq!(
            validate_image_bytes(b"", "https://example.com/a.png", None),
            Err(ImageBytesError::Empty)
        );
        assert_eq!(
            validate_image_bytes(
                br#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="10" height="10"/></svg>"#,
                "https://img.shields.io/badge/Rust-orange.svg",
                Some("image/svg+xml; charset=utf-8")
            ),
            Ok("svg")
        );
        assert_eq!(
            validate_image_bytes(
                b"not an image",
                "https://example.com/a.png",
                Some("text/html")
            ),
            Err(ImageBytesError::Unsupported)
        );

        let dir = tempdir().unwrap();
        let png_path = dir.path().join("tiny.png");
        write_png(&png_path);
        let png_bytes = fs::read(&png_path).unwrap();
        assert_eq!(
            validate_image_bytes(&png_bytes, "https://example.com/tiny.png", None),
            Ok("png")
        );
    }

    #[test]
    fn parse_svg_dimensions_and_cache_work_for_svg_and_png() {
        let dir = tempdir().unwrap();
        let explicit_svg = dir.path().join("explicit.svg");
        fs::write(
            &explicit_svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="480" height="160" viewBox="0 0 480 160"><rect width="480" height="160"/></svg>"#,
        )
        .unwrap();
        assert_eq!(parse_svg_dimensions(&explicit_svg), Some((480, 160)));
        assert_eq!(
            resolve_markdown_image("explicit.svg", Some(dir.path())),
            ResolvedImage::Local(explicit_svg.clone())
        );
        assert_eq!(cached_image_dimensions(&explicit_svg), Some((480, 160)));

        let vb_svg = dir.path().join("viewbox.svg");
        fs::write(
            &vb_svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320.4 180.6"><circle cx="10" cy="10" r="5"/></svg>"#,
        )
        .unwrap();
        assert_eq!(parse_svg_dimensions(&vb_svg), Some((320, 181)));

        let png = dir.path().join("tiny.png");
        write_png(&png);
        assert_eq!(
            resolve_markdown_image("tiny.png", Some(dir.path())),
            ResolvedImage::Local(png.clone())
        );
        assert_eq!(cached_image_dimensions(&png), Some((2, 2)));
    }

    #[test]
    fn standalone_image_detection_and_inspection_enforce_safety_gates() {
        assert!(is_standalone_image_path(Path::new("photo.PNG")));
        assert!(is_standalone_image_path(Path::new("vector.svg")));
        assert!(!is_standalone_image_path(Path::new("notes.md")));
        assert!(!is_standalone_image_path(Path::new("table.csv")));

        let dir = tempdir().unwrap();
        let png = dir.path().join("ok.png");
        write_png(&png);
        match inspect_standalone_image(&png) {
            StandaloneImageStatus::Ready { dimensions, .. } => {
                assert_eq!(dimensions, Some((2, 2)));
            }
            other => panic!("expected Ready PNG, got {other:?}"),
        }

        let svg = dir.path().join("ok.svg");
        fs::write(
            &svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="480" height="160"></svg>"#,
        )
        .unwrap();
        match inspect_standalone_image(&svg) {
            StandaloneImageStatus::Ready { dimensions, .. } => {
                assert_eq!(dimensions, Some((480, 160)));
            }
            other => panic!("expected Ready SVG, got {other:?}"),
        }

        let corrupt = dir.path().join("corrupt.png");
        fs::write(&corrupt, b"\x89PNG\r\n\x1a\nCORRUPT").unwrap();
        assert_eq!(
            inspect_standalone_image(&corrupt),
            StandaloneImageStatus::Unsupported
        );
        assert_eq!(
            inspect_standalone_image(&dir.path().join("missing.png")),
            StandaloneImageStatus::Missing
        );
    }
}
