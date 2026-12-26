use std::cell::RefCell;
use std::io;
use std::mem::zeroed;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use crossbeam_channel::bounded;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PostThreadMessageW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, HC_ACTION, HHOOK, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT,
    WHEEL_DELTA, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_XBUTTONDOWN, WM_XBUTTONUP, XBUTTON1, XBUTTON2,
};

use crate::platform::{
    CursorPos, InputCallback, InputInterceptor, InterceptDecision, MouseButton, PlatformError,
    RawInputEvent,
};

const WHEEL_STEP: i32 = WHEEL_DELTA as i32;

struct HookThreadContext {
    callback: InputCallback,
    last_pt: Option<(i32, i32)>,
    hwheel_acc: i32,
    vwheel_acc: i32,
}

thread_local! {
    static HOOK_CTX: RefCell<Option<HookThreadContext>> = const { RefCell::new(None) };
}

fn decode_xbutton(mouse_data: u32) -> MouseButton {
    let xbutton = ((mouse_data >> 16) & 0xFFFF) as u16;
    match xbutton {
        XBUTTON1 => MouseButton::SideBack,
        XBUTTON2 => MouseButton::SideForward,
        _ => MouseButton::Extra,
    }
}

fn accumulate_wheel_detents(acc: &mut i32, mouse_data: u32) -> i32 {
    let delta = ((mouse_data >> 16) as u16) as i16 as i32;
    *acc += delta;
    let detents = *acc / WHEEL_STEP;
    *acc %= WHEEL_STEP;
    detents
}

/// Strictly non-blocking `WH_MOUSE_LL` callback:
/// - Zero I/O, zero allocations, zero sleeps, zero action execution.
/// - Ignores `LLMHF_INJECTED` events to prevent recursion.
/// - Returns `1` without calling `CallNextHookEx` to swallow intercepted events.
unsafe extern "system" fn low_level_mouse_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code != HC_ACTION as i32 || l_param == 0 {
        return CallNextHookEx(ptr::null_mut(), n_code, w_param, l_param);
    }

    let info = &*(l_param as *const MSLLHOOKSTRUCT);
    if (info.flags & LLMHF_INJECTED) != 0 {
        return CallNextHookEx(ptr::null_mut(), n_code, w_param, l_param);
    }

    let msg = w_param as u32;
    let decision = HOOK_CTX.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(ctx) = borrow.as_mut() else {
            return InterceptDecision::PassThrough;
        };

        let raw_event = match msg {
            WM_MOUSEMOVE => {
                let (x, y) = (info.pt.x, info.pt.y);
                let (dx, dy) = match ctx.last_pt {
                    Some((px, py)) => (x - px, y - py),
                    None => (0, 0),
                };
                if dx == 0 && dy == 0 {
                    ctx.last_pt = Some((x, y));
                    return InterceptDecision::PassThrough;
                }
                let ev = RawInputEvent::Move {
                    dx,
                    dy,
                    cursor: Some(CursorPos { x, y }),
                };
                let dec = (ctx.callback)(ev);
                // Keep `last_pt` anchored at the pinned OS cursor when Move is swallowed
                // so subsequent proposed coordinates yield accurate incremental deltas.
                if dec == InterceptDecision::PassThrough {
                    ctx.last_pt = Some((x, y));
                }
                return dec;
            }
            WM_LBUTTONDOWN => RawInputEvent::Button {
                button: MouseButton::Left,
                pressed: true,
            },
            WM_LBUTTONUP => RawInputEvent::Button {
                button: MouseButton::Left,
                pressed: false,
            },
            WM_RBUTTONDOWN => RawInputEvent::Button {
                button: MouseButton::Right,
                pressed: true,
            },
            WM_RBUTTONUP => RawInputEvent::Button {
                button: MouseButton::Right,
                pressed: false,
            },
            WM_MBUTTONDOWN => RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: true,
            },
            WM_MBUTTONUP => RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: false,
            },
            WM_XBUTTONDOWN | WM_XBUTTONUP => RawInputEvent::Button {
                button: decode_xbutton(info.mouseData),
                pressed: msg == WM_XBUTTONDOWN,
            },
            WM_MOUSEHWHEEL => {
                let detents = accumulate_wheel_detents(&mut ctx.hwheel_acc, info.mouseData);
                if detents == 0 {
                    return InterceptDecision::PassThrough;
                }
                RawInputEvent::Wheel {
                    delta_x: detents,
                    delta_y: 0,
                }
            }
            WM_MOUSEWHEEL => {
                let detents = accumulate_wheel_detents(&mut ctx.vwheel_acc, info.mouseData);
                if detents == 0 {
                    return InterceptDecision::PassThrough;
                }
                RawInputEvent::Wheel {
                    delta_x: 0,
                    delta_y: detents,
                }
            }
            _ => return InterceptDecision::PassThrough,
        };

        (ctx.callback)(raw_event)
    });

    if decision == InterceptDecision::Swallow {
        1
    } else {
        CallNextHookEx(ptr::null_mut(), n_code, w_param, l_param)
    }
}

struct HookGuard(HHOOK);

impl Drop for HookGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                UnhookWindowsHookEx(self.0);
            }
        }
    }
}

pub struct WindowsInputInterceptor {
    thread_id: Arc<AtomicU32>,
    worker: Option<JoinHandle<()>>,
}

impl WindowsInputInterceptor {
    pub fn new() -> Self {
        Self {
            thread_id: Arc::new(AtomicU32::new(0)),
            worker: None,
        }
    }
}

impl Default for WindowsInputInterceptor {
    fn default() -> Self {
        Self::new()
    }
}

impl InputInterceptor for WindowsInputInterceptor {
    fn start(&mut self, device_filter: &str, callback: InputCallback) -> Result<(), PlatformError> {
        if self.worker.is_some() {
            self.stop()?;
        }

        tracing::info!(
            filter = %device_filter,
            "installing global Win32 WH_MOUSE_LL hook (elevated windows require Administrator due to UIPI)"
        );

        let (ready_tx, ready_rx) = bounded::<Result<u32, PlatformError>>(1);
        let thread_id_slot = Arc::clone(&self.thread_id);

        let handle = thread::Builder::new()
            .name("openmouse-win-llhook".to_string())
            .spawn(move || {
                let tid = unsafe { GetCurrentThreadId() };
                HOOK_CTX.with(|cell| {
                    *cell.borrow_mut() = Some(HookThreadContext {
                        callback,
                        last_pt: None,
                        hwheel_acc: 0,
                        vwheel_acc: 0,
                    });
                });

                let hmod = unsafe { GetModuleHandleW(ptr::null()) };
                let hook =
                    unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), hmod, 0) };

                if hook.is_null() {
                    let err = io::Error::last_os_error();
                    let _ = ready_tx.send(Err(PlatformError::Backend(format!(
                        "SetWindowsHookExW(WH_MOUSE_LL) failed: {err}"
                    ))));
                    HOOK_CTX.with(|cell| *cell.borrow_mut() = None);
                    return;
                }

                let _guard = HookGuard(hook);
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

                HOOK_CTX.with(|cell| *cell.borrow_mut() = None);
                thread_id_slot.store(0, Ordering::Release);
            })
            .map_err(PlatformError::Io)?;

        match ready_rx.recv() {
            Ok(Ok(_tid)) => {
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
                    "Win32 hook thread exited before initialization".to_string(),
                ))
            }
        }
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

impl Drop for WindowsInputInterceptor {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_xbuttons_and_accumulates_hires_wheel_deltas() {
        assert_eq!(
            decode_xbutton((XBUTTON1 as u32) << 16),
            MouseButton::SideBack
        );
        assert_eq!(
            decode_xbutton((XBUTTON2 as u32) << 16),
            MouseButton::SideForward
        );
        assert_eq!(decode_xbutton(3u32 << 16), MouseButton::Extra);

        let mut acc = 0i32;
        // Two +60 hi-res half-detents equal +1 detent (120).
        assert_eq!(accumulate_wheel_detents(&mut acc, (60u16 as u32) << 16), 0);
        assert_eq!(accumulate_wheel_detents(&mut acc, (60u16 as u32) << 16), 1);
        assert_eq!(acc, 0);

        // Negative -120 detent in high word (two's complement i16 -> u16).
        let neg = ((-120i16) as u16 as u32) << 16;
        assert_eq!(accumulate_wheel_detents(&mut acc, neg), -1);
        assert_eq!(acc, 0);
    }
}
