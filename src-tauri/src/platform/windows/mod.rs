pub mod injector;
pub mod interceptor;
pub mod keymap;
pub mod window_watcher;

use crate::platform::{PlatformBackend, RuntimeEnvInfo};

pub use injector::WindowsInputInjector;
pub use interceptor::WindowsInputInterceptor;
pub use window_watcher::WindowsWindowWatcher;

pub fn create_windows_backend() -> PlatformBackend {
    PlatformBackend {
        env_info: RuntimeEnvInfo {
            os: "windows".to_string(),
            distro: None,
            session_type: Some("win32".to_string()),
            desktop_env: Some("Windows".to_string()),
            supports_global_cursor: true,
        },
        interceptor: Box::new(WindowsInputInterceptor::new()),
        injector: Box::new(WindowsInputInjector),
        watcher: Box::new(WindowsWindowWatcher::new()),
    }
}
