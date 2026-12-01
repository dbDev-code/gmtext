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
    use std::future::poll_fn;
    use std::sync::Arc;
    use std::task::{Poll, Waker};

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

    struct WakeQueue<T> {
        items: VecDeque<T>,
        waker: Option<Waker>,
        closed: bool,
    }

    impl<T> WakeQueue<T> {
        fn new() -> Self {
            Self {
                items: VecDeque::new(),
                waker: None,
                closed: false,
            }
        }

        fn push(&mut self, item: T) {
            self.items.push_back(item);
            if let Some(waker) = self.waker.take() {
                waker.wake();
            }
        }

        fn drain(&mut self) -> Vec<T> {
            self.items.drain(..).collect()
        }

        fn close(&mut self) {
            self.closed = true;
            if let Some(waker) = self.waker.take() {
                waker.wake();
            }
        }
    }

    #[derive(Clone)]
    pub struct TrayCommandWaiter {
        queue: Arc<Mutex<WakeQueue<TrayCommand>>>,
    }

    impl TrayCommandWaiter {
        pub async fn recv(&self) -> Option<Vec<TrayCommand>> {
            poll_fn(|cx| {
                let mut guard = self.queue.lock();
                if !guard.items.is_empty() {
                    return Poll::Ready(Some(guard.drain()));
                }
                if guard.closed {
                    return Poll::Ready(None);
                }
                guard.waker = Some(cx.waker().clone());
                Poll::Pending
            })
            .await
        }
    }

    pub struct TrayController {
        _tray: TrayIcon,
        queue: Arc<Mutex<WakeQueue<TrayCommand>>>,
    }

    impl Drop for TrayController {
        fn drop(&mut self) {
            self.queue.lock().close();
        }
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

            let queue: Arc<Mutex<WakeQueue<TrayCommand>>> = Arc::new(Mutex::new(WakeQueue::new()));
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
                    q_menu.lock().push(cmd);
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
                    q_tray.lock().push(TrayCommand::ShowWindow);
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

        pub fn waiter(&self) -> TrayCommandWaiter {
            TrayCommandWaiter {
                queue: Arc::clone(&self.queue),
            }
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

    #[derive(Clone)]
    pub struct TrayCommandWaiter;

    impl TrayCommandWaiter {
        pub async fn recv(&self) -> Option<Vec<TrayCommand>> {
            None
        }
    }

    pub struct TrayController;

    impl TrayController {
        pub fn new(_locale: Locale) -> anyhow::Result<Self> {
            Ok(Self)
        }

        pub fn waiter(&self) -> TrayCommandWaiter {
            TrayCommandWaiter
        }
    }

    pub fn hide_window(_window: &gpui::Window) {}

    pub fn show_and_focus_window(window: &gpui::Window) {
        window.activate_window();
    }
}

pub use win_impl::{TrayController, hide_window, show_and_focus_window};
