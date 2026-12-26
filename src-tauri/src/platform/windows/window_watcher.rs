use std::cell::RefCell;
use std::io;
use std::mem::zeroed;
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use crossbeam_channel::{bounded, Sender};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows_sys::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowTextW, GetWindowThreadProcessId,
    PostThreadMessageW, TranslateMessage, EVENT_SYSTEM_FOREGROUND, MSG, WINEVENT_OUTOFCONTEXT,
    WM_QUIT,
};

use crate::core::profile::ActiveWindowInfo;
use crate::platform::{PlatformError, WindowWatcher};

thread_local! {
    static WINDOW_TX: RefCell<Option<Sender<ActiveWindowInfo>>> = const { RefCell::new(None) };
}

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

struct WinEventGuard(HWINEVENTHOOK);

impl Drop for WinEventGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                UnhookWinEvent(self.0);
            }
        }
    }
}

fn inspect_hwnd(hwnd: HWND) -> Option<ActiveWindowInfo> {
    if hwnd.is_null() {
        return None;
    }

    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid == 0 {
        return None;
    }

    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let _guard = HandleGuard(handle);

    let mut path_buf = [0u16; 512];
    let mut path_len = path_buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, path_buf.as_mut_ptr(), &mut path_len) };
    if ok == 0 || path_len == 0 {
        return None;
    }

    let full_path = String::from_utf16_lossy(&path_buf[..path_len as usize]);
    let process_name = Path::new(&full_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&full_path)
        .to_string();

    let mut title_buf = [0u16; 256];
    let title_len = unsafe { GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32) };
    let title = if title_len > 0 {
        Some(String::from_utf16_lossy(&title_buf[..title_len as usize]))
    } else {
        None
    };

    Some(ActiveWindowInfo {
        app_id: Some(process_name.clone()),
        process_name,
        title,
    })
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if event != EVENT_SYSTEM_FOREGROUND || hwnd.is_null() {
        return;
    }

    if let Some(info) = inspect_hwnd(hwnd) {
        WINDOW_TX.with(|cell| {
            if let Some(tx) = cell.borrow().as_ref() {
                let _ = tx.try_send(info);
            }
        });
    }
}

pub struct WindowsWindowWatcher {
    thread_id: Arc<AtomicU32>,
    worker: Option<JoinHandle<()>>,
}

impl WindowsWindowWatcher {
    pub fn new() -> Self {
        Self {
            thread_id: Arc::new(AtomicU32::new(0)),
            worker: None,
        }
    }
}

impl Default for WindowsWindowWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowWatcher for WindowsWindowWatcher {
    fn start(&mut self, tx: Sender<ActiveWindowInfo>) -> Result<(), PlatformError> {
        if self.worker.is_some() {
            self.stop()?;
        }

        // Push initial foreground window immediately before entering the hook loop.
        if let Some(initial) = self.current_window()? {
            let _ = tx.try_send(initial);
        }

        let (ready_tx, ready_rx) = bounded::<Result<u32, PlatformError>>(1);
        let thread_id_slot = Arc::clone(&self.thread_id);

        let handle = thread::Builder::new()
            .name("openmouse-win-events".to_string())
            .spawn(move || {
                let tid = unsafe { GetCurrentThreadId() };
                WINDOW_TX.with(|cell| *cell.borrow_mut() = Some(tx));

                let hook = unsafe {
                    SetWinEventHook(
                        EVENT_SYSTEM_FOREGROUND,
                        EVENT_SYSTEM_FOREGROUND,
                        ptr::null_mut(),
                        Some(win_event_proc),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT,
                    )
                };

                if hook.is_null() {
                    let err = io::Error::last_os_error();
                    let _ = ready_tx.send(Err(PlatformError::Backend(format!(
                        "SetWinEventHook failed: {err}"
                    ))));
                    WINDOW_TX.with(|cell| *cell.borrow_mut() = None);
                    return;
                }

                let _guard = WinEventGuard(hook);
                thread_id_slot.store(tid, Ordering::Release);
                let _ = ready_tx.send(Ok(tid));

                let mut msg: MSG = unsafe { zeroed() };
                loop {
                    let res = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
                    if res <= 0 {
                        break;
                    }
                    unsafe {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }

                WINDOW_TX.with(|cell| *cell.borrow_mut() = None);
                thread_id_slot.store(0, Ordering::Release);
            })
            .map_err(PlatformError::Io)?;

        match ready_rx.recv() {
            Ok(Ok(_)) => {
                self.worker = Some(handle);
                Ok(())
            }
            Ok(Err(err)) => {
                let _ = handle.join();
                Err(err)
            }
            Err(_) => {
                let _ = handle.join();
                Err(PlatformError::Backend(
                    "Win32 window watcher exited before initialization".to_string(),
                ))
            }
        }
    }

    fn current_window(&self) -> Result<Option<ActiveWindowInfo>, PlatformError> {
        let hwnd = unsafe { GetForegroundWindow() };
        Ok(inspect_hwnd(hwnd))
    }

    fn stop(&mut self) -> Result<(), PlatformError> {
        let tid = self.thread_id.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                PostThreadMessageW(tid, WM_QUIT, 0, 0);
            }
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        Ok(())
    }
}

impl Drop for WindowsWindowWatcher {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
