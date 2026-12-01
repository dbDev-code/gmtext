//! Asynchronous, disk-cached remote image fetcher for Markdown preview.
//!
//! Fetches `http`/`https` images (including SVG badges such as `shields.io`) off the
//! UI thread with strict timeouts and byte/dimension validation via
//! [`crate::markdown::paths::validate_image_bytes`] before writing to the OS cache dir.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, OnceLock};
use std::time::Duration;

use directories::ProjectDirs;
use parking_lot::Mutex;

use crate::markdown::paths::{ImageBytesError, MAX_IMAGE_BYTES, validate_image_bytes};

const CACHE_EXTS: &[&str] = &["svg", "png", "jpg", "gif", "webp", "bmp", "tiff", "ico"];

/// Fetch lifecycle state for a remote Markdown image URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteImageState {
    Loading,
    Ready(PathBuf),
    Failed(String),
}

static REMOTE_CACHE: LazyLock<Mutex<HashMap<String, RemoteImageState>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();

static HTTP_AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .max_redirects(5)
        .build();
    config.into()
});

fn remote_cache_dir() -> &'static Path {
    CACHE_DIR.get_or_init(|| {
        ProjectDirs::from("com", "gmtext", "Gmtext")
            .map(|d| d.cache_dir().join("remote-images"))
            .unwrap_or_else(|| std::env::temp_dir().join("gmtext-remote-images"))
    })
}

/// Stable 128-bit FNV-1a dual-seed hex digest for cache filenames.
pub fn url_cache_key(url: &str) -> String {
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0xaf63_bd4c_8601_b7df;
    for (idx, &b) in url.as_bytes().iter().enumerate() {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x0100_0000_01b3);
        h2 ^= u64::from(b).wrapping_add(idx as u64);
        h2 = h2.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h1:016x}{h2:016x}")
}

fn find_cached_file_in(dir: &Path, key: &str) -> Option<PathBuf> {
    for ext in CACHE_EXTS {
        let candidate = dir.join(format!("{key}.{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Returns the in-memory cached state for `url` without touching disk.
pub fn lookup_remote_image_in_memory(url: &str) -> Option<RemoteImageState> {
    REMOTE_CACHE.lock().get(url).cloned()
}

/// Returns the current cached state for `url`, checking disk cache on first lookup.
pub fn lookup_remote_image(url: &str) -> Option<RemoteImageState> {
    if let Some(state) = lookup_remote_image_in_memory(url) {
        return Some(state);
    }

    let key = url_cache_key(url);
    if let Some(path) = find_cached_file_in(remote_cache_dir(), &key) {
        let state = RemoteImageState::Ready(path);
        REMOTE_CACHE.lock().insert(url.to_string(), state.clone());
        return Some(state);
    }
    None
}

/// Claims responsibility for resolving `url` without touching disk on the calling thread.
///
/// Returns `true` only once per URL while uncached in memory.
pub fn enqueue_remote_image_fetch(url: &str) -> bool {
    let mut guard = REMOTE_CACHE.lock();
    if guard.contains_key(url) {
        return false;
    }
    guard.insert(url.to_string(), RemoteImageState::Loading);
    true
}

/// Claims responsibility for fetching `url`.
///
/// Returns `true` only once per URL while uncached, preventing duplicate concurrent downloads.
pub fn begin_remote_image_fetch(url: &str) -> bool {
    let mut guard = REMOTE_CACHE.lock();
    if guard.contains_key(url) {
        return false;
    }
    let key = url_cache_key(url);
    if let Some(path) = find_cached_file_in(remote_cache_dir(), &key) {
        guard.insert(url.to_string(), RemoteImageState::Ready(path));
        return false;
    }
    guard.insert(url.to_string(), RemoteImageState::Loading);
    true
}

/// Checks the disk cache and otherwise downloads, validates, and caches `url` (background thread).
pub fn resolve_or_fetch_remote_image_blocking(url: &str) -> RemoteImageState {
    let key = url_cache_key(url);
    if let Some(path) = find_cached_file_in(remote_cache_dir(), &key) {
        crate::markdown::paths::cache_image_dimensions_from_disk(&path);
        let state = RemoteImageState::Ready(path);
        REMOTE_CACHE.lock().insert(url.to_string(), state.clone());
        return state;
    }
    fetch_remote_image_blocking(url)
}

/// Downloads, validates, and caches `url` synchronously (call from a background thread).
pub fn fetch_remote_image_blocking(url: &str) -> RemoteImageState {
    let state = match download_and_cache(url, remote_cache_dir()) {
        Ok(path) => {
            crate::markdown::paths::cache_image_dimensions_from_disk(&path);
            RemoteImageState::Ready(path)
        }
        Err(err) => RemoteImageState::Failed(err),
    };
    REMOTE_CACHE.lock().insert(url.to_string(), state.clone());
    state
}

/// `true` when the URL's host is `localhost` or a literal loopback/private/
/// link-local address, which a document must not be able to make the viewer probe.
///
/// shortcut: only the literal host of the first request is checked. A public DNS
/// name, a numeric form (`2130706433`, `0x7f.0.0.1`), or a redirect hop can still
/// land on a private address. `load_remote_images` is off by default for this
/// reason; add resolution + per-hop re-check before turning it on by default.
fn is_blocked_host(url: &str) -> bool {
    let Some((_, after_scheme)) = url.split_once("://") else {
        return true;
    };
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = if let Some(rest) = host_port.strip_prefix('[') {
        rest.split(']').next().unwrap_or(rest)
    } else {
        host_port.split(':').next().unwrap_or(host_port)
    };
    // `127.0.0.1.` and `localhost.` are the same host; the trailing dot is an FQDN.
    let host = host.strip_suffix('.').unwrap_or(host);
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".localhost") {
        return true;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(ip) => !is_public_ip(ip),
        Err(_) => false,
    }
}

fn is_public_ip(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || o[0] == 0
                || (o[0] == 100 && (64..128).contains(&o[1]))) // 100.64/10 carrier NAT
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(v4));
            }
            let o = v6.octets();
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (o[0] & 0xfe) == 0xfc // fc00::/7 unique local
                || (o[0] == 0xfe && (o[1] & 0xc0) == 0x80)) // fe80::/10 link local
        }
    }
}

fn download_and_cache(url: &str, cache_dir: &Path) -> Result<PathBuf, String> {
    if is_blocked_host(url) {
        return Err("Refusing to fetch a loopback, private, or link-local image host".to_string());
    }
    let mut response = HTTP_AGENT
        .get(url)
        .header("User-Agent", "Gmtext/0.1")
        .header(
            "Accept",
            "image/avif,image/webp,image/png,image/svg+xml,image/*;q=0.8,*/*;q=0.5",
        )
        .call()
        .map_err(|err| format!("HTTP request failed: {err}"))?;

    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);

    let limit = MAX_IMAGE_BYTES + 1;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("Failed to read response body: {err}"))?;

    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err("Remote image exceeds maximum size".to_string());
    }

    let ext = validate_image_bytes(&bytes, url, content_type.as_deref()).map_err(|e| match e {
        ImageBytesError::Empty => "Empty image response".to_string(),
        ImageBytesError::TooLarge => "Remote image exceeds GPU size limit".to_string(),
        ImageBytesError::Unsupported => "Unsupported or corrupt remote image".to_string(),
    })?;

    fs::create_dir_all(cache_dir).map_err(|err| format!("Cache dir error: {err}"))?;
    let key = url_cache_key(url);
    let final_path = cache_dir.join(format!("{key}.{ext}"));
    let tmp_path = cache_dir.join(format!("{key}.{ext}.tmp"));
    fs::write(&tmp_path, &bytes).map_err(|err| format!("Cache write error: {err}"))?;
    if fs::rename(&tmp_path, &final_path).is_err() {
        let _ = fs::remove_file(&final_path);
        fs::rename(&tmp_path, &final_path).map_err(|err| format!("Cache rename error: {err}"))?;
    }
    Ok(final_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn blocks_loopback_private_and_link_local_hosts() {
        for blocked in [
            "http://localhost:8080/a.png",
            "http://127.0.0.1/a.png",
            "http://169.254.169.254/latest/meta-data",
            "http://192.168.1.5/a.png",
            "http://10.0.0.2/a.png",
            "http://100.64.0.1/a.png",
            "http://[::1]/a.png",
            "http://[fd00::1]/a.png",
            "http://[::ffff:192.168.0.1]/a.png",
            "http://user:pass@10.1.2.3/a.png",
            "http://127.0.0.1./a.png",
            "http://localhost.:8080/a.png",
        ] {
            assert!(is_blocked_host(blocked), "{blocked} should be blocked");
        }
        for allowed in [
            "https://example.com/a.png",
            "https://8.8.8.8/a.png",
            "http://img.shields.io/badge/x.svg",
        ] {
            assert!(!is_blocked_host(allowed), "{allowed} should be allowed");
        }
    }

    #[test]
    fn url_cache_key_is_deterministic_and_distinct() {
        let a1 = url_cache_key("https://img.shields.io/badge/License-MIT-blue.svg");
        let a2 = url_cache_key("https://img.shields.io/badge/License-MIT-blue.svg");
        let b = url_cache_key("https://img.shields.io/badge/Rust-2024-orange.svg");
        assert_eq!(a1, a2);
        assert_eq!(a1.len(), 32);
        assert_ne!(a1, b);
    }

    #[test]
    fn begin_fetch_deduplicates_in_flight_urls() {
        let url = "https://example.invalid/dedup-test-12345.png";
        assert!(begin_remote_image_fetch(url));
        assert!(!begin_remote_image_fetch(url));
        assert_eq!(lookup_remote_image(url), Some(RemoteImageState::Loading));
    }

    #[test]
    fn disk_cache_lookup_finds_cached_extension() {
        let dir = tempdir().unwrap();
        let url = "https://example.com/badge.svg";
        let key = url_cache_key(url);
        let file = dir.path().join(format!("{key}.svg"));
        fs::write(&file, b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>").unwrap();
        assert_eq!(find_cached_file_in(dir.path(), &key), Some(file));
    }
}
