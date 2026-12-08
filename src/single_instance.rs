//! Single-instance coordination over a Windows named pipe.
//!
//! The first process creates `\\.\pipe\Gmtext.SingleInstance.v1` with
//! `FILE_FLAG_FIRST_PIPE_INSTANCE` and serves newline-delimited JSON requests.
//! Later launches forward their command-line paths and exit, so Explorer
//! double-clicks always reuse the running window. No disk lock files or
//! network ports are involved.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::path::PathBuf;
use std::sync::Arc;
use std::task::{Poll, Waker};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// Pipe name shared by every Gmtext process for the current user.
pub const PIPE_NAME: &str = r"\\.\pipe\Gmtext.SingleInstance.v1";

/// One forwarded open request written by a secondary process.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IpcOpenRequest {
    pub paths: Vec<PathBuf>,
    pub focus: bool,
}

/// Result of the single-instance handshake at startup.
pub enum InstanceRole {
    Primary(SingleInstanceServer),
    ForwardedToPrimary,
}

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

    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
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

/// Async handle waiting for incoming single-instance IPC requests without polling.
#[derive(Clone)]
pub struct IpcRequestWaiter {
    queue: Arc<Mutex<WakeQueue<IpcOpenRequest>>>,
}

impl IpcRequestWaiter {
    /// Resolves with queued requests as soon as one arrives, or `None` when the server closes.
    pub async fn recv(&self) -> Option<Vec<IpcOpenRequest>> {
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

/// Queue owned by the primary process and awaited by the UI.
pub struct SingleInstanceServer {
    requests: Arc<Mutex<WakeQueue<IpcOpenRequest>>>,
    #[cfg(target_os = "windows")]
    shutdown: Arc<std::sync::atomic::AtomicBool>,
    #[cfg(target_os = "windows")]
    thread: Option<std::thread::JoinHandle<()>>,
}

impl SingleInstanceServer {
    fn new() -> Self {
        Self {
            requests: Arc::new(Mutex::new(WakeQueue::new())),
            #[cfg(target_os = "windows")]
            shutdown: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            #[cfg(target_os = "windows")]
            thread: None,
        }
    }

    /// Take all requests that arrived since the previous check.
    pub fn drain_requests(&self) -> Vec<IpcOpenRequest> {
        self.requests.lock().drain()
    }

    /// Returns an async waiter notified whenever the background pipe thread queues a request.
    pub fn waiter(&self) -> IpcRequestWaiter {
        IpcRequestWaiter {
            queue: Arc::clone(&self.requests),
        }
    }
}

impl Drop for SingleInstanceServer {
    fn drop(&mut self) {
        self.requests.lock().close();
        #[cfg(target_os = "windows")]
        platform::stop_server(&self.shutdown, self.thread.take());
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;

    use parking_lot::Mutex;
    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GENERIC_WRITE,
        GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers,
        OPEN_EXISTING, PIPE_ACCESS_INBOUND, ReadFile, WriteFile,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_TYPE_BYTE, PIPE_WAIT, WaitNamedPipeW,
    };

    use super::{InstanceRole, IpcOpenRequest, PIPE_NAME, SingleInstanceServer, WakeQueue};

    const BUFFER_SIZE: u32 = 64 * 1024;

    fn wide(value: &str) -> Vec<u16> {
        OsStr::new(value).encode_wide().chain(Some(0)).collect()
    }

    fn create_pipe(first_instance: bool) -> HANDLE {
        let name = wide(PIPE_NAME);
        let open_mode = if first_instance {
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            PIPE_ACCESS_INBOUND
        };
        unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                open_mode,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                BUFFER_SIZE,
                BUFFER_SIZE,
                0,
                std::ptr::null(),
            )
        }
    }

    fn read_request(pipe: HANDLE) -> Option<IpcOpenRequest> {
        let mut payload = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let mut read = 0u32;
            let ok = unsafe {
                ReadFile(
                    pipe,
                    chunk.as_mut_ptr(),
                    chunk.len() as u32,
                    &mut read,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 || read == 0 {
                break;
            }
            payload.extend_from_slice(&chunk[..read as usize]);
            if payload.contains(&b'\n') || payload.len() >= 1024 * 1024 {
                break;
            }
        }
        let text = String::from_utf8_lossy(&payload);
        serde_json::from_str(text.lines().next()?).ok()
    }

    fn serve(
        pipe_addr: usize,
        queue: Arc<Mutex<WakeQueue<IpcOpenRequest>>>,
        shutdown: Arc<AtomicBool>,
    ) {
        let pipe = pipe_addr as HANDLE;
        loop {
            if shutdown.load(Ordering::Acquire) {
                break;
            }
            let connected = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) };
            if connected == 0 {
                let error = unsafe { GetLastError() };
                // A client may connect before ConnectNamedPipe is called.
                if error != ERROR_PIPE_CONNECTED && error != ERROR_NO_DATA {
                    break;
                }
            }
            if shutdown.load(Ordering::Acquire) {
                unsafe {
                    DisconnectNamedPipe(pipe);
                }
                break;
            }
            if let Some(request) = read_request(pipe) {
                queue.lock().push(request);
            }
            unsafe {
                DisconnectNamedPipe(pipe);
            }
        }
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(pipe);
        }
    }

    pub(super) fn stop_server(shutdown: &Arc<AtomicBool>, handle: Option<thread::JoinHandle<()>>) {
        shutdown.store(true, Ordering::Release);
        let Some(join) = handle else {
            return;
        };
        let name = wide(PIPE_NAME);
        for attempt in 0..40 {
            if join.is_finished() {
                break;
            }
            let wake = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_WRITE,
                    0,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    std::ptr::null_mut(),
                )
            };
            if wake != INVALID_HANDLE_VALUE {
                unsafe {
                    windows_sys::Win32::Foundation::CloseHandle(wake);
                }
            }
            if attempt == 0 {
                thread::yield_now();
            } else {
                thread::sleep(Duration::from_millis(5));
            }
        }
        if join.is_finished() {
            let _ = join.join();
        }
    }

    fn forward(initial_paths: &[PathBuf]) -> anyhow::Result<()> {
        // Resolve against the *sender's* working directory before the primary reads it.
        let request = IpcOpenRequest {
            paths: initial_paths
                .iter()
                .map(|path| std::path::absolute(path).unwrap_or_else(|_| path.clone()))
                .collect(),
            focus: true,
        };
        let mut payload = serde_json::to_vec(&request)?;
        payload.push(b'\n');

        let name = wide(PIPE_NAME);
        let mut last_error = 0u32;
        for _ in 0..20 {
            let handle = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_WRITE,
                    0,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    std::ptr::null_mut(),
                )
            };
            if handle != INVALID_HANDLE_VALUE {
                let mut offset = 0;
                while offset < payload.len() {
                    let mut written = 0u32;
                    let ok = unsafe {
                        WriteFile(
                            handle,
                            payload[offset..].as_ptr(),
                            (payload.len() - offset) as u32,
                            &mut written,
                            std::ptr::null_mut(),
                        )
                    };
                    if ok == 0 || written == 0 {
                        unsafe {
                            windows_sys::Win32::Foundation::CloseHandle(handle);
                        }
                        anyhow::bail!("failed to write single-instance request");
                    }
                    offset += written as usize;
                }
                unsafe {
                    FlushFileBuffers(handle);
                    windows_sys::Win32::Foundation::CloseHandle(handle);
                }
                return Ok(());
            }

            last_error = unsafe { GetLastError() };
            if last_error == ERROR_PIPE_BUSY {
                unsafe {
                    WaitNamedPipeW(name.as_ptr(), 200);
                }
            } else if last_error == ERROR_FILE_NOT_FOUND {
                thread::sleep(Duration::from_millis(50));
            } else {
                break;
            }
        }
        anyhow::bail!("could not reach the primary instance (error {last_error})")
    }

    pub fn acquire_or_forward(initial_paths: &[PathBuf]) -> InstanceRole {
        let mut pipe = create_pipe(true);
        if pipe == INVALID_HANDLE_VALUE {
            if forward(initial_paths).is_ok() {
                return InstanceRole::ForwardedToPrimary;
            }
            // The primary is gone or unreachable: retry as an ordinary pipe.
            pipe = create_pipe(false);
            if pipe == INVALID_HANDLE_VALUE {
                // Degrade to a normal launch rather than preventing startup.
                return InstanceRole::Primary(SingleInstanceServer::new());
            }
        }

        let mut server = SingleInstanceServer::new();
        let queue = Arc::clone(&server.requests);
        let shutdown = Arc::clone(&server.shutdown);
        let pipe_addr = pipe as usize;
        server.thread = Some(thread::spawn(move || serve(pipe_addr, queue, shutdown)));
        InstanceRole::Primary(server)
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use std::path::PathBuf;

    use super::{InstanceRole, SingleInstanceServer};

    pub fn acquire_or_forward(_initial_paths: &[PathBuf]) -> InstanceRole {
        InstanceRole::Primary(SingleInstanceServer::new())
    }
}

pub use platform::acquire_or_forward;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_request_json_roundtrip_handles_cjk_and_spaces() {
        let request = IpcOpenRequest {
            paths: vec![
                PathBuf::from("C:\\资料 目录\\日志 文件.log"),
                PathBuf::from("D:\\notes\\read me.md"),
            ],
            focus: true,
        };
        let json = serde_json::to_string(&request).unwrap();
        assert!(!json.contains('\n'));
        let decoded: IpcOpenRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, request);
    }
}
