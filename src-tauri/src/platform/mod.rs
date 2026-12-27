use std::sync::Arc;

use crossbeam_channel::Sender;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::core::actions::Action;
use crate::core::profile::ActiveWindowInfo;

pub mod autostart;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "windows")]
pub mod windows;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("matching input device not found for filter '{0}'")]
    DeviceNotFound(String),
    #[error("platform operation not yet implemented: {0}")]
    NotImplemented(&'static str),
    #[error("platform I/O failure: {0}")]
    Io(#[from] std::io::Error),
    #[error("OS backend error: {0}")]
    Backend(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterceptDecision {
    PassThrough,
    Swallow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    SideBack,
    SideForward,
    Extra,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorPos {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawInputEvent {
    Button {
        button: MouseButton,
        pressed: bool,
    },
    Wheel {
        delta_x: i32,
        delta_y: i32,
    },
    Move {
        dx: i32,
        dy: i32,
        cursor: Option<CursorPos>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeEnvInfo {
    pub os: String,
    pub distro: Option<String>,
    pub session_type: Option<String>,
    pub desktop_env: Option<String>,
    pub supports_global_cursor: bool,
}

pub type InputCallback = Arc<dyn Fn(RawInputEvent) -> InterceptDecision + Send + Sync>;
pub type ConnectionCallback = Arc<dyn Fn(bool) + Send + Sync>;

pub trait InputInterceptor: Send {
    fn set_connection_callback(&mut self, _cb: ConnectionCallback) {}
    fn start(&mut self, device_filter: &str, callback: InputCallback) -> Result<(), PlatformError>;
    fn stop(&mut self) -> Result<(), PlatformError>;
}

pub trait InputInjector: Send + Sync {
    fn execute(&self, action: &Action) -> Result<(), PlatformError>;
    fn inject_wheel(&self, _delta_x: i32, _delta_y: i32) -> Result<(), PlatformError> {
        Ok(())
    }
    /// Zero-net-displacement micro-nudge (`+1`, `-1`) used on Wayland so a newly mapped
    /// transparent fullscreen overlay receives an immediate `wl_pointer` position event.
    fn inject_pointer_nudge(&self) -> Result<(), PlatformError> {
        Ok(())
    }
}

pub trait WindowWatcher: Send {
    fn start(&mut self, tx: Sender<ActiveWindowInfo>) -> Result<(), PlatformError>;
    fn current_window(&self) -> Result<Option<ActiveWindowInfo>, PlatformError>;
    fn stop(&mut self) -> Result<(), PlatformError>;
}

pub struct PlatformBackend {
    pub env_info: RuntimeEnvInfo,
    pub interceptor: Box<dyn InputInterceptor>,
    pub injector: Box<dyn InputInjector>,
    pub watcher: Box<dyn WindowWatcher>,
}

#[cfg(target_os = "linux")]
pub fn create_backend() -> PlatformBackend {
    linux::create_linux_backend()
}

#[cfg(target_os = "windows")]
pub fn create_backend() -> PlatformBackend {
    windows::create_windows_backend()
}
