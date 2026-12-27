use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::Sender;
use serde::Deserialize;

use crate::core::profile::ActiveWindowInfo;
use crate::platform::linux::{detect_desktop, detect_session_kind, LinuxDesktop, LinuxSessionKind};
use crate::platform::{PlatformError, WindowWatcher};

const WATCH_POLL_INTERVAL_MS: u64 = 300;

fn probe_gnome_wayland_backend() -> LinuxWindowBackend {
    if crate::platform::linux::gnome_ext::is_active() {
        LinuxWindowBackend::GnomeOpenMouseDbus
    } else if query_gnome_focused_window().is_some() {
        LinuxWindowBackend::GnomeFocusedWindowDbus
    } else if query_gnome_window_calls().is_some() {
        LinuxWindowBackend::GnomeWindowCallsDbus
    } else {
        LinuxWindowBackend::Unavailable
    }
}

fn run_watch_loop(
    backend: LinuxWindowBackend,
    running: &Arc<AtomicBool>,
    tx: &Sender<ActiveWindowInfo>,
) {
    let mut last: Option<ActiveWindowInfo> = None;
    while running.load(Ordering::Acquire) {
        if let Some(current) = query_active_window(backend) {
            if last.as_ref() != Some(&current) {
                last = Some(current.clone());
                if tx.send(current).is_err() {
                    break;
                }
            }
        }
        thread::sleep(Duration::from_millis(WATCH_POLL_INTERVAL_MS));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxWindowBackend {
    GnomeOpenMouseDbus,
    GnomeFocusedWindowDbus,
    GnomeWindowCallsDbus,
    X11Xprop,
    HyprlandIpc,
    SwayIpc,
    Unavailable,
}

pub struct LinuxWindowWatcher {
    pub session: LinuxSessionKind,
    pub desktop: LinuxDesktop,
    backend: LinuxWindowBackend,
    running: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl LinuxWindowWatcher {
    pub fn new() -> Self {
        let session = detect_session_kind();
        let desktop = detect_desktop();
        Self {
            session,
            desktop,
            backend: LinuxWindowBackend::Unavailable,
            running: Arc::new(AtomicBool::new(false)),
            worker: None,
        }
    }

    pub fn probe_backend(&self) -> LinuxWindowBackend {
        match self.session {
            LinuxSessionKind::X11 => {
                if command_succeeds("xprop", &["-root", "_NET_ACTIVE_WINDOW"]) {
                    LinuxWindowBackend::X11Xprop
                } else {
                    LinuxWindowBackend::Unavailable
                }
            }
            LinuxSessionKind::Wayland => match self.desktop {
                LinuxDesktop::Gnome => probe_gnome_wayland_backend(),
                LinuxDesktop::Hyprland => {
                    if command_succeeds("hyprctl", &["activewindow", "-j"]) {
                        LinuxWindowBackend::HyprlandIpc
                    } else {
                        LinuxWindowBackend::Unavailable
                    }
                }
                LinuxDesktop::Sway => {
                    if command_succeeds("swaymsg", &["-t", "get_tree"]) {
                        LinuxWindowBackend::SwayIpc
                    } else {
                        LinuxWindowBackend::Unavailable
                    }
                }
                _ => LinuxWindowBackend::Unavailable,
            },
            LinuxSessionKind::Unknown => LinuxWindowBackend::Unavailable,
        }
    }
}

impl Default for LinuxWindowWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowWatcher for LinuxWindowWatcher {
    fn start(&mut self, tx: Sender<ActiveWindowInfo>) -> Result<(), PlatformError> {
        if self.running.load(Ordering::Acquire) {
            self.stop()?;
        }

        let backend = self.probe_backend();
        self.backend = backend;

        if backend == LinuxWindowBackend::Unavailable {
            if self.session == LinuxSessionKind::Wayland && self.desktop == LinuxDesktop::Gnome {
                tracing::debug!(
                    "GNOME Wayland active window D-Bus backend not ready at startup; retrying for up to 30s"
                );
                self.running.store(true, Ordering::Release);
                let running = Arc::clone(&self.running);
                let handle = thread::Builder::new()
                    .name("openmouse-winwatch".to_string())
                    .spawn(move || {
                        const MAX_RETRIES: u32 = 15;
                        const RETRY_DELAY_MS: u64 = 2000;
                        const SLEEP_SLICE_MS: u64 = 250;

                        let mut resolved = LinuxWindowBackend::Unavailable;
                        for _ in 0..MAX_RETRIES {
                            let mut waited = 0;
                            while waited < RETRY_DELAY_MS {
                                if !running.load(Ordering::Acquire) {
                                    return;
                                }
                                thread::sleep(Duration::from_millis(SLEEP_SLICE_MS));
                                waited += SLEEP_SLICE_MS;
                            }
                            let candidate = probe_gnome_wayland_backend();
                            if candidate != LinuxWindowBackend::Unavailable {
                                resolved = candidate;
                                break;
                            }
                        }

                        if resolved == LinuxWindowBackend::Unavailable {
                            tracing::info!(
                                "GNOME Wayland restricts active window queries by default; install 'Focused Window D-Bus' or 'Window Calls' GNOME extension for app-specific profiles (using Default profile)"
                            );
                            return;
                        }

                        tracing::info!(
                            backend = ?resolved,
                            "connected to Linux active window watcher after startup delay"
                        );
                        run_watch_loop(resolved, &running, &tx);
                    })
                    .map_err(PlatformError::Io)?;
                self.worker = Some(handle);
                return Ok(());
            }

            tracing::info!(
                session = ?self.session,
                desktop = ?self.desktop,
                "no active window query backend detected; using Default profile"
            );
            return Ok(());
        }

        tracing::info!(?backend, "started Linux active window watcher");
        self.running.store(true, Ordering::Release);
        let running = Arc::clone(&self.running);

        let handle = thread::Builder::new()
            .name("openmouse-winwatch".to_string())
            .spawn(move || run_watch_loop(backend, &running, &tx))
            .map_err(PlatformError::Io)?;

        self.worker = Some(handle);
        Ok(())
    }

    fn current_window(&self) -> Result<Option<ActiveWindowInfo>, PlatformError> {
        let backend = if self.backend == LinuxWindowBackend::Unavailable {
            self.probe_backend()
        } else {
            self.backend
        };
        Ok(query_active_window(backend))
    }

    fn stop(&mut self) -> Result<(), PlatformError> {
        self.running.store(false, Ordering::Release);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        Ok(())
    }
}

impl Drop for LinuxWindowWatcher {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn query_active_window(backend: LinuxWindowBackend) -> Option<ActiveWindowInfo> {
    match backend {
        LinuxWindowBackend::GnomeOpenMouseDbus => {
            crate::platform::linux::gnome_ext::query_focused_window()
        }
        LinuxWindowBackend::GnomeFocusedWindowDbus => query_gnome_focused_window(),
        LinuxWindowBackend::GnomeWindowCallsDbus => query_gnome_window_calls(),
        LinuxWindowBackend::X11Xprop => query_x11_xprop(),
        LinuxWindowBackend::HyprlandIpc => query_hyprland(),
        LinuxWindowBackend::SwayIpc => query_sway(),
        LinuxWindowBackend::Unavailable => None,
    }
}

fn command_succeeds(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd)
        .args(args)
        .output()
        .is_ok_and(|out| out.status.success())
}

fn run_command_stdout(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

fn read_proc_comm(pid: u32) -> Option<String> {
    let comm = fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    let trimmed = comm.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Unwraps `gdbus call` output of the form `('{"wm_class":...}',)`.
fn unwrap_gdbus_string_tuple(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix("('")
        .and_then(|s| s.strip_suffix("',)"))
        .or_else(|| {
            trimmed
                .strip_prefix("(\"")
                .and_then(|s| s.strip_suffix("\",)"))
        })?;
    Some(
        inner
            .replace("\\'", "'")
            .replace("\\\"", "\"")
            .replace("\\\\", "\\"),
    )
}

#[derive(Debug, Deserialize)]
struct GnomeFocusedWindowDto {
    #[serde(default)]
    wm_class: Option<String>,
    #[serde(default)]
    wm_class_instance: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    pid: Option<u32>,
}

pub fn parse_gnome_focused_window_output(raw: &str) -> Option<ActiveWindowInfo> {
    let json_str = unwrap_gdbus_string_tuple(raw)?;
    let dto: GnomeFocusedWindowDto = serde_json::from_str(&json_str).ok()?;
    let process_name = dto
        .pid
        .and_then(read_proc_comm)
        .or_else(|| dto.wm_class_instance.clone())
        .or_else(|| dto.wm_class.clone())?;
    Some(ActiveWindowInfo {
        process_name,
        app_id: dto.wm_class.or(dto.wm_class_instance),
        title: dto.title,
    })
}

fn query_gnome_focused_window() -> Option<ActiveWindowInfo> {
    let out = run_command_stdout(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            "org.gnome.Shell",
            "--object-path",
            "/org/gnome/shell/extensions/FocusedWindow",
            "--method",
            "org.gnome.shell.extensions.FocusedWindow.Get",
        ],
    )?;
    parse_gnome_focused_window_output(&out)
}

#[derive(Debug, Deserialize)]
struct GnomeWindowCallsEntry {
    #[serde(default)]
    focus: bool,
    #[serde(default)]
    wm_class: Option<String>,
    #[serde(default)]
    wm_class_instance: Option<String>,
    #[serde(default)]
    pid: Option<u32>,
}

pub fn parse_gnome_window_calls_output(raw: &str) -> Option<ActiveWindowInfo> {
    let json_str = unwrap_gdbus_string_tuple(raw)?;
    let entries: Vec<GnomeWindowCallsEntry> = serde_json::from_str(&json_str).ok()?;
    let focused = entries.into_iter().find(|e| e.focus)?;
    let process_name = focused
        .pid
        .and_then(read_proc_comm)
        .or_else(|| focused.wm_class_instance.clone())
        .or_else(|| focused.wm_class.clone())?;
    Some(ActiveWindowInfo {
        process_name,
        app_id: focused.wm_class.or(focused.wm_class_instance),
        title: None,
    })
}

fn query_gnome_window_calls() -> Option<ActiveWindowInfo> {
    let out = run_command_stdout(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            "org.gnome.Shell",
            "--object-path",
            "/org/gnome/Shell/Extensions/Windows",
            "--method",
            "org.gnome.Shell.Extensions.Windows.List",
        ],
    )?;
    parse_gnome_window_calls_output(&out)
}

pub fn parse_xprop_active_window_id(raw: &str) -> Option<String> {
    let id = raw.split('#').nth(1)?.trim().split(',').next()?.trim();
    if id.is_empty() || id == "0x0" {
        None
    } else {
        Some(id.to_string())
    }
}

pub fn parse_xprop_window_props(raw: &str) -> Option<ActiveWindowInfo> {
    let mut pid: Option<u32> = None;
    let mut wm_class: Option<String> = None;
    let mut title: Option<String> = None;

    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("_NET_WM_PID(CARDINAL) = ") {
            pid = rest.trim().parse::<u32>().ok();
        } else if let Some(rest) = line.strip_prefix("WM_CLASS(STRING) = ") {
            let parts: Vec<&str> = rest
                .split(',')
                .map(|s| s.trim().trim_matches('"'))
                .filter(|s| !s.is_empty())
                .collect();
            if let Some(last) = parts.last() {
                wm_class = Some((*last).to_string());
            }
        } else if let Some(rest) = line.strip_prefix("_NET_WM_NAME(UTF8_STRING) = ") {
            title = Some(rest.trim().trim_matches('"').to_string());
        }
    }

    let process_name = pid.and_then(read_proc_comm).or_else(|| wm_class.clone())?;
    Some(ActiveWindowInfo {
        process_name,
        app_id: wm_class,
        title,
    })
}

fn query_x11_xprop() -> Option<ActiveWindowInfo> {
    let root_out = run_command_stdout("xprop", &["-root", "_NET_ACTIVE_WINDOW"])?;
    let win_id = parse_xprop_active_window_id(&root_out)?;
    let props = run_command_stdout(
        "xprop",
        &["-id", &win_id, "_NET_WM_PID", "WM_CLASS", "_NET_WM_NAME"],
    )?;
    parse_xprop_window_props(&props)
}

#[derive(Debug, Deserialize)]
struct HyprlandWindowDto {
    #[serde(default)]
    class: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    pid: Option<u32>,
}

pub fn parse_hyprland_output(raw: &str) -> Option<ActiveWindowInfo> {
    let dto: HyprlandWindowDto = serde_json::from_str(raw).ok()?;
    let process_name = dto
        .pid
        .and_then(read_proc_comm)
        .or_else(|| dto.class.clone())?;
    Some(ActiveWindowInfo {
        process_name,
        app_id: dto.class,
        title: dto.title,
    })
}

fn query_hyprland() -> Option<ActiveWindowInfo> {
    let out = run_command_stdout("hyprctl", &["activewindow", "-j"])?;
    parse_hyprland_output(&out)
}

#[derive(Debug, Deserialize)]
struct SwayNode {
    #[serde(default)]
    focused: bool,
    #[serde(default)]
    app_id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    pid: Option<u32>,
    #[serde(default)]
    nodes: Vec<SwayNode>,
    #[serde(default)]
    floating_nodes: Vec<SwayNode>,
}

fn find_focused_sway_node(node: &SwayNode) -> Option<&SwayNode> {
    if node.focused {
        return Some(node);
    }
    for child in node.nodes.iter().chain(node.floating_nodes.iter()) {
        if let Some(found) = find_focused_sway_node(child) {
            return Some(found);
        }
    }
    None
}

fn query_sway() -> Option<ActiveWindowInfo> {
    let out = run_command_stdout("swaymsg", &["-t", "get_tree"])?;
    let root: SwayNode = serde_json::from_str(&out).ok()?;
    let focused = find_focused_sway_node(&root)?;
    let process_name = focused
        .pid
        .and_then(read_proc_comm)
        .or_else(|| focused.app_id.clone())?;
    Some(ActiveWindowInfo {
        process_name,
        app_id: focused.app_id.clone(),
        title: focused.name.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gnome_focused_window_dbus_payload() {
        let raw = r#"('{"wm_class":"org.mozilla.firefox","wm_class_instance":"Navigator","title":"GitHub"}',)"#;
        let info = parse_gnome_focused_window_output(raw).unwrap();
        assert_eq!(info.app_id.as_deref(), Some("org.mozilla.firefox"));
        assert_eq!(info.title.as_deref(), Some("GitHub"));
    }

    #[test]
    fn parses_gnome_window_calls_payload() {
        let raw = r#"('[{"wm_class":"kitty","focus":false},{"wm_class":"code-oss","wm_class_instance":"code","focus":true}]',)"#;
        let info = parse_gnome_window_calls_output(raw).unwrap();
        assert_eq!(info.process_name, "code");
        assert_eq!(info.app_id.as_deref(), Some("code-oss"));
    }

    #[test]
    fn parses_xprop_id_and_properties() {
        assert_eq!(
            parse_xprop_active_window_id("_NET_ACTIVE_WINDOW(WINDOW): window id # 0x2a00003"),
            Some("0x2a00003".to_string())
        );
        assert_eq!(
            parse_xprop_active_window_id("_NET_ACTIVE_WINDOW(WINDOW): window id # 0x0"),
            None
        );

        let props = r#"
WM_CLASS(STRING) = "Navigator", "firefox"
_NET_WM_NAME(UTF8_STRING) = "Rust Docs"
"#;
        let info = parse_xprop_window_props(props).unwrap();
        assert_eq!(info.process_name, "firefox");
        assert_eq!(info.app_id.as_deref(), Some("firefox"));
        assert_eq!(info.title.as_deref(), Some("Rust Docs"));
    }

    #[test]
    fn parses_hyprland_activewindow_json() {
        let raw = r#"{"class":"brave-browser","title":"Docs"}"#;
        let info = parse_hyprland_output(raw).unwrap();
        assert_eq!(info.process_name, "brave-browser");
        assert_eq!(info.app_id.as_deref(), Some("brave-browser"));
    }

    #[test]
    fn rejects_empty_malformed_or_unfocused_window_payloads() {
        assert!(parse_gnome_focused_window_output("not a tuple").is_none());
        assert!(parse_gnome_focused_window_output("('{}',)").is_none());
        assert!(
            parse_gnome_window_calls_output(r#"('[{"wm_class":"kitty","focus":false}]',)"#)
                .is_none()
        );
        assert!(parse_xprop_active_window_id("no hash here").is_none());
        assert!(parse_xprop_window_props("").is_none());
        assert!(parse_hyprland_output("{}").is_none());
    }

    #[test]
    fn unwraps_escaped_quotes_and_finds_focused_sway_floating_node() {
        let raw = r#"('{"wm_class":"firefox","title":"Bob\'s Tab"}',)"#;
        let info = parse_gnome_focused_window_output(raw).unwrap();
        assert_eq!(info.title.as_deref(), Some("Bob's Tab"));

        let sway_tree = SwayNode {
            focused: false,
            app_id: None,
            name: Some("root".to_string()),
            pid: None,
            nodes: vec![SwayNode {
                focused: false,
                app_id: Some("kitty".to_string()),
                name: Some("Terminal".to_string()),
                pid: None,
                nodes: vec![],
                floating_nodes: vec![],
            }],
            floating_nodes: vec![SwayNode {
                focused: true,
                app_id: Some("org.mozilla.firefox".to_string()),
                name: Some("Picture-in-Picture".to_string()),
                pid: None,
                nodes: vec![],
                floating_nodes: vec![],
            }],
        };
        let focused = find_focused_sway_node(&sway_tree).unwrap();
        assert_eq!(focused.app_id.as_deref(), Some("org.mozilla.firefox"));
    }
}
