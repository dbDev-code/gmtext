//! Windows user-scoped file-association integration.
//!
//! Registers Gmtext under `HKCU\Software\Classes` (ProgID, `OpenWithProgids`,
//! application capabilities and an optional Explorer `*` context-menu entry)
//! so no administrator rights are needed. Windows still owns the final
//! `.ext` -> app binding through `UserChoice`, therefore the UI opens the
//! system Default Apps page instead of writing that hash directly.
//!
//! Non-Windows builds expose the same API as a `supported: false` stub.

use std::path::{Path, PathBuf};

/// Extensions Gmtext offers to register as an opener for.
pub const ASSOCIATED_EXTENSIONS: &[&str] = &[".txt", ".log", ".md", ".json", ".toml", ".yaml"];

#[cfg(target_os = "windows")]
const PROG_ID: &str = "Gmtext.Document";
#[cfg(target_os = "windows")]
const APP_EXE: &str = "gmtext.exe";
#[cfg(target_os = "windows")]
const APP_NAME: &str = "Gmtext";

/// Per-extension effective default-handler state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionStatus {
    pub ext: &'static str,
    pub is_default: bool,
    pub current_handler: Option<String>,
}

/// Snapshot of the current machine-wide (per-user) integration state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IntegrationStatus {
    pub supported: bool,
    pub registered: bool,
    pub registered_exe: Option<PathBuf>,
    pub current_exe: Option<PathBuf>,
    pub path_mismatch: bool,
    pub is_debug_build_path: bool,
    pub context_menu_enabled: bool,
    pub extensions: Vec<ExtensionStatus>,
}

/// `"<exe>" "%1"` — safe for paths containing spaces or CJK characters.
pub fn build_open_command(exe: &Path) -> String {
    format!("\"{}\" \"%1\"", exe.display())
}

/// `"<exe>",0` — points at the executable's embedded icon resource.
pub fn build_default_icon(exe: &Path) -> String {
    format!("\"{}\",0", exe.display())
}

/// Recover the executable path from a shell open command.
pub fn extract_exe_from_command(cmd: &str) -> Option<PathBuf> {
    let cmd = cmd.trim();
    if let Some(rest) = cmd.strip_prefix('"') {
        let end = rest.find('"')?;
        let exe = rest[..end].trim();
        return (!exe.is_empty()).then(|| PathBuf::from(exe));
    }
    let lower = cmd.to_ascii_lowercase();
    let end = lower.find(".exe")? + 4;
    let exe = cmd[..end].trim();
    (!exe.is_empty()).then(|| PathBuf::from(exe))
}

/// Compare two paths the way Windows does: normalized, case-insensitive.
pub fn paths_match_windows(a: &Path, b: &Path) -> bool {
    let norm = |path: &Path| {
        let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        crate::pathnorm::normalize_lexical(&absolute)
            .to_string_lossy()
            .into_owned()
    };
    norm(a).eq_ignore_ascii_case(&norm(b))
}

/// True when the executable lives in Cargo's `target\debug` output.
pub fn is_dev_target_path(exe: &Path) -> bool {
    let normalized = exe
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    normalized.contains("\\target\\debug\\") || normalized.ends_with("\\target\\debug")
}

#[cfg(target_os = "windows")]
mod platform {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
        RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW,
        RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
    };
    use windows_sys::Win32::UI::Shell::{
        ASSOCF_NONE, ASSOCSTR, ASSOCSTR_EXECUTABLE, ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW,
        SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify,
    };

    use super::{
        APP_EXE, APP_NAME, ASSOCIATED_EXTENSIONS, ExtensionStatus, IntegrationStatus, PROG_ID,
        build_default_icon, build_open_command, extract_exe_from_command, is_dev_target_path,
        paths_match_windows,
    };

    const CLASSES: &str = "Software\\Classes";
    const CONTEXT_MENU_KEY: &str = "Software\\Classes\\*\\shell\\OpenWithGmtext";

    fn wide(value: &str) -> Vec<u16> {
        OsStr::new(value).encode_wide().chain(Some(0)).collect()
    }

    fn win_error(code: u32) -> anyhow::Error {
        anyhow::anyhow!(
            "Windows error {code}: {}",
            std::io::Error::from_raw_os_error(code as i32)
        )
    }

    fn set_value(subkey: &str, name: Option<&str>, value: &str) -> anyhow::Result<()> {
        let subkey_w = wide(subkey);
        let name_w = name.map(wide);
        let data = wide(value);
        let mut key: HKEY = std::ptr::null_mut();
        let mut disposition = 0u32;
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_WRITE,
                std::ptr::null(),
                &mut key,
                &mut disposition,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(win_error(status));
        }
        let status = unsafe {
            RegSetValueExW(
                key,
                name_w
                    .as_ref()
                    .map_or(std::ptr::null(), |name| name.as_ptr()),
                0,
                REG_SZ,
                data.as_ptr().cast::<u8>(),
                (data.len() * std::mem::size_of::<u16>()) as u32,
            )
        };
        unsafe {
            RegCloseKey(key);
        }
        if status != ERROR_SUCCESS {
            return Err(win_error(status));
        }
        Ok(())
    }

    fn get_value(subkey: &str, name: Option<&str>) -> Option<String> {
        let subkey_w = wide(subkey);
        let name_w = name.map(wide);
        let mut size = 0u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                name_w
                    .as_ref()
                    .map_or(std::ptr::null(), |name| name.as_ptr()),
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut size,
            )
        };
        if status != ERROR_SUCCESS && status != ERROR_MORE_DATA {
            return None;
        }
        if size == 0 {
            return Some(String::new());
        }
        let mut buffer = vec![0u16; size as usize / 2 + 1];
        let mut size = (buffer.len() * std::mem::size_of::<u16>()) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                name_w
                    .as_ref()
                    .map_or(std::ptr::null(), |name| name.as_ptr()),
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        let len = (size as usize / 2).min(buffer.len());
        Some(
            String::from_utf16_lossy(&buffer[..len])
                .trim_end_matches('\0')
                .to_string(),
        )
    }

    fn delete_tree(subkey: &str) -> anyhow::Result<()> {
        let subkey_w = wide(subkey);
        let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, subkey_w.as_ptr()) };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            return Err(win_error(status));
        }
        Ok(())
    }

    fn delete_value(subkey: &str, name: &str) -> anyhow::Result<()> {
        let subkey_w = wide(subkey);
        let name_w = wide(name);
        let mut key: HKEY = std::ptr::null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                KEY_READ | KEY_WRITE,
                &mut key,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        if status != ERROR_SUCCESS {
            return Err(win_error(status));
        }
        let status = unsafe { RegDeleteValueW(key, name_w.as_ptr()) };
        unsafe {
            RegCloseKey(key);
        }
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            return Err(win_error(status));
        }
        Ok(())
    }

    fn notify_shell() {
        unsafe {
            SHChangeNotify(
                SHCNE_ASSOCCHANGED as i32,
                SHCNF_IDLIST,
                std::ptr::null(),
                std::ptr::null(),
            );
        }
    }

    fn assoc_query(assoc: &str, kind: ASSOCSTR) -> Option<String> {
        let assoc_w = wide(assoc);
        let mut buffer = vec![0u16; 1024];
        let mut len = buffer.len() as u32;
        let hr = unsafe {
            AssocQueryStringW(
                ASSOCF_NONE,
                kind,
                assoc_w.as_ptr(),
                std::ptr::null(),
                buffer.as_mut_ptr(),
                &mut len,
            )
        };
        if hr < 0 {
            return None;
        }
        if len as usize > buffer.len() {
            buffer.resize(len as usize, 0);
            let mut retry_len = buffer.len() as u32;
            let hr = unsafe {
                AssocQueryStringW(
                    ASSOCF_NONE,
                    kind,
                    assoc_w.as_ptr(),
                    std::ptr::null(),
                    buffer.as_mut_ptr(),
                    &mut retry_len,
                )
            };
            if hr < 0 {
                return None;
            }
            len = retry_len;
        }
        let text = String::from_utf16_lossy(&buffer[..(len as usize).min(buffer.len())]);
        let text = text.trim_end_matches('\0').trim();
        if text.is_empty() {
            None
        } else {
            Some(text.to_string())
        }
    }

    pub fn register_file_associations(exe: &Path) -> anyhow::Result<()> {
        let open_command = build_open_command(exe);
        let icon = build_default_icon(exe);

        set_value(
            &format!("{CLASSES}\\{PROG_ID}"),
            None,
            "Gmtext Text Document",
        )?;
        set_value(&format!("{CLASSES}\\{PROG_ID}\\DefaultIcon"), None, &icon)?;
        set_value(
            &format!("{CLASSES}\\{PROG_ID}\\shell\\open\\command"),
            None,
            &open_command,
        )?;

        let app_key = format!("{CLASSES}\\Applications\\{APP_EXE}");
        set_value(&app_key, Some("FriendlyAppName"), APP_NAME)?;
        set_value(
            &format!("{app_key}\\shell\\open\\command"),
            None,
            &open_command,
        )?;

        for ext in ASSOCIATED_EXTENSIONS {
            set_value(&format!("{app_key}\\SupportedTypes"), Some(ext), "")?;
            set_value(
                &format!("{CLASSES}\\{ext}\\OpenWithProgids"),
                Some(PROG_ID),
                "",
            )?;
        }

        let capabilities = "Software\\Gmtext\\Capabilities";
        set_value(capabilities, Some("ApplicationName"), APP_NAME)?;
        set_value(
            capabilities,
            Some("ApplicationDescription"),
            "Gmtext text editor & Markdown viewer",
        )?;
        for ext in ASSOCIATED_EXTENSIONS {
            set_value(
                &format!("{capabilities}\\FileAssociations"),
                Some(ext),
                PROG_ID,
            )?;
        }
        set_value(
            "Software\\RegisteredApplications",
            Some(APP_NAME),
            capabilities,
        )?;

        notify_shell();
        Ok(())
    }

    pub fn unregister_file_associations() -> anyhow::Result<()> {
        delete_value("Software\\RegisteredApplications", APP_NAME)?;
        delete_tree("Software\\Gmtext")?;
        delete_tree(&format!("{CLASSES}\\{PROG_ID}"))?;
        delete_tree(&format!("{CLASSES}\\Applications\\{APP_EXE}"))?;
        for ext in ASSOCIATED_EXTENSIONS {
            delete_value(&format!("{CLASSES}\\{ext}\\OpenWithProgids"), PROG_ID)?;
        }
        notify_shell();
        Ok(())
    }

    pub fn set_context_menu_enabled(enabled: bool, exe: &Path, label: &str) -> anyhow::Result<()> {
        if enabled {
            set_value(CONTEXT_MENU_KEY, None, label)?;
            set_value(CONTEXT_MENU_KEY, Some("Icon"), &build_default_icon(exe))?;
            set_value(
                &format!("{CONTEXT_MENU_KEY}\\command"),
                None,
                &build_open_command(exe),
            )?;
        } else {
            delete_tree(CONTEXT_MENU_KEY)?;
        }
        notify_shell();
        Ok(())
    }

    pub fn query_integration_status() -> IntegrationStatus {
        let current_exe = std::env::current_exe().ok();
        let registered_exe =
            get_value(&format!("{CLASSES}\\{PROG_ID}\\shell\\open\\command"), None)
                .and_then(|cmd| extract_exe_from_command(&cmd));
        let path_mismatch = match (&registered_exe, &current_exe) {
            (Some(registered), Some(current)) => !paths_match_windows(registered, current),
            _ => false,
        };
        let context_menu_enabled =
            get_value(&format!("{CONTEXT_MENU_KEY}\\command"), None).is_some();

        let mut extensions = Vec::with_capacity(ASSOCIATED_EXTENSIONS.len());
        for &ext in ASSOCIATED_EXTENSIONS {
            let handler_exe = assoc_query(ext, ASSOCSTR_EXECUTABLE);
            let current_handler = assoc_query(ext, ASSOCSTR_FRIENDLYAPPNAME).or_else(|| {
                handler_exe.as_deref().and_then(|handler| {
                    Path::new(handler)
                        .file_stem()
                        .map(|stem| stem.to_string_lossy().into_owned())
                })
            });
            let is_default = handler_exe.as_deref().is_some_and(|handler| {
                let handler = Path::new(handler);
                [&registered_exe, &current_exe]
                    .into_iter()
                    .flatten()
                    .any(|candidate| paths_match_windows(handler, candidate))
            });
            extensions.push(ExtensionStatus {
                ext,
                is_default,
                current_handler,
            });
        }

        IntegrationStatus {
            supported: true,
            registered: registered_exe.is_some(),
            registered_exe,
            is_debug_build_path: current_exe.as_deref().is_some_and(is_dev_target_path),
            current_exe,
            path_mismatch,
            context_menu_enabled,
            extensions,
        }
    }

    pub fn open_windows_default_apps() -> anyhow::Result<()> {
        open::that("ms-settings:defaultapps?registeredAppUser=Gmtext")
            .or_else(|_| open::that("ms-settings:defaultapps"))
            .map_err(Into::into)
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use std::path::Path;

    use super::IntegrationStatus;

    pub fn register_file_associations(_exe: &Path) -> anyhow::Result<()> {
        Ok(())
    }

    pub fn unregister_file_associations() -> anyhow::Result<()> {
        Ok(())
    }

    pub fn set_context_menu_enabled(
        _enabled: bool,
        _exe: &Path,
        _label: &str,
    ) -> anyhow::Result<()> {
        Ok(())
    }

    pub fn query_integration_status() -> IntegrationStatus {
        IntegrationStatus::default()
    }

    pub fn open_windows_default_apps() -> anyhow::Result<()> {
        Ok(())
    }
}

pub use platform::{
    open_windows_default_apps, query_integration_status, register_file_associations,
    set_context_menu_enabled, unregister_file_associations,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_open_command_quotes_spaces_and_args() {
        let exe = Path::new("C:\\Program Files\\工具 目录\\gmtext.exe");
        assert_eq!(
            build_open_command(exe),
            format!("\"{}\" \"%1\"", exe.display())
        );
        assert!(build_open_command(exe).contains("%1"));
    }

    #[test]
    fn extract_exe_from_command_parses_quoted_and_unquoted() {
        assert_eq!(
            extract_exe_from_command("\"C:\\工具 目录\\gmtext.exe\" \"%1\""),
            Some(PathBuf::from("C:\\工具 目录\\gmtext.exe"))
        );
        assert_eq!(
            extract_exe_from_command("C:\\Tools\\gmtext.exe %1"),
            Some(PathBuf::from("C:\\Tools\\gmtext.exe"))
        );
        assert_eq!(
            extract_exe_from_command("notepad.exe"),
            Some(PathBuf::from("notepad.exe"))
        );
        assert_eq!(extract_exe_from_command(""), None);
    }

    #[test]
    fn paths_match_windows_is_case_insensitive() {
        assert!(paths_match_windows(
            Path::new("C:\\Apps\\Gmtext\\gmtext.exe"),
            Path::new("c:\\apps\\gmtext\\GMTEXT.EXE")
        ));
    }

    #[test]
    fn is_dev_target_path_detects_cargo_debug() {
        assert!(is_dev_target_path(Path::new(
            "C:\\code\\gmtext\\target\\debug\\gmtext.exe"
        )));
        assert!(!is_dev_target_path(Path::new(
            "C:\\code\\gmtext\\target\\release\\gmtext.exe"
        )));
    }
}
