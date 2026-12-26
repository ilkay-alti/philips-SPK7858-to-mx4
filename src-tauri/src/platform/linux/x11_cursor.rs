use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CStr};
use std::mem::MaybeUninit;
use std::process::Command;
use std::ptr;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const ENTER_NOTIFY: c_int = 7;
const MOTION_NOTIFY: c_int = 6;
const INPUT_OUTPUT: c_uint = 1;
const TRUE_COLOR: c_int = 4;
const ALLOC_NONE: c_int = 0;

const CW_BACK_PIXEL: c_ulong = 1 << 1;
const CW_BORDER_PIXEL: c_ulong = 1 << 3;
const CW_OVERRIDE_REDIRECT: c_ulong = 1 << 9;
const CW_EVENT_MASK: c_ulong = 1 << 11;
const CW_COLORMAP: c_ulong = 1 << 13;

const ENTER_WINDOW_MASK: c_long = 1 << 4;
const POINTER_MOTION_MASK: c_long = 1 << 6;

const PROBE_MAX_TIMEOUT_MS: u64 = 60;
const PROBE_ENTER_STALE_WAIT_MS: u64 = 45;
const PROBE_FRESH_ENTER_SETTLE_MS: u64 = 3;
const PROBE_MOTION_SETTLE_MS: u64 = 2;

#[repr(C)]
struct XVisualInfo {
    visual: *mut c_void,
    visualid: c_ulong,
    screen: c_int,
    depth: c_int,
    class: c_int,
    red_mask: c_ulong,
    green_mask: c_ulong,
    blue_mask: c_ulong,
    colormap_size: c_int,
    bits_per_rgb: c_int,
}

#[repr(C)]
#[derive(Default)]
struct XSetWindowAttributes {
    background_pixmap: c_ulong,
    background_pixel: c_ulong,
    border_pixmap: c_ulong,
    border_pixel: c_ulong,
    bit_gravity: c_int,
    win_gravity: c_int,
    backing_store: c_int,
    backing_planes: c_ulong,
    backing_pixel: c_ulong,
    save_under: c_int,
    event_mask: c_long,
    do_not_propagate_mask: c_long,
    override_redirect: c_int,
    colormap: c_ulong,
    cursor: c_ulong,
}

#[repr(C)]
struct XEventBuf {
    pad: [c_long; 24],
}

#[repr(C)]
struct XPointerEventPrefix {
    event_type: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut c_void,
    window: c_ulong,
    root: c_ulong,
    subwindow: c_ulong,
    time: c_ulong,
    x: c_int,
    y: c_int,
    x_root: c_int,
    y_root: c_int,
}

type FnXOpenDisplay = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type FnXCloseDisplay = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnXDefaultScreen = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnXRootWindow = unsafe extern "C" fn(*mut c_void, c_int) -> c_ulong;
type FnXConnectionNumber = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnXQueryPointer = unsafe extern "C" fn(
    *mut c_void,
    c_ulong,
    *mut c_ulong,
    *mut c_ulong,
    *mut c_int,
    *mut c_int,
    *mut c_int,
    *mut c_int,
    *mut c_uint,
) -> c_int;
type FnXGetGeometry = unsafe extern "C" fn(
    *mut c_void,
    c_ulong,
    *mut c_ulong,
    *mut c_int,
    *mut c_int,
    *mut c_uint,
    *mut c_uint,
    *mut c_uint,
    *mut c_uint,
) -> c_int;
type FnXMatchVisualInfo =
    unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, *mut XVisualInfo) -> c_int;
type FnXCreateColormap = unsafe extern "C" fn(*mut c_void, c_ulong, *mut c_void, c_int) -> c_ulong;
type FnXFreeColormap = unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int;
type FnXCreateWindow = unsafe extern "C" fn(
    *mut c_void,
    c_ulong,
    c_int,
    c_int,
    c_uint,
    c_uint,
    c_uint,
    c_int,
    c_uint,
    *mut c_void,
    c_ulong,
    *mut XSetWindowAttributes,
) -> c_ulong;
type FnXDestroyWindow = unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int;
type FnXResizeWindow = unsafe extern "C" fn(*mut c_void, c_ulong, c_uint, c_uint) -> c_int;
type FnXMapRaised = unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int;
type FnXUnmapWindow = unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int;
type FnXSync = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type FnXPending = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnXNextEvent = unsafe extern "C" fn(*mut c_void, *mut XEventBuf) -> c_int;

#[allow(non_snake_case)]
struct X11Api {
    _lib: *mut c_void,
    XOpenDisplay: FnXOpenDisplay,
    XCloseDisplay: FnXCloseDisplay,
    XDefaultScreen: FnXDefaultScreen,
    XRootWindow: FnXRootWindow,
    XConnectionNumber: FnXConnectionNumber,
    XQueryPointer: FnXQueryPointer,
    XGetGeometry: FnXGetGeometry,
    XMatchVisualInfo: FnXMatchVisualInfo,
    XCreateColormap: FnXCreateColormap,
    XFreeColormap: FnXFreeColormap,
    XCreateWindow: FnXCreateWindow,
    XDestroyWindow: FnXDestroyWindow,
    XResizeWindow: FnXResizeWindow,
    XMapRaised: FnXMapRaised,
    XUnmapWindow: FnXUnmapWindow,
    XSync: FnXSync,
    XPending: FnXPending,
    XNextEvent: FnXNextEvent,
}

unsafe fn load_sym<T: Copy>(lib: *mut c_void, name: &CStr) -> Option<T> {
    let ptr = libc::dlsym(lib, name.as_ptr());
    if ptr.is_null() {
        return None;
    }
    Some(std::mem::transmute_copy::<*mut c_void, T>(&ptr))
}

impl X11Api {
    fn load() -> Option<Self> {
        // Safety: dynamic loading of standard libX11 runtime without build-time -lX11 linkage.
        unsafe {
            let lib = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
            if lib.is_null() {
                return None;
            }
            let api = Self {
                _lib: lib,
                XOpenDisplay: load_sym(lib, c"XOpenDisplay")?,
                XCloseDisplay: load_sym(lib, c"XCloseDisplay")?,
                XDefaultScreen: load_sym(lib, c"XDefaultScreen")?,
                XRootWindow: load_sym(lib, c"XRootWindow")?,
                XConnectionNumber: load_sym(lib, c"XConnectionNumber")?,
                XQueryPointer: load_sym(lib, c"XQueryPointer")?,
                XGetGeometry: load_sym(lib, c"XGetGeometry")?,
                XMatchVisualInfo: load_sym(lib, c"XMatchVisualInfo")?,
                XCreateColormap: load_sym(lib, c"XCreateColormap")?,
                XFreeColormap: load_sym(lib, c"XFreeColormap")?,
                XCreateWindow: load_sym(lib, c"XCreateWindow")?,
                XDestroyWindow: load_sym(lib, c"XDestroyWindow")?,
                XResizeWindow: load_sym(lib, c"XResizeWindow")?,
                XMapRaised: load_sym(lib, c"XMapRaised")?,
                XUnmapWindow: load_sym(lib, c"XUnmapWindow")?,
                XSync: load_sym(lib, c"XSync")?,
                XPending: load_sym(lib, c"XPending")?,
                XNextEvent: load_sym(lib, c"XNextEvent")?,
            };
            Some(api)
        }
    }
}

struct X11CursorProber {
    api: X11Api,
    display: *mut c_void,
    root: c_ulong,
    fd: c_int,
    colormap: c_ulong,
    probe_win: c_ulong,
    probe_size: (c_uint, c_uint),
}

// Safety: `X11CursorProber` owns a dedicated `Display*` protected by a `Mutex`.
unsafe impl Send for X11CursorProber {}

impl Drop for X11CursorProber {
    fn drop(&mut self) {
        unsafe {
            if self.probe_win != 0 {
                (self.api.XDestroyWindow)(self.display, self.probe_win);
            }
            if self.colormap != 0 {
                (self.api.XFreeColormap)(self.display, self.colormap);
            }
            if !self.display.is_null() {
                (self.api.XCloseDisplay)(self.display);
            }
        }
    }
}

impl X11CursorProber {
    fn init(with_probe_window: bool) -> Option<Self> {
        if std::env::var_os("DISPLAY").is_none_or(|v| v.is_empty()) {
            return None;
        }
        let api = X11Api::load()?;
        unsafe {
            let display = (api.XOpenDisplay)(ptr::null());
            if display.is_null() {
                return None;
            }
            let screen = (api.XDefaultScreen)(display);
            let root = (api.XRootWindow)(display, screen);
            let fd = (api.XConnectionNumber)(display);

            let mut prober = Self {
                api,
                display,
                root,
                fd,
                colormap: 0,
                probe_win: 0,
                probe_size: (0, 0),
            };

            if with_probe_window {
                prober.ensure_probe_window(screen);
            }

            Some(prober)
        }
    }

    fn root_geometry(&self) -> Option<(c_uint, c_uint)> {
        unsafe {
            let mut root_ret: c_ulong = 0;
            let mut x: c_int = 0;
            let mut y: c_int = 0;
            let mut w: c_uint = 0;
            let mut h: c_uint = 0;
            let mut border: c_uint = 0;
            let mut depth: c_uint = 0;
            let ok = (self.api.XGetGeometry)(
                self.display,
                self.root,
                &mut root_ret,
                &mut x,
                &mut y,
                &mut w,
                &mut h,
                &mut border,
                &mut depth,
            );
            if ok != 0 && w > 0 && h > 0 {
                Some((w, h))
            } else {
                None
            }
        }
    }

    fn ensure_probe_window(&mut self, screen: c_int) -> bool {
        if self.probe_win != 0 {
            if let Some((w, h)) = self.root_geometry() {
                if (w, h) != self.probe_size {
                    unsafe {
                        (self.api.XResizeWindow)(self.display, self.probe_win, w, h);
                    }
                    self.probe_size = (w, h);
                }
            }
            return true;
        }

        let Some((w, h)) = self.root_geometry() else {
            return false;
        };

        unsafe {
            let mut vinfo = MaybeUninit::<XVisualInfo>::zeroed();
            if (self.api.XMatchVisualInfo)(self.display, screen, 32, TRUE_COLOR, vinfo.as_mut_ptr())
                == 0
            {
                return false;
            }
            let vinfo = vinfo.assume_init();
            if vinfo.visual.is_null() {
                return false;
            }
            let colormap =
                (self.api.XCreateColormap)(self.display, self.root, vinfo.visual, ALLOC_NONE);
            let mut attrs = XSetWindowAttributes {
                background_pixel: 0,
                border_pixel: 0,
                override_redirect: 1,
                event_mask: ENTER_WINDOW_MASK | POINTER_MOTION_MASK,
                colormap,
                ..XSetWindowAttributes::default()
            };
            let mask = CW_BACK_PIXEL
                | CW_BORDER_PIXEL
                | CW_OVERRIDE_REDIRECT
                | CW_EVENT_MASK
                | CW_COLORMAP;
            let win = (self.api.XCreateWindow)(
                self.display,
                self.root,
                0,
                0,
                w,
                h,
                0,
                32,
                INPUT_OUTPUT,
                vinfo.visual,
                mask,
                &mut attrs,
            );
            if win == 0 {
                (self.api.XFreeColormap)(self.display, colormap);
                return false;
            }
            self.colormap = colormap;
            self.probe_win = win;
            self.probe_size = (w, h);
            true
        }
    }

    fn query_pointer(&self) -> Option<(i32, i32)> {
        unsafe {
            let mut root_ret: c_ulong = 0;
            let mut child_ret: c_ulong = 0;
            let mut root_x: c_int = 0;
            let mut root_y: c_int = 0;
            let mut win_x: c_int = 0;
            let mut win_y: c_int = 0;
            let mut mask: c_uint = 0;
            let ok = (self.api.XQueryPointer)(
                self.display,
                self.root,
                &mut root_ret,
                &mut child_ret,
                &mut root_x,
                &mut root_y,
                &mut win_x,
                &mut win_y,
                &mut mask,
            );
            if ok != 0 {
                Some((root_x, root_y))
            } else {
                None
            }
        }
    }

    fn drain_events(&self) {
        unsafe {
            let mut buf = MaybeUninit::<XEventBuf>::zeroed();
            while (self.api.XPending)(self.display) > 0 {
                (self.api.XNextEvent)(self.display, buf.as_mut_ptr());
            }
        }
    }

    fn query_xwayland_via_probe(&mut self) -> Option<(i32, i32)> {
        let before = self.query_pointer();
        let screen = unsafe { (self.api.XDefaultScreen)(self.display) };
        if !self.ensure_probe_window(screen) {
            return before;
        }

        self.drain_events();

        let started = Instant::now();
        let mut saw_motion = false;
        let mut latest_event: Option<(i32, i32)> = None;
        let mut first_fresh_at: Option<Instant> = None;

        unsafe {
            (self.api.XMapRaised)(self.display, self.probe_win);
            (self.api.XSync)(self.display, 0);

            let mut buf = MaybeUninit::<XEventBuf>::zeroed();
            loop {
                while (self.api.XPending)(self.display) > 0 {
                    (self.api.XNextEvent)(self.display, buf.as_mut_ptr());
                    let ev = &*(buf.as_ptr() as *const XPointerEventPrefix);
                    if ev.event_type == MOTION_NOTIFY || ev.event_type == ENTER_NOTIFY {
                        let pos = (ev.x_root, ev.y_root);
                        latest_event = Some(pos);
                        if ev.event_type == MOTION_NOTIFY {
                            saw_motion = true;
                            if first_fresh_at.is_none() {
                                first_fresh_at = Some(Instant::now());
                            }
                        } else if before != Some(pos) && first_fresh_at.is_none() {
                            first_fresh_at = Some(Instant::now());
                        }
                    }
                }

                let elapsed_ms = started.elapsed().as_millis() as u64;
                let settle_ms = first_fresh_at.map_or(0, |t| t.elapsed().as_millis() as u64);
                if should_finish_probe(saw_motion, latest_event, before, elapsed_ms, settle_ms) {
                    break;
                }

                let remaining_ms = PROBE_MAX_TIMEOUT_MS.saturating_sub(elapsed_ms).min(10) as c_int;
                let mut pfd = libc::pollfd {
                    fd: self.fd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                libc::poll(&mut pfd, 1, remaining_ms.max(1));
            }

            let final_qp = self.query_pointer();
            (self.api.XUnmapWindow)(self.display, self.probe_win);
            // Discard queued LeaveNotify/UnmapNotify generated by unmapping our invisible probe.
            (self.api.XSync)(self.display, 1);

            latest_event.or(final_qp).or(before)
        }
    }
}

/// Pure stopping heuristic for the XWayland invisible 32-bit RGBA probe loop.
///
/// XWayland occasionally emits an initial stale `EnterNotify` matching the pre-probe cached
/// `XQueryPointer` position before the compositor delivers the real live `MotionNotify` (~20–30ms).
fn should_finish_probe(
    saw_motion: bool,
    latest: Option<(i32, i32)>,
    before: Option<(i32, i32)>,
    elapsed_ms: u64,
    settle_ms: u64,
) -> bool {
    if elapsed_ms >= PROBE_MAX_TIMEOUT_MS {
        return true;
    }
    if saw_motion && settle_ms >= PROBE_MOTION_SETTLE_MS {
        return true;
    }
    if let Some(pos) = latest {
        if before != Some(pos) && settle_ms >= PROBE_FRESH_ENTER_SETTLE_MS {
            return true;
        }
        if elapsed_ms >= PROBE_ENTER_STALE_WAIT_MS {
            return true;
        }
    }
    false
}

/// Queries the real-time global pointer position via X11/XWayland using dynamically loaded
/// `libX11.so.6`.
///
/// - On native X11 (`is_wayland == false`): instant `XQueryPointer` (< 0.2ms).
/// - On XWayland (`is_wayland == true`): maps a 100% transparent 32-bit RGBA `override-redirect`
///   probe covering the virtual desktop so the Wayland compositor delivers the live cursor position
///   across all monitors with zero GNOME extension or re-login required.
pub fn query_cursor_position(is_wayland: bool) -> Option<(i32, i32)> {
    static PROBER: OnceLock<Mutex<Option<X11CursorProber>>> = OnceLock::new();
    let slot = PROBER.get_or_init(|| Mutex::new(X11CursorProber::init(is_wayland)));
    let mut guard = slot.lock().ok()?;
    let prober = guard.as_mut()?;
    if is_wayland {
        prober.query_xwayland_via_probe()
    } else {
        prober.query_pointer()
    }
}

/// Parses `hyprctl cursorpos` output (e.g. `"1920, 540"` or `"-120, 48"`).
pub fn parse_hyprland_cursorpos(output: &str) -> Option<(i32, i32)> {
    let mut parts = output.trim().split(',');
    let x = parts.next()?.trim().parse::<i32>().ok()?;
    let y = parts.next()?.trim().parse::<i32>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((x, y))
}

/// Pure-Wayland Hyprland fallback cursor query when XWayland (`DISPLAY`) is unavailable.
pub fn query_hyprland_cursor() -> Option<(i32, i32)> {
    let out = Command::new("hyprctl")
        .arg("cursorpos")
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    parse_hyprland_cursorpos(&stdout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn x11_struct_sizes_match_abi() {
        #[cfg(target_pointer_width = "64")]
        {
            assert!(size_of::<XEventBuf>() >= 192);
            assert_eq!(size_of::<XVisualInfo>(), 64);
            assert_eq!(offset_of!(XVisualInfo, visual), 0);
            assert_eq!(offset_of!(XVisualInfo, depth), 20);
            assert_eq!(size_of::<XSetWindowAttributes>(), 112);
            assert_eq!(offset_of!(XSetWindowAttributes, background_pixel), 8);
            assert_eq!(offset_of!(XSetWindowAttributes, border_pixel), 24);
            assert_eq!(offset_of!(XSetWindowAttributes, event_mask), 72);
            assert_eq!(offset_of!(XSetWindowAttributes, override_redirect), 88);
            assert_eq!(offset_of!(XSetWindowAttributes, colormap), 96);
            assert_eq!(offset_of!(XPointerEventPrefix, event_type), 0);
            assert_eq!(offset_of!(XPointerEventPrefix, x_root), 72);
            assert_eq!(offset_of!(XPointerEventPrefix, y_root), 76);
        }
    }

    #[test]
    fn probe_heuristic_waits_past_stale_enter_and_exits_on_motion() {
        // Stale EnterNotify matching `before`: keep waiting until PROBE_ENTER_STALE_WAIT_MS.
        assert!(!should_finish_probe(
            false,
            Some((1680, 540)),
            Some((1680, 540)),
            10,
            0
        ));
        assert!(should_finish_probe(
            false,
            Some((1680, 540)),
            Some((1680, 540)),
            PROBE_ENTER_STALE_WAIT_MS,
            0
        ));

        // Fresh EnterNotify with new coordinates: wait briefly for MotionNotify then finish.
        assert!(!should_finish_probe(
            false,
            Some((3167, 193)),
            Some((1680, 540)),
            20,
            1
        ));
        assert!(should_finish_probe(
            false,
            Some((3167, 193)),
            Some((1680, 540)),
            22,
            PROBE_FRESH_ENTER_SETTLE_MS
        ));

        // MotionNotify observed: finish after short coalescing settle window.
        assert!(!should_finish_probe(
            true,
            Some((3167, 193)),
            Some((3167, 193)),
            25,
            0
        ));
        assert!(should_finish_probe(
            true,
            Some((3167, 193)),
            Some((3167, 193)),
            27,
            PROBE_MOTION_SETTLE_MS
        ));

        // No events at all: finish at max timeout.
        assert!(!should_finish_probe(false, None, None, 30, 0));
        assert!(should_finish_probe(
            false,
            None,
            None,
            PROBE_MAX_TIMEOUT_MS,
            0
        ));
    }

    #[test]
    fn parses_hyprland_cursorpos_outputs() {
        assert_eq!(parse_hyprland_cursorpos("1920, 540\n"), Some((1920, 540)));
        assert_eq!(parse_hyprland_cursorpos("-120, 48"), Some((-120, 48)));
        assert_eq!(parse_hyprland_cursorpos("0,0"), Some((0, 0)));
        assert_eq!(parse_hyprland_cursorpos("12, 34, 56"), None);
        assert_eq!(parse_hyprland_cursorpos("invalid"), None);
        assert_eq!(parse_hyprland_cursorpos(""), None);
    }
}
