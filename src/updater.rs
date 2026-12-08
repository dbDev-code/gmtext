//! Pure-Rust update checker and in-app binary self-updater.
//!
//! Queries GitHub's latest Release API, extracts locale-appropriate release notes,
//! downloads platform packages with byte caps, verifies SHA-256 checksums against
//! `SHA256SUMS.txt`, and atomically swaps the running executable when writable.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail};
use flate2::read::{DeflateDecoder, GzDecoder};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::file_assoc::is_dev_target_path;
use crate::i18n::Locale;

pub const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/dbDev-code/gmtext/releases/latest";
pub const GITHUB_RELEASES_URL: &str = "https://github.com/dbDev-code/gmtext/releases";
pub const UPDATE_CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;
pub const MAX_RELEASE_JSON_BYTES: u64 = 256 * 1024;
pub const MAX_CHECKSUM_BYTES: u64 = 64 * 1024;
pub const MAX_ARCHIVE_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_BINARY_BYTES: u64 = 128 * 1024 * 1024;
const CHECKSUMS_ASSET_NAME: &str = "SHA256SUMS.txt";

static CHECK_HTTP_AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(15)))
        .max_redirects(5)
        .build();
    config.into()
});

static DOWNLOAD_HTTP_AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(12)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .max_redirects(5)
        .build();
    config.into()
});

/// Semantic version (`major.minor.patch[-pre]`) for comparing release tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw
            .trim()
            .strip_prefix('v')
            .or_else(|| raw.trim().strip_prefix('V'))
            .unwrap_or(raw.trim());
        let (core, pre) = match trimmed.split_once('-') {
            Some((c, p)) if !p.trim().is_empty() => (c, Some(p.trim().to_owned())),
            Some((c, _)) => (c, None),
            None => (trimmed, None),
        };
        let core = core.split('+').next().unwrap_or(core);
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next()?.parse::<u64>().ok()?;
        let patch = parts.next()?.parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }

    pub fn is_newer_than(&self, current: &Self) -> bool {
        let base_cmp = (self.major, self.minor, self.patch).cmp(&(
            current.major,
            current.minor,
            current.patch,
        ));
        match base_cmp {
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Equal => match (&self.pre, &current.pre) {
                (None, Some(_)) => true,
                (Some(_), None) => false,
                (Some(a), Some(b)) => compare_prerelease(a, b) == std::cmp::Ordering::Greater,
                (None, None) => false,
            },
        }
    }
}

fn compare_prerelease(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut pa = a.split('.');
    let mut pb = b.split('.');
    loop {
        match (pa.next(), pb.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(sa), Some(sb)) => {
                let cmp = match (sa.parse::<u64>(), sb.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => sa.cmp(sb),
                };
                if cmp != Ordering::Equal {
                    return cmp;
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub release_url: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
    pub checksums_url: Option<String>,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckResult {
    UpToDate,
    Available(UpdateInfo),
}

/// Localized reason why automatic in-app replacement falls back to manual download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManualUpdateReason {
    DevBuild,
    UnsupportedPlatform,
    MissingChecksum,
    ReadOnlyDir,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateApplyOutcome {
    ReadyToRestart {
        version: String,
        exe_path: PathBuf,
    },
    ManualRequired {
        release_url: String,
        reason: ManualUpdateReason,
    },
    Cancelled,
}

/// UI-facing update lifecycle shared between `GmtextApp` and `SettingsModal`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateUiState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Downloading {
        info: UpdateInfo,
        downloaded: u64,
        total: Option<u64>,
    },
    ReadyToRestart {
        version: String,
        exe_path: PathBuf,
    },
    ManualRequired {
        info: UpdateInfo,
        reason: ManualUpdateReason,
    },
    Failed(String),
}

impl UpdateUiState {
    pub fn available_info(&self) -> Option<&UpdateInfo> {
        match self {
            UpdateUiState::Available(info)
            | UpdateUiState::Downloading { info, .. }
            | UpdateUiState::ManualRequired { info, .. } => Some(info),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

/// Returns the fixed Release archive asset name matching the current platform.
pub const fn platform_asset_name() -> Option<&'static str> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("gmtext-windows-x64.zip")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("gmtext-macos-arm64.tar.gz")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("gmtext-linux-x64.tar.gz")
    } else {
        None
    }
}

const fn platform_binary_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "gmtext.exe"
    } else {
        "gmtext"
    }
}

pub fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn should_auto_check(auto_enabled: bool, last_check: Option<u64>, now_epoch: u64) -> bool {
    if !auto_enabled {
        return false;
    }
    match last_check {
        None => true,
        Some(prev) => now_epoch.saturating_sub(prev) >= UPDATE_CHECK_INTERVAL_SECS,
    }
}

/// Extracts up to 4 readable summary bullets matching the active locale from release notes.
pub fn extract_release_summary(body: &str, locale: Locale) -> String {
    let want_cn = matches!(locale, Locale::ZhCn);
    let mut active_section = !body.contains("<h2 id=\"en\">");
    let mut lines = Vec::new();

    for raw in body.lines() {
        let trimmed = raw.trim();
        if trimmed.contains("<h2 id=\"cn\"") {
            active_section = want_cn;
            continue;
        }
        if trimmed.contains("<h2 id=\"en\"") {
            active_section = !want_cn;
            continue;
        }
        if !active_section {
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let clean = rest.trim().replace('`', "");
            if !clean.is_empty() {
                lines.push(format!("• {clean}"));
                if lines.len() >= 4 {
                    break;
                }
            }
        }
    }

    lines.join("\n")
}

/// Parses a standard `sha256sum` file (`<hex>  <filename>` or `<hex> *<filename>`).
pub fn parse_sha256sums(text: &str, filename: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let hex = parts.next()?.trim();
        let name = parts.next()?.trim().trim_start_matches('*');
        let base = Path::new(name)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(name);
        if hex.len() == 64
            && hex.chars().all(|c| c.is_ascii_hexdigit())
            && base.eq_ignore_ascii_case(filename)
        {
            return Some(hex.to_ascii_lowercase());
        }
    }
    None
}

enum FetchOutcome {
    Done {
        bytes: Vec<u8>,
        sha256_hex: Option<String>,
    },
    Cancelled,
}

fn fetch_bytes_limited<F>(
    agent: &ureq::Agent,
    url: &str,
    user_agent: &str,
    max_bytes: u64,
    accept: Option<&str>,
    cancel: Option<&AtomicBool>,
    on_progress: Option<F>,
) -> anyhow::Result<FetchOutcome>
where
    F: Fn(u64, Option<u64>),
{
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Ok(FetchOutcome::Cancelled);
    }

    let mut req = agent.get(url).header("User-Agent", user_agent);
    if let Some(accept) = accept {
        req = req.header("Accept", accept);
    }
    let resp = req
        .call()
        .with_context(|| format!("HTTP request failed for {url}"))?;

    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Ok(FetchOutcome::Cancelled);
    }

    let total = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if let Some(len) = total
        && len > max_bytes
    {
        bail!("response exceeds size limit ({len} > {max_bytes} bytes)");
    }

    let mut reader = resp.into_body().into_reader().take(max_bytes + 1);
    let mut buf = Vec::with_capacity(
        total
            .map(|n| n.min(4 * 1024 * 1024) as usize)
            .unwrap_or(16 * 1024),
    );
    let mut chunk = [0u8; 64 * 1024];
    let mut hasher = Sha256::new();
    let compute_hash = on_progress.is_some();

    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Ok(FetchOutcome::Cancelled);
        }
        let read = reader.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        if buf.len() as u64 + read as u64 > max_bytes {
            bail!("download exceeded limit ({max_bytes} bytes)");
        }
        buf.extend_from_slice(&chunk[..read]);
        if compute_hash {
            hasher.update(&chunk[..read]);
        }
        if let Some(ref cb) = on_progress {
            cb(buf.len() as u64, total);
        }
    }

    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Ok(FetchOutcome::Cancelled);
    }

    let sha256_hex = compute_hash.then(|| format_hex(&hasher.finalize()));
    Ok(FetchOutcome::Done {
        bytes: buf,
        sha256_hex,
    })
}

fn format_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Checks GitHub's latest release for a newer version than `current_version`.
pub fn check_for_update(
    current_version: &str,
    locale: Locale,
) -> anyhow::Result<UpdateCheckResult> {
    let current = SemVer::parse(current_version)
        .with_context(|| format!("invalid current version: {current_version}"))?;
    let ua = format!("gmtext/{current_version}");
    let FetchOutcome::Done { bytes: raw, .. } = fetch_bytes_limited::<fn(u64, Option<u64>)>(
        &CHECK_HTTP_AGENT,
        GITHUB_LATEST_RELEASE_API,
        &ua,
        MAX_RELEASE_JSON_BYTES,
        Some("application/vnd.github+json"),
        None,
        None,
    )?
    else {
        bail!("update check unexpectedly cancelled");
    };
    let release: GithubRelease =
        serde_json::from_slice(&raw).context("failed to parse GitHub release JSON")?;
    if release.draft || release.prerelease {
        return Ok(UpdateCheckResult::UpToDate);
    }

    let Some(remote) = SemVer::parse(&release.tag_name) else {
        return Ok(UpdateCheckResult::UpToDate);
    };
    if !remote.is_newer_than(&current) {
        return Ok(UpdateCheckResult::UpToDate);
    }

    let release_url = if release.html_url.starts_with("https://") {
        release.html_url
    } else {
        GITHUB_RELEASES_URL.to_owned()
    };

    let wanted = platform_asset_name();
    let matched_asset = wanted.and_then(|name| {
        release.assets.iter().find(|a| {
            a.name.eq_ignore_ascii_case(name) && a.browser_download_url.starts_with("https://")
        })
    });
    let checksums_url = release
        .assets
        .iter()
        .find(|a| {
            a.name.eq_ignore_ascii_case(CHECKSUMS_ASSET_NAME)
                && a.browser_download_url.starts_with("https://")
        })
        .map(|a| a.browser_download_url.clone());

    let summary = release
        .body
        .as_deref()
        .map(|b| extract_release_summary(b, locale))
        .unwrap_or_default();

    Ok(UpdateCheckResult::Available(UpdateInfo {
        version: release.tag_name,
        release_url,
        asset_name: matched_asset.map(|a| a.name.clone()),
        asset_url: matched_asset.map(|a| a.browser_download_url.clone()),
        asset_size: matched_asset.map(|a| a.size),
        checksums_url,
        summary,
    }))
}

fn is_safe_entry_name(name: &str) -> bool {
    let normalized = name.replace('\\', "/");
    if normalized.is_empty() || normalized.ends_with('/') || normalized.starts_with('/') {
        return false;
    }
    Path::new(&normalized)
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

fn entry_basename_matches(entry_name: &str, target_name: &str) -> bool {
    if !is_safe_entry_name(entry_name) {
        return false;
    }
    let normalized = entry_name.replace('\\', "/");
    Path::new(&normalized)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|base| base.eq_ignore_ascii_case(target_name))
}

fn read_u16_le(bytes: &[u8], offset: usize) -> anyhow::Result<u16> {
    let slice = bytes
        .get(offset..offset + 2)
        .context("unexpected EOF reading u16")?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> anyhow::Result<u32> {
    let slice = bytes
        .get(offset..offset + 4)
        .context("unexpected EOF reading u32")?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Extracts `target_name` (Stored or Deflate) from a ZIP buffer safely without C dependencies.
pub fn extract_binary_from_zip(
    zip_bytes: &[u8],
    target_name: &str,
    max_bytes: u64,
) -> anyhow::Result<Vec<u8>> {
    if zip_bytes.len() < 22 {
        bail!("archive is too small to be a valid ZIP");
    }
    let min_eocd = zip_bytes.len().saturating_sub(22 + 65_535);
    let max_eocd = zip_bytes.len() - 22;
    let eocd_pos = (min_eocd..=max_eocd)
        .rev()
        .find(|&pos| zip_bytes.get(pos..pos + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]))
        .context("missing ZIP end-of-central-directory record")?;

    let entry_count = usize::from(read_u16_le(zip_bytes, eocd_pos + 10)?);
    let cd_size = read_u32_le(zip_bytes, eocd_pos + 12)? as usize;
    let cd_offset = read_u32_le(zip_bytes, eocd_pos + 16)? as usize;
    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|&end| end <= eocd_pos)
        .context("corrupt ZIP central directory bounds")?;

    let mut cursor = cd_offset;
    for _ in 0..entry_count {
        if cursor >= cd_end {
            break;
        }
        if zip_bytes.get(cursor..cursor + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            bail!("invalid ZIP central directory signature");
        }
        let method = read_u16_le(zip_bytes, cursor + 10)?;
        let comp_size = read_u32_le(zip_bytes, cursor + 20)? as usize;
        let uncomp_size = u64::from(read_u32_le(zip_bytes, cursor + 24)?);
        let name_len = usize::from(read_u16_le(zip_bytes, cursor + 28)?);
        let extra_len = usize::from(read_u16_le(zip_bytes, cursor + 30)?);
        let comment_len = usize::from(read_u16_le(zip_bytes, cursor + 32)?);
        let local_offset = read_u32_le(zip_bytes, cursor + 42)? as usize;

        let name_start = cursor
            .checked_add(46)
            .filter(|&end| end <= cd_end)
            .context("corrupt ZIP central directory header")?;
        let name_end = name_start
            .checked_add(name_len)
            .filter(|&end| end <= cd_end)
            .context("corrupt ZIP entry name bounds")?;
        let next_cursor = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .filter(|&end| end <= cd_end)
            .context("corrupt ZIP entry lengths")?;

        let name = std::str::from_utf8(&zip_bytes[name_start..name_end])
            .context("non-UTF-8 filename inside ZIP")?;
        if entry_basename_matches(name, target_name) {
            if uncomp_size > max_bytes {
                bail!("binary in ZIP exceeds size limit ({uncomp_size} > {max_bytes})");
            }
            if zip_bytes.get(local_offset..local_offset + 4) != Some(&[0x50, 0x4b, 0x03, 0x04]) {
                bail!("invalid ZIP local file header");
            }
            let local_name_len = usize::from(read_u16_le(zip_bytes, local_offset + 26)?);
            let local_extra_len = usize::from(read_u16_le(zip_bytes, local_offset + 28)?);
            let data_start = local_offset
                .checked_add(30 + local_name_len + local_extra_len)
                .context("ZIP data offset overflow")?;
            let data_end = data_start
                .checked_add(comp_size)
                .filter(|&end| end <= zip_bytes.len())
                .context("ZIP entry payload out of bounds")?;
            let payload = &zip_bytes[data_start..data_end];

            return match method {
                0 => {
                    if payload.len() as u64 > max_bytes {
                        bail!(
                            "stored ZIP binary exceeds size limit ({} > {max_bytes})",
                            payload.len()
                        );
                    }
                    Ok(payload.to_vec())
                }
                8 => {
                    let mut out = Vec::with_capacity(uncomp_size.min(64 * 1024 * 1024) as usize);
                    let mut decoder = DeflateDecoder::new(payload).take(max_bytes + 1);
                    decoder.read_to_end(&mut out)?;
                    if out.len() as u64 > max_bytes {
                        bail!("decompressed ZIP binary exceeds safety limit");
                    }
                    Ok(out)
                }
                other => bail!("unsupported ZIP compression method: {other}"),
            };
        }

        cursor = next_cursor;
    }

    bail!("target binary '{target_name}' was not found inside ZIP")
}

fn parse_tar_octal(field: &[u8]) -> Option<u64> {
    let s = std::str::from_utf8(field)
        .ok()?
        .trim_matches(|c: char| c == '\0' || c == ' ');
    if s.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(s, 8).ok()
}

/// Extracts `target_name` from a gzipped tar archive (`.tar.gz`) safely.
pub fn extract_binary_from_targz(
    tgz_bytes: &[u8],
    target_name: &str,
    max_bytes: u64,
) -> anyhow::Result<Vec<u8>> {
    let mut gz = GzDecoder::new(tgz_bytes);
    let mut header = [0u8; 512];

    loop {
        match gz.read_exact(&mut header) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(err) => return Err(err.into()),
        }

        if header.iter().all(|&b| b == 0) {
            break;
        }

        let name_raw = &header[..100];
        let name_end = name_raw.iter().position(|&b| b == 0).unwrap_or(100);
        let name =
            std::str::from_utf8(&name_raw[..name_end]).context("non-UTF-8 tar entry name")?;
        let size = parse_tar_octal(&header[124..136]).context("invalid tar entry size")?;
        let typeflag = header[156];

        let is_regular = typeflag == b'0' || typeflag == 0;
        if is_regular && entry_basename_matches(name, target_name) {
            if size > max_bytes {
                bail!("binary in archive exceeds size limit ({size} > {max_bytes})");
            }
            let mut out = Vec::with_capacity(size.min(64 * 1024 * 1024) as usize);
            gz.by_ref().take(size).read_to_end(&mut out)?;
            if out.len() as u64 != size {
                bail!("truncated tar entry for '{target_name}'");
            }
            return Ok(out);
        }

        let padded = size.div_ceil(512) * 512;
        if padded > 0 {
            let copied = io::copy(&mut gz.by_ref().take(padded), &mut io::sink())?;
            if copied != padded {
                bail!("unexpected EOF skipping tar entry '{name}'");
            }
        }
    }

    bail!("target binary '{target_name}' was not found inside tar.gz")
}

fn exe_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(format!(".{suffix}"));
    PathBuf::from(os)
}

fn dir_is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".gmtext-write-probe-{}", std::process::id()));
    match File::create(&probe) {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Removes `<current_exe>.old` left behind by a previous Windows self-update.
pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = exe_with_suffix(&exe, "old");
        let _ = fs::remove_file(old);
    }
}

/// Checks off the UI thread whether self-update can replace the current binary in place.
pub fn preflight_manual_reason(info: &UpdateInfo) -> Option<ManualUpdateReason> {
    let Ok(current_exe) = std::env::current_exe() else {
        return Some(ManualUpdateReason::ReadOnlyDir);
    };
    if is_dev_target_path(&current_exe) {
        return Some(ManualUpdateReason::DevBuild);
    }
    if info.asset_name.is_none() || info.asset_url.is_none() {
        return Some(ManualUpdateReason::UnsupportedPlatform);
    }
    if info.checksums_url.is_none() {
        return Some(ManualUpdateReason::MissingChecksum);
    }
    let Some(exe_dir) = current_exe.parent() else {
        return Some(ManualUpdateReason::ReadOnlyDir);
    };
    if !dir_is_writable(exe_dir) {
        return Some(ManualUpdateReason::ReadOnlyDir);
    }
    None
}

/// Downloads, SHA-256 verifies, and stages/swaps the new binary when writable.
pub fn download_and_apply_update<F>(
    info: &UpdateInfo,
    current_version: &str,
    cancel: &AtomicBool,
    on_progress: F,
) -> anyhow::Result<UpdateApplyOutcome>
where
    F: Fn(u64, Option<u64>),
{
    if cancel.load(Ordering::Relaxed) {
        return Ok(UpdateApplyOutcome::Cancelled);
    }
    if let Some(reason) = preflight_manual_reason(info) {
        return Ok(UpdateApplyOutcome::ManualRequired {
            release_url: info.release_url.clone(),
            reason,
        });
    }

    let current_exe = std::env::current_exe().context("cannot determine current executable")?;
    let (Some(asset_name), Some(asset_url), Some(checksums_url)) =
        (&info.asset_name, &info.asset_url, &info.checksums_url)
    else {
        return Ok(UpdateApplyOutcome::ManualRequired {
            release_url: info.release_url.clone(),
            reason: ManualUpdateReason::UnsupportedPlatform,
        });
    };

    let ua = format!("gmtext/{current_version}");
    let FetchOutcome::Done {
        bytes: checksum_raw,
        ..
    } = fetch_bytes_limited::<fn(u64, Option<u64>)>(
        &CHECK_HTTP_AGENT,
        checksums_url,
        &ua,
        MAX_CHECKSUM_BYTES,
        None,
        Some(cancel),
        None,
    )
    .context("failed to download SHA256SUMS.txt")?
    else {
        return Ok(UpdateApplyOutcome::Cancelled);
    };
    let checksum_text =
        String::from_utf8(checksum_raw).context("SHA256SUMS.txt is not valid UTF-8")?;
    let expected_hex = parse_sha256sums(&checksum_text, asset_name)
        .with_context(|| format!("missing SHA-256 entry for {asset_name}"))?;

    let FetchOutcome::Done {
        bytes: archive_bytes,
        sha256_hex,
    } = fetch_bytes_limited(
        &DOWNLOAD_HTTP_AGENT,
        asset_url,
        &ua,
        MAX_ARCHIVE_BYTES,
        None,
        Some(cancel),
        Some(on_progress),
    )
    .context("failed to download release archive")?
    else {
        return Ok(UpdateApplyOutcome::Cancelled);
    };
    let actual_hex = sha256_hex.unwrap_or_default();
    if !actual_hex.eq_ignore_ascii_case(&expected_hex) {
        bail!("SHA-256 mismatch for {asset_name}");
    }

    if cancel.load(Ordering::Relaxed) {
        return Ok(UpdateApplyOutcome::Cancelled);
    }

    let target_name = platform_binary_name();
    let binary_bytes = if asset_name.to_ascii_lowercase().ends_with(".zip") {
        extract_binary_from_zip(&archive_bytes, target_name, MAX_BINARY_BYTES)?
    } else if asset_name.to_ascii_lowercase().ends_with(".tar.gz") {
        extract_binary_from_targz(&archive_bytes, target_name, MAX_BINARY_BYTES)?
    } else {
        bail!("unsupported package format: {asset_name}");
    };

    if cancel.load(Ordering::Relaxed) {
        return Ok(UpdateApplyOutcome::Cancelled);
    }

    let staged_new = exe_with_suffix(&current_exe, "new");
    let write_stage = (|| -> anyhow::Result<()> {
        let mut file = File::create(&staged_new)
            .with_context(|| format!("failed to create staged binary {}", staged_new.display()))?;
        file.write_all(&binary_bytes)?;
        file.sync_all()?;
        set_executable_permissions(&staged_new)?;
        Ok(())
    })();
    if let Err(err) = write_stage {
        let _ = fs::remove_file(&staged_new);
        return Err(err);
    }

    if cancel.load(Ordering::Relaxed) {
        let _ = fs::remove_file(&staged_new);
        return Ok(UpdateApplyOutcome::Cancelled);
    }

    swap_staged_binary(&current_exe, &staged_new)?;

    Ok(UpdateApplyOutcome::ReadyToRestart {
        version: info.version.clone(),
        exe_path: current_exe,
    })
}

#[cfg(unix)]
fn set_executable_permissions(path: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(path)?.permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms)?;
    Ok(())
}

#[cfg(not(unix))]
fn set_executable_permissions(_path: &Path) -> anyhow::Result<()> {
    Ok(())
}

#[cfg(target_os = "windows")]
fn swap_staged_binary(current_exe: &Path, staged_new: &Path) -> anyhow::Result<()> {
    let old_exe = exe_with_suffix(current_exe, "old");
    if old_exe.exists() {
        let _ = fs::remove_file(&old_exe);
    }
    fs::rename(current_exe, &old_exe).with_context(|| {
        let _ = fs::remove_file(staged_new);
        "failed to move current executable aside"
    })?;
    if let Err(err) = fs::rename(staged_new, current_exe) {
        let _ = fs::rename(&old_exe, current_exe);
        let _ = fs::remove_file(staged_new);
        return Err(err).context("failed to activate new executable");
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn swap_staged_binary(current_exe: &Path, staged_new: &Path) -> anyhow::Result<()> {
    fs::rename(staged_new, current_exe).with_context(|| {
        let _ = fs::remove_file(staged_new);
        "failed to replace executable"
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::{DeflateEncoder, GzEncoder};

    #[test]
    fn semver_parsing_and_comparison() {
        let v013 = SemVer::parse("0.1.3").unwrap();
        let v014 = SemVer::parse("v0.1.4").unwrap();
        let v013_alpha2 = SemVer::parse("v0.1.3-alpha.2").unwrap();
        let v013_alpha10 = SemVer::parse("v0.1.3-alpha.10").unwrap();
        let v013_beta1 = SemVer::parse("v0.1.3-beta.1").unwrap();

        assert!(v014.is_newer_than(&v013));
        assert!(!v013.is_newer_than(&v013));
        assert!(!v013.is_newer_than(&v014));
        assert!(v013.is_newer_than(&v013_alpha2));
        assert!(!v013_alpha2.is_newer_than(&v013));
        assert!(v013_alpha10.is_newer_than(&v013_alpha2));
        assert!(!v013_alpha2.is_newer_than(&v013_alpha10));
        assert!(v013_beta1.is_newer_than(&v013_alpha10));
        assert!(SemVer::parse("invalid").is_none());
    }

    #[test]
    fn download_and_apply_honors_precancel_without_network() {
        let info = UpdateInfo {
            version: "v9.9.9".to_owned(),
            release_url: GITHUB_RELEASES_URL.to_owned(),
            asset_name: Some("gmtext-windows-x64.zip".to_owned()),
            asset_url: Some("https://127.0.0.1:0/never-called".to_owned()),
            asset_size: Some(1024),
            checksums_url: Some("https://127.0.0.1:0/SHA256SUMS.txt".to_owned()),
            summary: String::new(),
        };
        let cancel = AtomicBool::new(true);
        let outcome = download_and_apply_update(&info, "0.1.3", &cancel, |_, _| {}).unwrap();
        assert_eq!(outcome, UpdateApplyOutcome::Cancelled);
    }

    #[test]
    fn should_auto_check_respects_toggle_and_24h_throttle() {
        assert!(!should_auto_check(false, None, 1_000_000));
        assert!(should_auto_check(true, None, 1_000_000));
        assert!(!should_auto_check(true, Some(1_000_000), 1_001_000));
        assert!(should_auto_check(
            true,
            Some(1_000_000),
            1_000_000 + UPDATE_CHECK_INTERVAL_SECS
        ));
    }

    #[test]
    fn parse_sha256sums_handles_standard_and_binary_star_lines() {
        let text = "\
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  gmtext-linux-x64.tar.gz\n\
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa *dist/gmtext-windows-x64.zip\n\
not-hex gmtext-macos-arm64.tar.gz\n";
        assert_eq!(
            parse_sha256sums(text, "gmtext-linux-x64.tar.gz").as_deref(),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
        assert_eq!(
            parse_sha256sums(text, "gmtext-windows-x64.zip").as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert!(parse_sha256sums(text, "gmtext-macos-arm64.tar.gz").is_none());
    }

    #[test]
    fn extract_release_summary_picks_locale_bullets_safely() {
        let body = "\
[中文](#cn) | [English](#en)\n\
<h2 id=\"cn\">新增功能</h2>\n\
- 支持 `在线更新`\n\
- 第二条\n\
<h2 id=\"en\">New Features</h2>\n\
- Add self-update\n";
        assert_eq!(
            extract_release_summary(body, Locale::ZhCn),
            "• 支持 在线更新\n• 第二条"
        );
        assert_eq!(
            extract_release_summary(body, Locale::En),
            "• Add self-update"
        );
    }

    fn build_test_zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();

        for (name, data, deflate) in entries {
            let local_offset = out.len() as u32;
            let payload = if *deflate {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
                enc.write_all(data).unwrap();
                enc.finish().unwrap()
            } else {
                data.to_vec()
            };
            let method: u16 = if *deflate { 8 } else { 0 };
            let name_bytes = name.as_bytes();

            // Local header
            out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes()); // time/date
            out.extend_from_slice(&0u32.to_le_bytes()); // crc unused by extractor
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&payload);

            // Central directory entry
            central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&local_offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }

        let cd_offset = out.len() as u32;
        out.extend_from_slice(&central);

        // EOCD
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn extract_binary_from_zip_handles_deflated_and_rejects_traversal() {
        let zip = build_test_zip(&[
            ("../gmtext.exe", b"evil", false),
            ("bin/gmtext.exe", b"hello-gmtext-exe", true),
        ]);
        let extracted = extract_binary_from_zip(&zip, "gmtext.exe", 1024).unwrap();
        assert_eq!(extracted, b"hello-gmtext-exe");

        assert!(extract_binary_from_zip(&zip, "gmtext.exe", 4).is_err());

        let evil_only = build_test_zip(&[("../gmtext.exe", b"evil", false)]);
        assert!(extract_binary_from_zip(&evil_only, "gmtext.exe", 1024).is_err());

        let stored = build_test_zip(&[("gmtext.exe", b"0123456789", false)]);
        assert!(extract_binary_from_zip(&stored, "gmtext.exe", 5).is_err());
        assert_eq!(
            extract_binary_from_zip(&stored, "gmtext.exe", 10).unwrap(),
            b"0123456789"
        );
    }

    #[test]
    fn extract_binary_from_targz_extracts_target_binary_and_enforces_limit() {
        let mut tar = Vec::new();
        let payload = b"#!/bin/sh\necho gmtext\n";
        let mut header = [0u8; 512];
        let name = b"./gmtext";
        header[..name.len()].copy_from_slice(name);
        let size_str = format!("{:011o}\0", payload.len());
        header[124..136].copy_from_slice(size_str.as_bytes());
        header[156] = b'0';
        tar.extend_from_slice(&header);
        tar.extend_from_slice(payload);
        let pad = (512 - (payload.len() % 512)) % 512;
        tar.resize(tar.len() + pad, 0);
        tar.resize(tar.len() + 1024, 0);

        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(&tar).unwrap();
        let tgz = gz.finish().unwrap();

        let extracted = extract_binary_from_targz(&tgz, "gmtext", 1024).unwrap();
        assert_eq!(extracted, payload);
        assert!(extract_binary_from_targz(&tgz, "gmtext", 4).is_err());
    }
}
