pub mod gnome_ext;
pub mod injector;
pub mod interceptor;
pub mod keymap;
pub mod window_watcher;
pub mod x11_cursor;

use std::fs;

use crate::platform::{PlatformBackend, RuntimeEnvInfo};

pub use injector::LinuxInputInjector;
pub use interceptor::{
    discover_input_devices, select_matching_device, InputDeviceDescriptor, LinuxInputInterceptor,
};
pub use window_watcher::{LinuxWindowBackend, LinuxWindowWatcher};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxSessionKind {
    Wayland,
    X11,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinuxDesktop {
    Gnome,
    Kde,
    Hyprland,
    Sway,
    Other(String),
    Unknown,
}

pub fn detect_session_kind() -> LinuxSessionKind {
    match std::env::var("XDG_SESSION_TYPE")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "wayland" => LinuxSessionKind::Wayland,
        "x11" => LinuxSessionKind::X11,
        _ => {
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                LinuxSessionKind::Wayland
            } else if std::env::var_os("DISPLAY").is_some() {
                LinuxSessionKind::X11
            } else {
                LinuxSessionKind::Unknown
            }
        }
    }
}

pub fn detect_desktop() -> LinuxDesktop {
    let raw = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let lower = raw.to_ascii_lowercase();
    if lower.contains("gnome") {
        LinuxDesktop::Gnome
    } else if lower.contains("kde") || lower.contains("plasma") {
        LinuxDesktop::Kde
    } else if lower.contains("hyprland") {
        LinuxDesktop::Hyprland
    } else if lower.contains("sway") {
        LinuxDesktop::Sway
    } else if !raw.trim().is_empty() {
        LinuxDesktop::Other(raw)
    } else {
        LinuxDesktop::Unknown
    }
}

pub fn detect_distro() -> Option<String> {
    let content = fs::read_to_string("/etc/os-release").ok()?;
    for line in content.lines() {
        if let Some(value) = line.strip_prefix("PRETTY_NAME=") {
            return Some(value.trim_matches('"').to_string());
        }
    }
    None
}

pub fn is_using_x11_windowing() -> bool {
    let gdk_backend = std::env::var("GDK_BACKEND")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if gdk_backend == "wayland" {
        return false;
    }
    if std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()) {
        return true;
    }
    detect_session_kind() == LinuxSessionKind::X11
}

pub fn detect_runtime_env() -> RuntimeEnvInfo {
    let session = detect_session_kind();
    let desktop = detect_desktop();

    let session_str = match session {
        LinuxSessionKind::Wayland => Some("wayland".to_string()),
        LinuxSessionKind::X11 => Some("x11".to_string()),
        LinuxSessionKind::Unknown => None,
    };

    let supports_global_cursor = is_using_x11_windowing()
        || (matches!(session, LinuxSessionKind::Wayland)
            && matches!(desktop, LinuxDesktop::Hyprland));

    let desktop_str = match desktop {
        LinuxDesktop::Gnome => Some("GNOME".to_string()),
        LinuxDesktop::Kde => Some("KDE".to_string()),
        LinuxDesktop::Hyprland => Some("Hyprland".to_string()),
        LinuxDesktop::Sway => Some("Sway".to_string()),
        LinuxDesktop::Other(name) => Some(name),
        LinuxDesktop::Unknown => None,
    };

    RuntimeEnvInfo {
        os: "linux".to_string(),
        distro: detect_distro(),
        session_type: session_str,
        desktop_env: desktop_str,
        supports_global_cursor,
    }
}

pub fn create_linux_backend() -> PlatformBackend {
    let desktop = detect_desktop();
    PlatformBackend {
        env_info: detect_runtime_env(),
        interceptor: Box::new(LinuxInputInterceptor::new()),
        injector: Box::new(LinuxInputInjector::new(desktop)),
        watcher: Box::new(LinuxWindowWatcher::new()),
    }
}
