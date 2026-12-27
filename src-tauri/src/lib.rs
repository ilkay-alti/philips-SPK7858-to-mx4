pub mod cli;
pub mod core;
pub mod platform;
pub mod tray;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use serde::Serialize;
#[cfg(target_os = "linux")]
use tauri::LogicalPosition;
#[cfg(not(target_os = "linux"))]
use tauri::PhysicalPosition;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, RunEvent, State, WindowEvent};
use tracing_subscriber::EnvFilter;

use crate::core::audio::{HapticAudioPlayer, HapticCue};
use crate::core::config::{
    AppConfig, ConfigManager, ConfigWatcherHandle, HapticTheme, Language, RingItem,
};
use crate::core::engine::{EngineObserver, EngineRuntime, RingUiCommand};
use crate::core::placement::{compute_ring_placement, MonitorGeometry};
use crate::platform::RuntimeEnvInfo;
use crate::tray::TrayController;

const RING_WINDOW_LABEL: &str = "actions-ring";
const RING_WINDOW_TITLE: &str = "Actions Ring";
const RING_LOGICAL_SIZE: u32 = 360;

#[derive(Debug, Clone, Serialize)]
pub struct GnomeIntegrationDto {
    pub installed: bool,
    pub enabled: bool,
    pub active: bool,
    pub extension_dir: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConfigStatusDto {
    pub config_path: String,
    pub os: String,
    pub distro: Option<String>,
    pub session_type: Option<String>,
    pub desktop_env: Option<String>,
    pub supports_global_cursor: bool,
    pub active_profile: String,
    pub paused: bool,
    pub engine_running: bool,
    pub engine_error: Option<String>,
    pub tray_available: bool,
    pub autostart_enabled: bool,
    pub gnome_integration: Option<GnomeIntegrationDto>,
    pub config: AppConfig,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RingEventPayload {
    HoldProgress {
        x: Option<i32>,
        y: Option<i32>,
        total_ms: u64,
        elapsed_ms: u64,
        language: Language,
    },
    Show {
        x: Option<i32>,
        y: Option<i32>,
        deadzone_px: u32,
        preview: bool,
        pointer_driven: bool,
        fullscreen_anchor: bool,
        language: Language,
        items: Vec<RingItem>,
    },
    Highlight {
        index: Option<usize>,
        dx: f64,
        dy: f64,
    },
    Osd {
        icon: String,
        title: String,
        subtitle: Option<String>,
    },
    Hide,
}

pub struct AppState {
    pub config_manager: Arc<ConfigManager>,
    pub env_info: RuntimeEnvInfo,
    pub active_profile: Arc<RwLock<String>>,
    pub paused: Arc<AtomicBool>,
    pub device_connected: Arc<AtomicBool>,
    pub engine_error: Mutex<Option<String>>,
    pub engine: Mutex<Option<EngineRuntime>>,
    pub tray: Mutex<Option<TrayController>>,
    pub preview_audio: HapticAudioPlayer,
    #[cfg(target_os = "linux")]
    last_gnome_panel_status: Mutex<Option<(String, String)>>,
    _watcher: Mutex<Option<ConfigWatcherHandle>>,
}

impl AppState {
    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    pub fn tray_available(&self) -> bool {
        self.tray.lock().map(|g| g.is_some()).unwrap_or(false)
    }

    pub fn current_profile_name(&self) -> String {
        self.active_profile
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "Default".to_string())
    }

    pub fn sync_tray(&self) {
        let profile = self.current_profile_name();
        let paused = self.is_paused();
        let device_connected = self.device_connected.load(Ordering::Acquire);
        let has_error = self.engine_error.lock().ok().is_some_and(|g| g.is_some());
        let cfg = self.config_manager.current();
        let autostart_enabled = platform::autostart::is_enabled();
        let (led, tooltip) = if let Ok(guard) = self.tray.lock() {
            if let Some(controller) = guard.as_ref() {
                controller.update_status(
                    &profile,
                    paused,
                    device_connected,
                    has_error,
                    cfg.haptics.enabled,
                    autostart_enabled,
                    cfg.language,
                )
            } else {
                let (l, label) =
                    tray::resolve_status_led(paused, device_connected, has_error, cfg.language);
                (
                    l,
                    format!("Philips SPK7858 Open Mouse — {profile} ({label})"),
                )
            }
        } else {
            let (l, label) =
                tray::resolve_status_led(paused, device_connected, has_error, cfg.language);
            (
                l,
                format!("Philips SPK7858 Open Mouse — {profile} ({label})"),
            )
        };

        #[cfg(target_os = "linux")]
        {
            let led_key = led.as_str().to_string();
            let changed = self
                .last_gnome_panel_status
                .lock()
                .ok()
                .is_some_and(|mut prev| {
                    let next = (led_key.clone(), tooltip.clone());
                    if prev.as_ref() == Some(&next) {
                        false
                    } else {
                        *prev = Some(next);
                        true
                    }
                });
            if changed {
                let exe = std::env::current_exe()
                    .ok()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                platform::linux::gnome_ext::set_panel_status(&led_key, &tooltip, &exe);
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (led, tooltip);
    }

    pub fn set_autostart_state(&self, enabled: bool) -> Result<(), String> {
        platform::autostart::set_enabled(enabled).map_err(|err| err.to_string())?;
        let mut cfg = self.config_manager.current();
        cfg.autostart = enabled;
        self.config_manager
            .save(&cfg)
            .map_err(|err| err.to_string())?;
        self.notify_config_reloaded(cfg);
        self.sync_tray();
        Ok(())
    }

    pub fn status_dto(&self) -> ConfigStatusDto {
        let engine_running = self.engine.lock().map(|g| g.is_some()).unwrap_or(false);
        let engine_error = self.engine_error.lock().ok().and_then(|g| g.clone());

        let gnome_integration = current_gnome_integration_dto(&self.env_info);

        ConfigStatusDto {
            config_path: self.config_manager.path().display().to_string(),
            os: self.env_info.os.clone(),
            distro: self.env_info.distro.clone(),
            session_type: self.env_info.session_type.clone(),
            desktop_env: self.env_info.desktop_env.clone(),
            supports_global_cursor: self.env_info.supports_global_cursor
                || gnome_integration.as_ref().is_some_and(|g| g.active),
            active_profile: self.current_profile_name(),
            paused: self.is_paused(),
            engine_running,
            engine_error,
            tray_available: self.tray_available(),
            autostart_enabled: platform::autostart::is_enabled(),
            gnome_integration,
            config: self.config_manager.current(),
        }
    }

    pub fn notify_config_reloaded(&self, cfg: AppConfig) {
        if let Ok(guard) = self.engine.lock() {
            if let Some(rt) = guard.as_ref() {
                rt.reload_config(cfg);
            }
        }
    }

    pub fn set_paused_state(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release);
        if let Ok(guard) = self.engine.lock() {
            if let Some(rt) = guard.as_ref() {
                rt.set_paused(paused);
            }
        }
        self.sync_tray();
    }

    pub fn shutdown(&self) {
        #[cfg(target_os = "linux")]
        platform::linux::gnome_ext::clear_panel_status();
        if let Ok(mut guard) = self.engine.lock() {
            if let Some(mut rt) = guard.take() {
                rt.stop();
            }
        }
    }
}

fn current_gnome_integration_dto(env_info: &RuntimeEnvInfo) -> Option<GnomeIntegrationDto> {
    #[cfg(target_os = "linux")]
    {
        let is_gnome_wayland = env_info.session_type.as_deref() == Some("wayland")
            && env_info.desktop_env.as_deref() == Some("GNOME");
        if is_gnome_wayland {
            let st = platform::linux::gnome_ext::status();
            return Some(GnomeIntegrationDto {
                installed: st.installed,
                enabled: st.enabled,
                active: st.active,
                extension_dir: st.extension_dir,
            });
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = env_info;
    None
}

enum RingWindowMode {
    /// Windows, X11, or Preview: 360x360 floating window positioned via physical multi-monitor HiDPI math.
    FloatingPhysical { x: Option<i32>, y: Option<i32> },
    /// GNOME Wayland with companion extension: 360x360 floating window placed via Mutter logical coords.
    #[cfg(target_os = "linux")]
    FloatingGnomeLogical { x: i32, y: i32 },
    /// Wayland fallback without companion extension: maximized transparent overlay anchored at pointer.
    MaximizedWaylandFallback,
}

fn collect_monitor_geometries(win: &tauri::WebviewWindow) -> Vec<MonitorGeometry> {
    let Ok(monitors) = win.available_monitors() else {
        return Vec::new();
    };
    monitors
        .into_iter()
        .map(|m| {
            let pos = m.position();
            let sz = m.size();
            let wa = m.work_area();
            MonitorGeometry {
                x: pos.x,
                y: pos.y,
                width: sz.width,
                height: sz.height,
                work_x: wa.position.x,
                work_y: wa.position.y,
                work_width: wa.size.width,
                work_height: wa.size.height,
                scale_factor: m.scale_factor(),
            }
        })
        .collect()
}

fn resolve_live_cursor(
    app: &AppHandle,
    event_x: Option<i32>,
    event_y: Option<i32>,
) -> Option<(i32, i32)> {
    if let Some(pos) = event_x.zip(event_y) {
        return Some(pos);
    }

    #[cfg(target_os = "linux")]
    {
        let is_wayland =
            platform::linux::detect_session_kind() == platform::linux::LinuxSessionKind::Wayland;
        if platform::linux::is_using_x11_windowing() {
            if let Some(pos) = platform::linux::x11_cursor::query_cursor_position(is_wayland) {
                return Some(pos);
            }
        }
        if is_wayland
            && platform::linux::detect_desktop() == platform::linux::LinuxDesktop::Hyprland
        {
            if let Some(pos) = platform::linux::x11_cursor::query_hyprland_cursor() {
                return Some(pos);
            }
        }
    }

    app.cursor_position()
        .ok()
        .map(|p| (p.x.round() as i32, p.y.round() as i32))
}

fn apply_ring_position(
    win: &tauri::WebviewWindow,
    placement: crate::core::placement::RingPlacement,
) {
    #[cfg(target_os = "linux")]
    {
        // In tao's Linux backend, `PhysicalPosition` is divided by the window's potentially stale
        // `scale_factor()` before calling `gtk_window_move`. Passing `LogicalPosition` computed
        // from the target monitor's scale factor places the surface accurately across mixed-HiDPI
        // setups.
        let scale = if placement.scale_factor.is_finite() && placement.scale_factor > 0.0 {
            placement.scale_factor
        } else {
            1.0
        };
        let _ = win.set_position(LogicalPosition::new(
            placement.x as f64 / scale,
            placement.y as f64 / scale,
        ));
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = win.set_position(PhysicalPosition::new(placement.x, placement.y));
    }
}

fn resolve_ring_window_mode(
    app: &AppHandle,
    x: Option<i32>,
    y: Option<i32>,
) -> (RingWindowMode, bool) {
    #[cfg(target_os = "linux")]
    {
        if platform::linux::is_using_x11_windowing() {
            return (RingWindowMode::FloatingPhysical { x, y }, false);
        }

        if let Some(pw) = platform::linux::gnome_ext::query_pointer_and_work_area() {
            let (gx, gy) = crate::core::placement::compute_logical_ring_placement(
                pw.cursor_x,
                pw.cursor_y,
                RING_LOGICAL_SIZE,
                pw.work_x,
                pw.work_y,
                pw.work_width,
                pw.work_height,
            );
            return (RingWindowMode::FloatingGnomeLogical { x: gx, y: gy }, false);
        }

        let supports_global = app.state::<AppState>().env_info.supports_global_cursor;
        if supports_global {
            (RingWindowMode::FloatingPhysical { x, y }, false)
        } else {
            (RingWindowMode::MaximizedWaylandFallback, true)
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        (RingWindowMode::FloatingPhysical { x, y }, false)
    }
}

fn show_ring_window(app: &AppHandle, mode: RingWindowMode, interactive: bool) {
    let Some(win) = app.get_webview_window(RING_WINDOW_LABEL) else {
        tracing::warn!("pre-created actions-ring window not found");
        return;
    };

    match mode {
        RingWindowMode::MaximizedWaylandFallback => {
            // NEVER use `set_fullscreen(true)` on Wayland/GNOME (Mutter adds an opaque black
            // backdrop). `maximize()` keeps full RGBA transparency and fills the active monitor.
            let _ = win.maximize();
            let _ = win.show();
            let _ = win.set_ignore_cursor_events(!interactive);
        }
        #[cfg(target_os = "linux")]
        RingWindowMode::FloatingGnomeLogical { x, y } => {
            let _ = win.unmaximize();
            let _ = win.set_size(LogicalSize::new(
                RING_LOGICAL_SIZE as f64,
                RING_LOGICAL_SIZE as f64,
            ));
            // Register pending target coordinates with the GNOME Shell extension BEFORE show()
            // so Mutter moves the 360x360 surface on its very first mapped frame (zero flicker).
            let _ = platform::linux::gnome_ext::place_window(RING_WINDOW_TITLE, x, y);
            let _ = win.show();
            let _ = win.set_ignore_cursor_events(!interactive);
        }
        RingWindowMode::FloatingPhysical { x, y } => {
            let _ = win.unmaximize();
            let _ = win.set_size(LogicalSize::new(
                RING_LOGICAL_SIZE as f64,
                RING_LOGICAL_SIZE as f64,
            ));
            let resolved = resolve_live_cursor(app, x, y);
            let placement = if let Some((cx, cy)) = resolved {
                let monitors = collect_monitor_geometries(&win);
                compute_ring_placement(cx, cy, RING_LOGICAL_SIZE, &monitors).or_else(|| {
                    let half = (RING_LOGICAL_SIZE / 2) as i32;
                    Some(crate::core::placement::RingPlacement {
                        x: cx - half,
                        y: cy - half,
                        size_px: RING_LOGICAL_SIZE,
                        scale_factor: 1.0,
                        clamped: false,
                    })
                })
            } else {
                None
            };
            if let Some(p) = placement {
                apply_ring_position(&win, p);
            } else {
                let _ = win.center();
            }
            // Call `show()` BEFORE `set_ignore_cursor_events()`: on Linux GTK3/Wayland,
            // tao unwraps `gtk::Window::window()` inside `CursorIgnoreEvents(true)`.
            let _ = win.show();
            if let Some(p) = placement {
                // Re-apply position right after map so X11/XWayland WMs honor exact coordinates
                // across hide/show cycles and monitor boundaries.
                apply_ring_position(&win, p);
            }
            let _ = win.set_ignore_cursor_events(!interactive);
        }
    }
}

fn hide_ring_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(RING_WINDOW_LABEL) {
        let _ = win.hide();
    }
}

struct TauriEngineObserver {
    app: AppHandle,
    active_profile: Arc<RwLock<String>>,
    config_manager: Arc<ConfigManager>,
}

impl EngineObserver for TauriEngineObserver {
    fn on_ring_command(&self, cmd: RingUiCommand) {
        match cmd {
            RingUiCommand::HoldProgress {
                x,
                y,
                total_ms,
                elapsed_ms,
            } => {
                let language = self.config_manager.current().language;
                let payload = RingEventPayload::HoldProgress {
                    x,
                    y,
                    total_ms,
                    elapsed_ms,
                    language,
                };
                let _ = self
                    .app
                    .emit_to(RING_WINDOW_LABEL, "ring://command", payload);
                let (win_mode, _) = resolve_ring_window_mode(&self.app, x, y);
                show_ring_window(&self.app, win_mode, false);
            }
            RingUiCommand::Show {
                x,
                y,
                toggle_mode,
                items,
            } => {
                let current_cfg = self.config_manager.current();

                // Resolve best multi-monitor positioning path for this OS / compositor:
                // 1. Windows & Linux X11/XWayland (`GDK_BACKEND=x11`): exact coordinates + per-monitor
                //    HiDPI scale & work_area (works immediately with zero extension / re-login).
                // 2. Pure GNOME Wayland (no DISPLAY) with companion extension: exact logical coords.
                // 3. Pure Wayland fallback: maximized transparent overlay anchored at live pointer.
                let (win_mode, fullscreen_anchor) = resolve_ring_window_mode(&self.app, x, y);

                let pointer_driven = toggle_mode;
                let interactive = toggle_mode || fullscreen_anchor;
                let payload = RingEventPayload::Show {
                    x,
                    y,
                    deadzone_px: current_cfg.ring_deadzone_px,
                    preview: false,
                    pointer_driven,
                    fullscreen_anchor,
                    language: current_cfg.language,
                    items,
                };
                let _ = self
                    .app
                    .emit_to(RING_WINDOW_LABEL, "ring://command", payload);
                show_ring_window(&self.app, win_mode, interactive);
                if fullscreen_anchor {
                    let app_clone = self.app.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(90));
                        if let Ok(guard) = app_clone.state::<AppState>().engine.lock() {
                            if let Some(rt) = guard.as_ref() {
                                rt.nudge_pointer();
                            }
                        }
                    });
                }
            }
            RingUiCommand::Highlight { index, dx, dy } => {
                let payload = RingEventPayload::Highlight { index, dx, dy };
                let _ = self
                    .app
                    .emit_to(RING_WINDOW_LABEL, "ring://command", payload);
            }
            RingUiCommand::Osd {
                icon,
                title,
                subtitle,
            } => {
                let payload = RingEventPayload::Osd {
                    icon,
                    title,
                    subtitle,
                };
                let _ = self
                    .app
                    .emit_to(RING_WINDOW_LABEL, "ring://command", payload);
                show_ring_window(
                    &self.app,
                    RingWindowMode::FloatingPhysical { x: None, y: None },
                    false,
                );
            }
            RingUiCommand::Hide => {
                let _ =
                    self.app
                        .emit_to(RING_WINDOW_LABEL, "ring://command", RingEventPayload::Hide);
                hide_ring_window(&self.app);
            }
        }
    }

    fn on_profile_changed(&self, profile_name: &str) {
        if let Ok(mut slot) = self.active_profile.write() {
            *slot = profile_name.to_string();
        }
        let state = self.app.state::<AppState>();
        state.sync_tray();
        if let Err(err) = self.app.emit("engine://profile-changed", profile_name) {
            tracing::warn!(%err, "failed to emit engine://profile-changed");
        }
    }

    fn on_device_connected(&self, connected: bool) {
        let state = self.app.state::<AppState>();
        let prev = state.device_connected.swap(connected, Ordering::AcqRel);
        if prev != connected {
            state.sync_tray();
            let _ = self.app.emit("engine://status-changed", state.status_dto());
        }
    }
}

#[tauri::command]
fn get_config_status(state: State<'_, AppState>) -> ConfigStatusDto {
    state.status_dto()
}

#[tauri::command]
fn reload_config(state: State<'_, AppState>, app: AppHandle) -> Result<ConfigStatusDto, String> {
    let updated = state
        .config_manager
        .reload()
        .map_err(|err| err.to_string())?;
    state.notify_config_reloaded(updated);
    state.sync_tray();
    let dto = state.status_dto();
    let _ = app.emit("config://reloaded", dto.clone());
    Ok(dto)
}

#[tauri::command]
fn save_config(
    config: AppConfig,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<ConfigStatusDto, String> {
    state
        .config_manager
        .save(&config)
        .map_err(|err| err.to_string())?;
    state.notify_config_reloaded(config);
    state.sync_tray();
    let dto = state.status_dto();
    let _ = app.emit("config://reloaded", dto.clone());
    Ok(dto)
}

#[tauri::command]
fn set_language(
    language: Language,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<ConfigStatusDto, String> {
    let mut cfg = state.config_manager.current();
    cfg.language = language;
    state
        .config_manager
        .save(&cfg)
        .map_err(|err| err.to_string())?;
    state.notify_config_reloaded(cfg);
    state.sync_tray();
    let dto = state.status_dto();
    let _ = app.emit("config://reloaded", dto.clone());
    Ok(dto)
}

#[tauri::command]
fn set_autostart(
    enabled: bool,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<ConfigStatusDto, String> {
    state.set_autostart_state(enabled)?;
    let dto = state.status_dto();
    let _ = app.emit("config://reloaded", dto.clone());
    Ok(dto)
}

#[tauri::command]
fn set_paused(paused: bool, state: State<'_, AppState>, app: AppHandle) -> ConfigStatusDto {
    state.set_paused_state(paused);
    let dto = state.status_dto();
    let _ = app.emit("engine://status-changed", dto.clone());
    dto
}

#[tauri::command]
fn test_haptic_sound(theme: HapticTheme, volume: f32, state: State<'_, AppState>) {
    state
        .preview_audio
        .play_direct(HapticCue::RingOpen, theme, volume.clamp(0.0, 1.0));
}

#[tauri::command]
fn set_ring_hover_slice(index: Option<usize>, state: State<'_, AppState>) {
    if let Ok(guard) = state.engine.lock() {
        if let Some(rt) = guard.as_ref() {
            rt.set_ring_hover_slice(index);
        }
    }
}

#[tauri::command]
fn install_gnome_integration(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<ConfigStatusDto, String> {
    #[cfg(target_os = "linux")]
    {
        platform::linux::gnome_ext::install_and_enable().map_err(|err| err.to_string())?;
    }
    let dto = state.status_dto();
    let _ = app.emit("engine://status-changed", dto.clone());
    Ok(dto)
}

#[tauri::command]
fn preview_actions_ring(open: bool, state: State<'_, AppState>, app: AppHandle) {
    if open {
        let cfg = state.config_manager.current();
        let payload = RingEventPayload::Show {
            x: None,
            y: None,
            deadzone_px: cfg.ring_deadzone_px,
            preview: true,
            pointer_driven: true,
            fullscreen_anchor: false,
            language: cfg.language,
            items: cfg.actions_ring,
        };
        let _ = app.emit_to(RING_WINDOW_LABEL, "ring://command", payload);
        show_ring_window(
            &app,
            RingWindowMode::FloatingPhysical { x: None, y: None },
            true,
        );
    } else {
        let _ = app.emit_to(RING_WINDOW_LABEL, "ring://command", RingEventPayload::Hide);
        hide_ring_window(&app);
    }
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("warn,philips_spk7858_open_mouse=info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .try_init();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_tracing();

    let start_background = std::env::args().any(|a| a == "--background" || a == "--minimized");

    let backend = platform::create_backend();
    let env_info = backend.env_info.clone();
    tracing::info!(
        os = %env_info.os,
        distro = ?env_info.distro,
        session = ?env_info.session_type,
        desktop = ?env_info.desktop_env,
        "initialized platform environment"
    );

    let config_manager =
        Arc::new(ConfigManager::load_default_location().expect("failed to initialize config.json"));
    tracing::info!(path = %config_manager.path().display(), "loaded configuration");

    let active_profile = Arc::new(RwLock::new("Default".to_string()));
    let paused = Arc::new(AtomicBool::new(false));
    let device_connected = Arc::new(AtomicBool::new(true));
    let manager_for_setup = Arc::clone(&config_manager);
    let profile_for_setup = Arc::clone(&active_profile);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            let is_background = args
                .iter()
                .any(|arg| arg == "--background" || arg == "--minimized");
            if !is_background {
                tray::show_settings_window(app);
            }
        }))
        .manage(AppState {
            config_manager: Arc::clone(&config_manager),
            env_info,
            active_profile,
            paused,
            device_connected,
            engine_error: Mutex::new(None),
            engine: Mutex::new(None),
            tray: Mutex::new(None),
            preview_audio: HapticAudioPlayer::start(),
            #[cfg(target_os = "linux")]
            last_gnome_panel_status: Mutex::new(None),
            _watcher: Mutex::new(None),
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let state = window.state::<AppState>();
                    if state.tray_available() {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .setup(move |app| {
            let initial_cfg = manager_for_setup.current();
            #[cfg(target_os = "linux")]
            platform::linux::gnome_ext::sync_installed_files();
            if !cfg!(debug_assertions) {
                if let Err(err) = platform::autostart::set_enabled(initial_cfg.autostart) {
                    tracing::warn!(%err, "failed to sync OS autostart state on startup");
                }
            }
            let autostart_active = platform::autostart::is_enabled();
            let tray_controller = tray::setup_tray(
                app,
                initial_cfg.language,
                initial_cfg.haptics.enabled,
                autostart_active,
            )?;
            let has_tray = tray_controller.is_some();
            if let Ok(mut slot) = app.state::<AppState>().tray.lock() {
                *slot = tray_controller;
            }

            let needs_wayland_fallback = {
                let st = app.state::<AppState>();
                #[cfg(target_os = "linux")]
                let gnome_active = platform::linux::gnome_ext::is_active();
                #[cfg(not(target_os = "linux"))]
                let gnome_active = false;
                !st.env_info.supports_global_cursor && !gnome_active
            };
            if needs_wayland_fallback {
                if let Some(ring_win) = app.get_webview_window(RING_WINDOW_LABEL) {
                    let _ = ring_win.maximize();
                }
            }

            if !start_background || !has_tray {
                tray::show_settings_window(app.handle());
            }

            let observer = Arc::new(TauriEngineObserver {
                app: app.handle().clone(),
                active_profile: Arc::clone(&profile_for_setup),
                config_manager: Arc::clone(&manager_for_setup),
            });

            match EngineRuntime::start(
                manager_for_setup.current(),
                backend.interceptor,
                backend.injector,
                backend.watcher,
                observer,
            ) {
                Ok(runtime) => {
                    if let Ok(mut slot) = app.state::<AppState>().engine.lock() {
                        *slot = Some(runtime);
                    }
                    tracing::info!("core input engine started");
                }
                Err(err) => {
                    tracing::warn!(%err, "core input engine did not start; UI remains available");
                    if let Ok(mut err_slot) = app.state::<AppState>().engine_error.lock() {
                        *err_slot = Some(err.to_string());
                    }
                }
            }
            app.state::<AppState>().sync_tray();

            let app_handle = app.handle().clone();
            match manager_for_setup.start_watcher(move |updated_config| {
                let state = app_handle.state::<AppState>();
                state.notify_config_reloaded(updated_config);
                state.sync_tray();
                let payload = state.status_dto();
                if let Err(err) = app_handle.emit("config://reloaded", payload) {
                    tracing::warn!(%err, "failed to emit config://reloaded event");
                }
            }) {
                Ok(handle) => {
                    if let Ok(mut slot) = app.state::<AppState>()._watcher.lock() {
                        *slot = Some(handle);
                    }
                }
                Err(err) => {
                    tracing::warn!(%err, "config hot-reload watcher could not be started");
                }
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config_status,
            reload_config,
            save_config,
            set_language,
            set_autostart,
            set_paused,
            test_haptic_sound,
            set_ring_hover_slice,
            install_gnome_integration,
            preview_actions_ring
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            let state = app_handle.state::<AppState>();
            state.shutdown();
        }
    });
}
