//! Windows system tray integration and window show/hide helpers.

/// User actions triggered from the desktop notification area (system tray).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ShowWindow,
    OpenFile,
    Quit,
}

#[cfg(target_os = "windows")]
mod win_impl {
    use std::collections::VecDeque;
    use std::sync::Arc;

    use anyhow::Context as _;
    use parking_lot::Mutex;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{
        Icon as TrayIconImage, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder,
        TrayIconEvent,
    };
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
    };

    use super::TrayCommand;
    use crate::i18n::{Locale, strings};

    pub struct TrayController {
        _tray: TrayIcon,
        queue: Arc<Mutex<VecDeque<TrayCommand>>>,
    }

    impl TrayController {
        pub fn new(locale: Locale) -> anyhow::Result<Self> {
            let s = strings(locale);
            let icon = load_tray_icon()?;
            let menu = Menu::new();
            let item_show = MenuItem::new(s.tray_show, true, None);
            let item_open = MenuItem::new(s.tray_open_file, true, None);
            let item_quit = MenuItem::new(s.tray_quit, true, None);
            let show_id = item_show.id().clone();
            let open_id = item_open.id().clone();
            let quit_id = item_quit.id().clone();

            menu.append(&item_show)?;
            menu.append(&item_open)?;
            menu.append(&PredefinedMenuItem::separator())?;
            menu.append(&item_quit)?;

            let queue: Arc<Mutex<VecDeque<TrayCommand>>> = Arc::new(Mutex::new(VecDeque::new()));
            let q_menu = Arc::clone(&queue);
            MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
                let cmd = if ev.id == show_id {
                    Some(TrayCommand::ShowWindow)
                } else if ev.id == open_id {
                    Some(TrayCommand::OpenFile)
                } else if ev.id == quit_id {
                    Some(TrayCommand::Quit)
                } else {
                    None
                };
                if let Some(cmd) = cmd {
                    q_menu.lock().push_back(cmd);
                }
            }));

            let q_tray = Arc::clone(&queue);
            TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
                let activate = matches!(
                    ev,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    }
                );
                if activate {
                    q_tray.lock().push_back(TrayCommand::ShowWindow);
                }
            }));

            let tray = TrayIconBuilder::new()
                .with_tooltip("Gmtext")
                .with_menu(Box::new(menu))
                .with_icon(icon)
                .build()
                .context("Failed to create Windows tray icon")?;

            Ok(Self { _tray: tray, queue })
        }

        pub fn drain_commands(&self) -> Vec<TrayCommand> {
            self.queue.lock().drain(..).collect()
        }
    }

    fn load_tray_icon() -> anyhow::Result<TrayIconImage> {
        if let Ok(icon) = TrayIconImage::from_resource(1, Some((32, 32))) {
            return Ok(icon);
        }
        let png_bytes = include_bytes!("../../../assets/icons/gmtext.png");
        let decoded = image::load_from_memory(png_bytes).context("Failed to decode tray PNG")?;
        let resized = decoded.resize_exact(32, 32, image::imageops::FilterType::Lanczos3);
        let rgba = resized.into_rgba8();
        TrayIconImage::from_rgba(rgba.into_raw(), 32, 32)
            .context("Failed to create TrayIcon from RGBA")
    }

    fn extract_hwnd(window: &gpui::Window) -> Option<HWND> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        match handle.as_raw() {
            RawWindowHandle::Win32(win32) => Some(win32.hwnd.get() as HWND),
            _ => None,
        }
    }

    pub fn hide_window(window: &gpui::Window) {
        if let Some(hwnd) = extract_hwnd(window) {
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    pub fn show_and_focus_window(window: &gpui::Window) {
        if let Some(hwnd) = extract_hwnd(window) {
            unsafe {
                ShowWindow(hwnd, SW_SHOW);
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
            }
        }
        window.activate_window();
    }
}

#[cfg(not(target_os = "windows"))]
mod win_impl {
    use super::TrayCommand;
    use crate::i18n::Locale;

    pub struct TrayController;

    impl TrayController {
        pub fn new(_locale: Locale) -> anyhow::Result<Self> {
            Ok(Self)
        }

        pub fn drain_commands(&self) -> Vec<TrayCommand> {
            Vec::new()
        }
    }

    pub fn hide_window(_window: &gpui::Window) {}

    pub fn show_and_focus_window(window: &gpui::Window) {
        window.activate_window();
    }
}

pub use win_impl::{TrayController, hide_window, show_and_focus_window};
