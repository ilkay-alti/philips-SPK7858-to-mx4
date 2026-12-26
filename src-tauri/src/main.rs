#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Prevents WebKitGTK DMA-BUF / hybrid-GPU (Intel+NVIDIA) VBlank spinning and cuts ~80 MB PSS
/// on Linux Wayland sessions unless explicitly overridden by the user.
#[cfg(target_os = "linux")]
fn configure_linux_webkit_env() {
    if std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()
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
