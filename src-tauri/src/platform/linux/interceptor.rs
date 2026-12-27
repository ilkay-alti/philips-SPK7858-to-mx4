use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use evdev::uinput::VirtualDevice;
use evdev::{
    AttributeSet, Device, EventSummary, InputEvent, KeyCode as EvKey, MiscCode, RelativeAxisCode,
    SynchronizationCode,
};

use crate::platform::linux::keymap::evdev_key_to_mouse_button;
use crate::platform::{
    ConnectionCallback, InputCallback, InputInterceptor, InterceptDecision, PlatformError,
    RawInputEvent,
};

pub const VIRTUAL_DEVICE_PREFIX: &str = "OpenMouse Virtual";
pub const PASSTHROUGH_DEVICE_NAME: &str = "OpenMouse Virtual Passthrough Mouse";
const HI_RES_UNITS_PER_DETENT: i32 = 120;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputDeviceDescriptor {
    pub path: PathBuf,
    pub name: String,
    pub is_pointer: bool,
    pub has_side_buttons: bool,
    pub has_hwheel: bool,
}

impl InputDeviceDescriptor {
    pub fn from_device(path: PathBuf, dev: &Device) -> Self {
        let name = dev.name().unwrap_or("Unknown").to_string();
        let has_rel_xy = dev.supported_relative_axes().is_some_and(|axes| {
            axes.contains(RelativeAxisCode::REL_X) && axes.contains(RelativeAxisCode::REL_Y)
        });
        let has_left = dev
            .supported_keys()
            .is_some_and(|keys| keys.contains(EvKey::BTN_LEFT));
        let has_side_buttons = dev.supported_keys().is_some_and(|keys| {
            keys.contains(EvKey::BTN_SIDE)
                || keys.contains(EvKey::BTN_EXTRA)
                || keys.contains(EvKey::BTN_BACK)
                || keys.contains(EvKey::BTN_FORWARD)
        });
        let has_hwheel = dev.supported_relative_axes().is_some_and(|axes| {
            axes.contains(RelativeAxisCode::REL_HWHEEL)
                || axes.contains(RelativeAxisCode::REL_HWHEEL_HI_RES)
        });

        Self {
            path,
            name,
            is_pointer: has_rel_xy && has_left,
            has_side_buttons,
            has_hwheel,
        }
    }

    pub fn is_self_virtual(&self) -> bool {
        self.name.starts_with(VIRTUAL_DEVICE_PREFIX)
    }

    fn capability_score(&self) -> u8 {
        u8::from(self.has_hwheel) * 2 + u8::from(self.has_side_buttons)
    }
}

pub fn discover_input_devices() -> Vec<InputDeviceDescriptor> {
    let mut devices: Vec<InputDeviceDescriptor> = evdev::enumerate()
        .map(|(path, dev)| InputDeviceDescriptor::from_device(path, &dev))
        .collect();
    devices.sort_by(|a, b| a.path.cmp(&b.path));
    devices
}

/// Selects the best physical pointer device matching `filter`.
///
/// Tier 1: Exact case-insensitive substring match against `filter`.
/// Tier 2: Vendor/brand token fallback (e.g. `"Philips SPK7858"` -> `"Philips USB Receiver"`).
/// Tier 3: Wildcard `"*"` selects the highest-capability pointer mouse.
pub fn select_matching_device<'a>(
    devices: &'a [InputDeviceDescriptor],
    filter: &str,
) -> Option<(&'a InputDeviceDescriptor, bool)> {
    let candidates: Vec<&InputDeviceDescriptor> = devices
        .iter()
        .filter(|d| d.is_pointer && !d.is_self_virtual())
        .collect();

    if candidates.is_empty() {
        return None;
    }

    let trimmed = filter.trim();
    if trimmed == "*" {
        return candidates
            .into_iter()
            .max_by_key(|d| d.capability_score())
            .map(|d| (d, false));
    }

    let lower_filter = trimmed.to_ascii_lowercase();
    if let Some(exact) = candidates
        .iter()
        .copied()
        .filter(|d| d.name.to_ascii_lowercase().contains(&lower_filter))
        .max_by_key(|d| d.capability_score())
    {
        return Some((exact, false));
    }

    let tokens: Vec<String> = lower_filter
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| t.len() >= 3)
        .map(ToString::to_string)
        .collect();

    if tokens.len() >= 2 {
        let vendor = &tokens[0];
        if let Some(fallback) = candidates
            .iter()
            .copied()
            .filter(|d| d.name.to_ascii_lowercase().contains(vendor))
            .max_by_key(|d| d.capability_score())
        {
            return Some((fallback, true));
        }
    }

    None
}

/// Pure packet-level event router that preserves `SYN_REPORT` framing and prevents
/// hi-res horizontal/vertical wheel leaks when an axis is swallowed.
#[derive(Debug, Default)]
pub struct PacketProcessor {
    hwheel_hires_acc: i32,
    vwheel_hires_acc: i32,
    last_hwheel_swallowed: bool,
    last_vwheel_swallowed: bool,
}

impl PacketProcessor {
    pub fn process_packet(
        &mut self,
        packet: &[InputEvent],
        callback: &InputCallback,
    ) -> Vec<InputEvent> {
        let mut forwarded = Vec::with_capacity(packet.len());
        self.process_packet_into(packet, callback, &mut forwarded);
        forwarded
    }

    /// Zero-allocation hot-path packet router reusing `forwarded` across `SYN_REPORT` frames.
    pub fn process_packet_into(
        &mut self,
        packet: &[InputEvent],
        callback: &InputCallback,
        forwarded: &mut Vec<InputEvent>,
    ) {
        forwarded.clear();
        let mut dx = 0i32;
        let mut dy = 0i32;
        let mut hwheel_detent = 0i32;
        let mut hwheel_hires = 0i32;
        let mut vwheel_detent = 0i32;
        let mut vwheel_hires = 0i32;

        for ev in packet {
            if let EventSummary::RelativeAxis(_, axis, value) = ev.destructure() {
                match axis {
                    RelativeAxisCode::REL_X => dx += value,
                    RelativeAxisCode::REL_Y => dy += value,
                    RelativeAxisCode::REL_HWHEEL => hwheel_detent += value,
                    RelativeAxisCode::REL_HWHEEL_HI_RES => hwheel_hires += value,
                    RelativeAxisCode::REL_WHEEL => vwheel_detent += value,
                    RelativeAxisCode::REL_WHEEL_HI_RES => vwheel_hires += value,
                    _ => {}
                }
            }
        }

        let swallow_move = if dx != 0 || dy != 0 {
            callback(RawInputEvent::Move {
                dx,
                dy,
                cursor: None,
            }) == InterceptDecision::Swallow
        } else {
            false
        };

        let effective_dx_wheel = if hwheel_detent != 0 {
            self.hwheel_hires_acc = 0;
            hwheel_detent
        } else if hwheel_hires != 0 {
            self.hwheel_hires_acc += hwheel_hires;
            let detents = self.hwheel_hires_acc / HI_RES_UNITS_PER_DETENT;
            self.hwheel_hires_acc %= HI_RES_UNITS_PER_DETENT;
            detents
        } else {
            0
        };

        let swallow_hwheel = if effective_dx_wheel != 0 {
            let swallowed = callback(RawInputEvent::Wheel {
                delta_x: effective_dx_wheel,
                delta_y: 0,
            }) == InterceptDecision::Swallow;
            self.last_hwheel_swallowed = swallowed;
            swallowed
        } else if hwheel_hires != 0 {
            self.last_hwheel_swallowed
        } else {
            false
        };

        let effective_dy_wheel = if vwheel_detent != 0 {
            self.vwheel_hires_acc = 0;
            vwheel_detent
        } else if vwheel_hires != 0 {
            self.vwheel_hires_acc += vwheel_hires;
            let detents = self.vwheel_hires_acc / HI_RES_UNITS_PER_DETENT;
            self.vwheel_hires_acc %= HI_RES_UNITS_PER_DETENT;
            detents
        } else {
            0
        };

        let swallow_vwheel = if effective_dy_wheel != 0 {
            let swallowed = callback(RawInputEvent::Wheel {
                delta_x: 0,
                delta_y: effective_dy_wheel,
            }) == InterceptDecision::Swallow;
            self.last_vwheel_swallowed = swallowed;
            swallowed
        } else if vwheel_hires != 0 {
            self.last_vwheel_swallowed
        } else {
            false
        };

        let mut any_key_swallowed = false;
        let mut any_key_passed = false;

        for &ev in packet {
            match ev.destructure() {
                EventSummary::Synchronization(_, _, _) => {}
                EventSummary::RelativeAxis(_, axis, _) => match axis {
                    RelativeAxisCode::REL_X | RelativeAxisCode::REL_Y => {
                        if !swallow_move {
                            forwarded.push(ev);
                        }
                    }
                    RelativeAxisCode::REL_HWHEEL | RelativeAxisCode::REL_HWHEEL_HI_RES => {
                        if !swallow_hwheel {
                            forwarded.push(ev);
                        }
                    }
                    RelativeAxisCode::REL_WHEEL | RelativeAxisCode::REL_WHEEL_HI_RES => {
                        if !swallow_vwheel {
                            forwarded.push(ev);
                        }
                    }
                    _ => forwarded.push(ev),
                },
                EventSummary::Key(_, key, value) => {
                    if let Some(button) = evdev_key_to_mouse_button(key) {
                        if value == 2 {
                            continue;
                        }
                        let pressed = value != 0;
                        let decision = callback(RawInputEvent::Button { button, pressed });
                        if decision == InterceptDecision::Swallow {
                            any_key_swallowed = true;
                        } else {
                            any_key_passed = true;
                            forwarded.push(ev);
                        }
                    } else {
                        any_key_passed = true;
                        forwarded.push(ev);
                    }
                }
                EventSummary::Misc(_, MiscCode::MSC_SCAN, _) => {
                    // Defer MSC_SCAN filtering until we know if all key events in this packet were swallowed.
                    forwarded.push(ev);
                }
                _ => forwarded.push(ev),
            }
        }

        if any_key_swallowed && !any_key_passed {
            forwarded.retain(|ev| {
                !matches!(
                    ev.destructure(),
                    EventSummary::Misc(_, MiscCode::MSC_SCAN, _)
                )
            });
        }
    }
}

/// RAII guard guaranteeing `ungrab()` on normal exit, stop, or panic unwind.
struct GrabbedDevice {
    device: Device,
    path: PathBuf,
}

impl GrabbedDevice {
    fn grab(mut device: Device, path: PathBuf) -> Result<Self, PlatformError> {
        device
            .grab()
            .map_err(|err| map_evdev_io_error(err, &path))?;
        device
            .set_nonblocking(true)
            .map_err(|err| map_evdev_io_error(err, &path))?;
        Ok(Self { device, path })
    }
}

impl Drop for GrabbedDevice {
    fn drop(&mut self) {
        if self.device.is_grabbed() {
            if let Err(err) = self.device.ungrab() {
                if err.raw_os_error() == Some(libc::ENODEV) {
                    tracing::debug!(%err, path = %self.path.display(), "evdev device already detached before ungrab");
                } else {
                    tracing::warn!(%err, path = %self.path.display(), "failed to ungrab evdev device on drop");
                }
            } else {
                tracing::debug!(path = %self.path.display(), "released evdev grab cleanly");
            }
        }
    }
}

fn create_passthrough_virtual_mouse(source: &Device) -> Result<VirtualDevice, PlatformError> {
    // Mirror the physical device's InputId (bus/VID/PID/version) and properties so udev/libinput
    // applies the exact same MOUSE_DPI and pointer acceleration curve as the hardware mouse.
    let mut builder = VirtualDevice::builder()
        .map_err(map_uinput_io_error)?
        .name(PASSTHROUGH_DEVICE_NAME)
        .input_id(source.input_id());

    let props = source.properties();
    if props.iter().next().is_some() {
        builder = builder
            .with_properties(props)
            .map_err(map_uinput_io_error)?;
    }

    if let Some(keys) = source.supported_keys() {
        let mut key_set = AttributeSet::<EvKey>::new();
        for key in keys.iter() {
            key_set.insert(key);
        }
        builder = builder.with_keys(&key_set).map_err(map_uinput_io_error)?;
    }

    if let Some(axes) = source.supported_relative_axes() {
        let mut rel_set = AttributeSet::<RelativeAxisCode>::new();
        for axis in axes.iter() {
            rel_set.insert(axis);
        }
        builder = builder
            .with_relative_axes(&rel_set)
            .map_err(map_uinput_io_error)?;
    }

    if let Some(misc) = source.misc_properties() {
        let mut misc_set = AttributeSet::<MiscCode>::new();
        for code in misc.iter() {
            misc_set.insert(code);
        }
        builder = builder.with_msc(&misc_set).map_err(map_uinput_io_error)?;
    }

    builder.build().map_err(map_uinput_io_error)
}

struct StopEventFd {
    fd: i32,
}

impl StopEventFd {
    fn new() -> io::Result<Self> {
        let fd = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { fd })
    }

    fn raw_fd(&self) -> i32 {
        self.fd
    }

    fn signal(&self) {
        let one: u64 = 1;
        unsafe {
            let _ = libc::write(
                self.fd,
                (&one as *const u64).cast::<libc::c_void>(),
                std::mem::size_of::<u64>(),
            );
        }
    }
}

impl Drop for StopEventFd {
    fn drop(&mut self) {
        unsafe {
            libc::close(self.fd);
        }
    }
}

enum PollOutcome {
    DeviceReadable,
    StopRequested,
    Retry,
}

/// Blocks indefinitely in the kernel (`timeout = -1`) until either `evdev_fd` has events
/// or `stop_fd` is signaled — zero periodic wakeups while the mouse is idle.
fn wait_for_evdev_or_stop(evdev_fd: i32, stop_fd: i32) -> io::Result<PollOutcome> {
    let mut pfds = [
        libc::pollfd {
            fd: evdev_fd,
            events: libc::POLLIN,
            revents: 0,
        },
        libc::pollfd {
            fd: stop_fd,
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    let rc = unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, -1) };
    if rc < 0 {
        let err = io::Error::last_os_error();
        if err.kind() == io::ErrorKind::Interrupted {
            return Ok(PollOutcome::Retry);
        }
        return Err(err);
    }
    if (pfds[1].revents & libc::POLLIN) != 0 {
        return Ok(PollOutcome::StopRequested);
    }
    if (pfds[0].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL)) != 0 {
        return Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "evdev device hangup or error",
        ));
    }
    if (pfds[0].revents & libc::POLLIN) != 0 {
        return Ok(PollOutcome::DeviceReadable);
    }
    Ok(PollOutcome::Retry)
}

/// Pure backoff curve for hotplug / suspend-resume reconnection attempts.
fn next_reconnect_delay_ms(attempt: u32) -> i32 {
    match attempt {
        0..=4 => 500,
        5..=14 => 1500,
        _ => 3000,
    }
}

/// Sleeps up to `timeout_ms`, returning `true` immediately if `stop_fd` is signaled.
fn wait_stop_or_timeout(stop_fd: i32, timeout_ms: i32) -> bool {
    let mut pfd = libc::pollfd {
        fd: stop_fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let rc = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
    rc > 0 && (pfd.revents & libc::POLLIN) != 0
}

fn try_open_matching_device(
    device_filter: &str,
) -> Result<Option<(GrabbedDevice, VirtualDevice, InputDeviceDescriptor)>, PlatformError> {
    let devices = discover_input_devices();
    let Some((selected, used_vendor_fallback)) = select_matching_device(&devices, device_filter)
    else {
        return Ok(None);
    };

    if used_vendor_fallback {
        tracing::info!(
            filter = %device_filter,
            actual_name = %selected.name,
            path = %selected.path.display(),
            "matched pointer device via vendor token fallback"
        );
    } else {
        tracing::info!(
            name = %selected.name,
            path = %selected.path.display(),
            hwheel = selected.has_hwheel,
            side_buttons = selected.has_side_buttons,
            "matched physical pointer device"
        );
    }

    let device =
        Device::open(&selected.path).map_err(|err| map_evdev_io_error(err, &selected.path))?;
    let virtual_mouse = create_passthrough_virtual_mouse(&device)?;
    let grabbed = GrabbedDevice::grab(device, selected.path.clone())?;
    Ok(Some((grabbed, virtual_mouse, selected.clone())))
}

fn check_uinput_accessible() -> Result<(), PlatformError> {
    std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/uinput")
        .map(|_| ())
        .map_err(map_uinput_io_error)
}

fn map_evdev_io_error(err: io::Error, path: &Path) -> PlatformError {
    if err.kind() == io::ErrorKind::PermissionDenied {
        PlatformError::PermissionDenied(format!(
            "cannot access {} — run `sudo ./scripts/setup-linux-udev.sh` and re-login (input group)",
            path.display()
        ))
    } else {
        PlatformError::Io(err)
    }
}

fn map_uinput_io_error(err: io::Error) -> PlatformError {
    if err.kind() == io::ErrorKind::PermissionDenied {
        PlatformError::PermissionDenied(
            "cannot open /dev/uinput — run `sudo ./scripts/setup-linux-udev.sh` and re-login"
                .to_string(),
        )
    } else {
        PlatformError::Io(err)
    }
}

pub struct LinuxInputInterceptor {
    running: Arc<AtomicBool>,
    stop_fd: Option<Arc<StopEventFd>>,
    worker: Option<JoinHandle<()>>,
    matched_device: Option<InputDeviceDescriptor>,
    connection_cb: Option<ConnectionCallback>,
}

impl LinuxInputInterceptor {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            stop_fd: None,
            worker: None,
            matched_device: None,
            connection_cb: None,
        }
    }

    pub fn matched_device(&self) -> Option<&InputDeviceDescriptor> {
        self.matched_device.as_ref()
    }
}

impl Default for LinuxInputInterceptor {
    fn default() -> Self {
        Self::new()
    }
}

impl InputInterceptor for LinuxInputInterceptor {
    fn set_connection_callback(&mut self, cb: ConnectionCallback) {
        self.connection_cb = Some(cb);
    }
    fn start(&mut self, device_filter: &str, callback: InputCallback) -> Result<(), PlatformError> {
        if self.running.load(Ordering::Acquire) {
            self.stop()?;
        }

        let devices = discover_input_devices();
        if devices.is_empty() {
            return Err(PlatformError::PermissionDenied(
                "no readable /dev/input/event* devices — run `sudo ./scripts/setup-linux-udev.sh` and re-login (input group)".to_string(),
            ));
        }

        let initial = match try_open_matching_device(device_filter)? {
            Some((grabbed, virtual_mouse, selected)) => {
                self.matched_device = Some(selected);
                Some((grabbed, virtual_mouse))
            }
            None => {
                check_uinput_accessible()?;
                tracing::info!(
                    filter = %device_filter,
                    "pointer device not connected yet; waiting for hotplug"
                );
                None
            }
        };

        let stop_fd = Arc::new(StopEventFd::new().map_err(PlatformError::Io)?);
        let stop_fd_worker = Arc::clone(&stop_fd);

        self.stop_fd = Some(stop_fd);
        self.running.store(true, Ordering::Release);
        let running = Arc::clone(&self.running);
        let filter = device_filter.to_string();
        let connection_cb = self.connection_cb.clone();
        if let Some(ref cb) = connection_cb {
            cb(initial.is_some());
        }

        let handle = thread::Builder::new()
            .name("openmouse-evdev".to_string())
            .spawn(move || {
                let mut processor = PacketProcessor::default();
                let mut packet_buf: Vec<InputEvent> = Vec::with_capacity(16);
                let mut forwarded_buf: Vec<InputEvent> = Vec::with_capacity(16);
                let mut active = initial;
                let mut attempt: u32 = 0;
                let stop_raw_fd = stop_fd_worker.raw_fd();

                while running.load(Ordering::Acquire) {
                    if active.is_none() {
                        if wait_stop_or_timeout(stop_raw_fd, next_reconnect_delay_ms(attempt)) {
                            break;
                        }
                        if !running.load(Ordering::Acquire) {
                            break;
                        }
                        attempt = attempt.saturating_add(1);
                        match try_open_matching_device(&filter) {
                            Ok(Some((grabbed, virtual_mouse, selected))) => {
                                tracing::info!(
                                    name = %selected.name,
                                    path = %selected.path.display(),
                                    attempts = attempt,
                                    "reconnected to physical pointer device"
                                );
                                active = Some((grabbed, virtual_mouse));
                                attempt = 0;
                                if let Some(ref cb) = connection_cb {
                                    cb(true);
                                }
                            }
                            Ok(None) => {
                                tracing::debug!(
                                    filter = %filter,
                                    attempt,
                                    "pointer device still absent; continuing hotplug watch"
                                );
                            }
                            Err(err) => {
                                if attempt == 1 {
                                    tracing::warn!(
                                        %err,
                                        filter = %filter,
                                        "evdev reconnect attempt failed; will retry"
                                    );
                                } else {
                                    tracing::debug!(
                                        %err,
                                        filter = %filter,
                                        attempt,
                                        "evdev reconnect attempt failed; will retry"
                                    );
                                }
                            }
                        }
                        continue;
                    }

                    let mut disconnected = false;
                    let mut stop_requested = false;
                    if let Some((ref mut grabbed, ref mut virtual_mouse)) = active {
                        let fd = grabbed.device.as_raw_fd();
                        while running.load(Ordering::Acquire) {
                            match wait_for_evdev_or_stop(fd, stop_raw_fd) {
                                Ok(PollOutcome::DeviceReadable) => {}
                                Ok(PollOutcome::StopRequested) => {
                                    stop_requested = true;
                                    break;
                                }
                                Ok(PollOutcome::Retry) => continue,
                                Err(err) => {
                                    tracing::warn!(
                                        %err,
                                        "evdev device disconnected (USB replug or suspend); waiting to reconnect"
                                    );
                                    disconnected = true;
                                    break;
                                }
                            }

                            match grabbed.device.fetch_events() {
                                Ok(events) => {
                                    for ev in events {
                                        if matches!(
                                            ev.destructure(),
                                            EventSummary::Synchronization(
                                                _,
                                                SynchronizationCode::SYN_REPORT,
                                                _
                                            )
                                        ) {
                                            if !packet_buf.is_empty() {
                                                processor.process_packet_into(
                                                    &packet_buf,
                                                    &callback,
                                                    &mut forwarded_buf,
                                                );
                                                if !forwarded_buf.is_empty() {
                                                    if let Err(err) =
                                                        virtual_mouse.emit(&forwarded_buf)
                                                    {
                                                        tracing::error!(
                                                            %err,
                                                            "uinput passthrough emit failed"
                                                        );
                                                    }
                                                }
                                                packet_buf.clear();
                                            }
                                        } else {
                                            packet_buf.push(ev);
                                        }
                                    }
                                }
                                Err(err) if err.kind() == io::ErrorKind::WouldBlock => continue,
                                Err(err) => {
                                    tracing::warn!(
                                        %err,
                                        "evdev read failed (USB replug or suspend); waiting to reconnect"
                                    );
                                    disconnected = true;
                                    break;
                                }
                            }
                        }
                    }

                    if stop_requested {
                        break;
                    }
                    if disconnected {
                        // Drops `GrabbedDevice` (safe ungrab) and `VirtualDevice` cleanly before re-opening.
                        active = None;
                        processor = PacketProcessor::default();
                        packet_buf.clear();
                        forwarded_buf.clear();
                        attempt = 0;
                        if let Some(ref cb) = connection_cb {
                            cb(false);
                        }
                    }
                }
                // Any active `grabbed` drops here, invoking `ungrab()`.
            })
            .map_err(PlatformError::Io)?;

        self.worker = Some(handle);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), PlatformError> {
        self.running.store(false, Ordering::Release);
        if let Some(evfd) = self.stop_fd.take() {
            evfd.signal();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        Ok(())
    }
}

impl Drop for LinuxInputInterceptor {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use evdev::EventType;

    use crate::platform::MouseButton;

    fn sample_devices() -> Vec<InputDeviceDescriptor> {
        vec![
            InputDeviceDescriptor {
                path: PathBuf::from("/dev/input/event9"),
                name: "Philips USB Receiver".to_string(),
                is_pointer: false,
                has_side_buttons: false,
                has_hwheel: false,
            },
            InputDeviceDescriptor {
                path: PathBuf::from("/dev/input/event10"),
                name: "Philips USB Receiver".to_string(),
                is_pointer: true,
                has_side_buttons: true,
                has_hwheel: true,
            },
            InputDeviceDescriptor {
                path: PathBuf::from("/dev/input/event99"),
                name: PASSTHROUGH_DEVICE_NAME.to_string(),
                is_pointer: true,
                has_side_buttons: true,
                has_hwheel: true,
            },
        ]
    }

    #[test]
    fn selects_vendor_fallback_and_ignores_keyboard_and_self_virtual() {
        let devices = sample_devices();

        let (selected, fallback) = select_matching_device(&devices, "Philips SPK7858").unwrap();
        assert_eq!(selected.path, PathBuf::from("/dev/input/event10"));
        assert!(fallback);

        let (exact, exact_fallback) =
            select_matching_device(&devices, "Philips USB Receiver").unwrap();
        assert_eq!(exact.path, PathBuf::from("/dev/input/event10"));
        assert!(!exact_fallback);

        assert!(select_matching_device(&devices, PASSTHROUGH_DEVICE_NAME).is_none());
    }

    #[test]
    fn swallows_side_button_and_hwheel_including_hires_without_leaks() {
        let seen = Arc::new(Mutex::new(Vec::<RawInputEvent>::new()));
        let seen_clone = Arc::clone(&seen);

        let cb: InputCallback = Arc::new(move |ev| {
            seen_clone.lock().unwrap().push(ev);
            match ev {
                RawInputEvent::Button {
                    button: MouseButton::SideBack,
                    ..
                } => InterceptDecision::Swallow,
                RawInputEvent::Wheel { delta_x, .. } if delta_x != 0 => InterceptDecision::Swallow,
                _ => InterceptDecision::PassThrough,
            }
        });

        let mut processor = PacketProcessor::default();

        // Packet 1: movement + swallowed side button -> movement passes through, side button + scancode dropped.
        let p1 = vec![
            InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_X.0, 5),
            InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_Y.0, -3),
            InputEvent::new(EventType::MISC.0, MiscCode::MSC_SCAN.0, 0x90004),
            InputEvent::new(EventType::KEY.0, EvKey::BTN_SIDE.0, 1),
        ];
        let out1 = processor.process_packet(&p1, &cb);
        assert_eq!(out1.len(), 2);
        assert!(out1.iter().all(|e| e.event_type() == EventType::RELATIVE));

        // Packet 2: REL_HWHEEL + REL_HWHEEL_HI_RES together -> callback invoked ONCE, BOTH dropped.
        let p2 = vec![
            InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_HWHEEL.0, 1),
            InputEvent::new(
                EventType::RELATIVE.0,
                RelativeAxisCode::REL_HWHEEL_HI_RES.0,
                120,
            ),
        ];
        let out2 = processor.process_packet(&p2, &cb);
        assert!(out2.is_empty());

        let captured = seen.lock().unwrap();
        assert_eq!(
            captured.as_slice(),
            &[
                RawInputEvent::Move {
                    dx: 5,
                    dy: -3,
                    cursor: None
                },
                RawInputEvent::Button {
                    button: MouseButton::SideBack,
                    pressed: true
                },
                RawInputEvent::Wheel {
                    delta_x: 1,
                    delta_y: 0
                },
            ]
        );
    }

    #[test]
    fn accumulates_hires_only_hwheel_ticks_until_full_detent() {
        let count = Arc::new(Mutex::new(Vec::<i32>::new()));
        let count_clone = Arc::clone(&count);
        let cb: InputCallback = Arc::new(move |ev| {
            if let RawInputEvent::Wheel { delta_x, .. } = ev {
                count_clone.lock().unwrap().push(delta_x);
                return InterceptDecision::Swallow;
            }
            InterceptDecision::PassThrough
        });

        let mut processor = PacketProcessor::default();
        let half = vec![InputEvent::new(
            EventType::RELATIVE.0,
            RelativeAxisCode::REL_HWHEEL_HI_RES.0,
            60,
        )];

        // First half detent doesn't trigger yet.
        let _ = processor.process_packet(&half, &cb);
        assert!(count.lock().unwrap().is_empty());

        // Second half completes 120 units -> triggers delta_x = 1 and swallows.
        let out = processor.process_packet(&half, &cb);
        assert!(out.is_empty());
        assert_eq!(*count.lock().unwrap(), vec![1]);

        // Subsequent partial hi-res tick inherits sticky swallow state so zero scroll leaks.
        let out_partial = processor.process_packet(&half, &cb);
        assert!(out_partial.is_empty());
    }

    #[test]
    fn wildcard_picks_highest_capability_pointer_and_rejects_empty_or_unmatched() {
        assert!(select_matching_device(&[], "*").is_none());

        let mut devices = sample_devices();
        devices.push(InputDeviceDescriptor {
            path: PathBuf::from("/dev/input/event11"),
            name: "Generic Basic Mouse".to_string(),
            is_pointer: true,
            has_side_buttons: false,
            has_hwheel: false,
        });

        let (best, fallback) = select_matching_device(&devices, "*").unwrap();
        assert_eq!(best.path, PathBuf::from("/dev/input/event10"));
        assert!(!fallback);
        assert!(select_matching_device(&devices, "Logitech").is_none());
    }

    #[test]
    fn process_packet_into_reuses_buffer_ignores_repeat_and_handles_vwheel() {
        let cb: InputCallback = Arc::new(|ev| match ev {
            RawInputEvent::Wheel { delta_y, .. } if delta_y != 0 => InterceptDecision::Swallow,
            RawInputEvent::Button {
                button: MouseButton::SideBack,
                ..
            } => InterceptDecision::Swallow,
            _ => InterceptDecision::PassThrough,
        });

        let mut processor = PacketProcessor::default();
        let mut buf = Vec::with_capacity(8);

        // Key auto-repeat (value == 2) on mouse button is dropped, unmapped key passes with MSC_SCAN.
        let p_rep = vec![
            InputEvent::new(EventType::MISC.0, MiscCode::MSC_SCAN.0, 0x70004),
            InputEvent::new(EventType::KEY.0, EvKey::KEY_A.0, 1),
            InputEvent::new(EventType::KEY.0, EvKey::BTN_SIDE.0, 2),
            InputEvent::new(
                EventType::SYNCHRONIZATION.0,
                SynchronizationCode::SYN_REPORT.0,
                0,
            ),
        ];
        processor.process_packet_into(&p_rep, &cb, &mut buf);
        assert_eq!(buf.len(), 2); // MSC_SCAN + KEY_A (SYN_REPORT & repeat stripped)

        // Swallowed vertical wheel drops both REL_WHEEL and REL_WHEEL_HI_RES and clears previous buffer.
        let p_vw = vec![
            InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_WHEEL.0, -1),
            InputEvent::new(
                EventType::RELATIVE.0,
                RelativeAxisCode::REL_WHEEL_HI_RES.0,
                -120,
            ),
        ];
        processor.process_packet_into(&p_vw, &cb, &mut buf);
        assert!(buf.is_empty());
    }

    #[test]
    fn reconnect_backoff_scales_and_caps() {
        assert_eq!(next_reconnect_delay_ms(0), 500);
        assert_eq!(next_reconnect_delay_ms(4), 500);
        assert_eq!(next_reconnect_delay_ms(5), 1500);
        assert_eq!(next_reconnect_delay_ms(14), 1500);
        assert_eq!(next_reconnect_delay_ms(15), 3000);
        assert_eq!(next_reconnect_delay_ms(100), 3000);
    }

    #[test]
    fn wait_stop_or_timeout_wakes_immediately_on_stop_signal() {
        let stop_fd = StopEventFd::new().expect("eventfd should succeed on Linux");
        stop_fd.signal();
        let start = std::time::Instant::now();
        assert!(wait_stop_or_timeout(stop_fd.raw_fd(), 500));
        assert!(start.elapsed() < std::time::Duration::from_millis(100));

        let idle_fd = StopEventFd::new().expect("eventfd should succeed on Linux");
        assert!(!wait_stop_or_timeout(idle_fd.raw_fd(), 5));
    }
}
