#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Configures Linux GTK/WebKit runtime defaults before Tauri initializes:
/// 1. When `DISPLAY` is available (native X11 or XWayland on GNOME/KDE/Hyprland/Sway) and
///    `GDK_BACKEND` is unset, use `GDK_BACKEND=x11` so the transparent Actions Ring window gets
///    pixel-exact multi-monitor positioning and true per-monitor `work_area()` with zero extension
///    or re-login required.
/// 2. Disable WebKitGTK DMA-BUF renderer to avoid hybrid-GPU VBlank spinning and cut idle RAM.
#[cfg(target_os = "linux")]
fn configure_linux_webkit_env() {
    let has_display = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
    let has_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());

    if has_display && std::env::var_os("GDK_BACKEND").is_none() {
        std::env::set_var("GDK_BACKEND", "x11");
    }

    if (has_wayland || has_display) && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()
    {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    configure_linux_webkit_env();

    let args: Vec<String> = std::env::args().collect();
    if let Some(exit_code) = philips_spk7858_open_mouse_lib::cli::try_run_cli(&args) {
        std::process::exit(exit_code);
    }

    philips_spk7858_open_mouse_lib::run();
}
