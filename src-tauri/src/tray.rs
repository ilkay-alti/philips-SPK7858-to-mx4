use std::sync::Mutex;

use tauri::{
    image::Image,
    menu::{MenuBuilder, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
    App, AppHandle, Emitter, Manager, Wry,
};

use crate::core::config::Language;
use crate::AppState;

/// Visual status LED rendered on the System Tray icon and native GNOME top bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayLedState {
    Active,
    Warning,
    Error,
}

impl TrayLedState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

    fn rgb(self) -> (f32, f32, f32) {
        match self {
            Self::Active => (34.0, 197.0, 94.0),   // #22c55e
            Self::Warning => (245.0, 158.0, 11.0), // #f59e0b
            Self::Error => (239.0, 68.0, 68.0),    // #ef4444
        }
    }
}

/// Composites an anti-aliased 3-state status LED dot (with dark contrast halo & subtle highlight)
/// onto the bottom-right corner of an RGBA tray icon buffer.
pub fn render_led_icon(base_rgba: &[u8], width: u32, height: u32, state: TrayLedState) -> Vec<u8> {
    let mut out = base_rgba.to_vec();
    if width == 0 || height == 0 || out.len() < (width as usize * height as usize * 4) {
        return out;
    }

    let w = width as f32;
    let h = height as f32;
    let cx = w * 0.78;
    let cy = h * 0.78;
    let halo_r = (w.min(h) * 0.22).max(3.0);
    let led_r = (w.min(h) * 0.16).max(2.0);
    let (lr, lg, lb) = state.rgb();

    let blend = |dst: &mut [u8], sr: f32, sg: f32, sb: f32, sa: f32| {
        let sa = sa.clamp(0.0, 1.0);
        if sa <= 0.0 {
            return;
        }
        let dr = dst[0] as f32;
        let dg = dst[1] as f32;
        let db = dst[2] as f32;
        let da = dst[3] as f32 / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a <= 0.0 {
            return;
        }
        dst[0] = ((sr * sa + dr * da * (1.0 - sa)) / out_a)
            .round()
            .clamp(0.0, 255.0) as u8;
        dst[1] = ((sg * sa + dg * da * (1.0 - sa)) / out_a)
            .round()
            .clamp(0.0, 255.0) as u8;
        dst[2] = ((sb * sa + db * da * (1.0 - sa)) / out_a)
            .round()
            .clamp(0.0, 255.0) as u8;
        dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    };

    for y in 0..height {
        for x in 0..width {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let dist = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
            if dist > halo_r + 1.0 {
                continue;
            }
            let idx = ((y * width + x) * 4) as usize;

            let halo_a = (halo_r + 0.5 - dist).clamp(0.0, 1.0);
            if halo_a > 0.0 {
                blend(&mut out[idx..idx + 4], 15.0, 18.0, 24.0, halo_a * 0.92);
            }

            let led_a = (led_r + 0.5 - dist).clamp(0.0, 1.0);
            if led_a > 0.0 {
                let hx = cx - led_r * 0.30;
                let hy = cy - led_r * 0.30;
                let hdist = ((px - hx).powi(2) + (py - hy).powi(2)).sqrt();
                let spec = (1.0 - (hdist / (led_r * 0.75))).clamp(0.0, 1.0) * 0.42;
                let sr = lr + (255.0 - lr) * spec;
                let sg = lg + (255.0 - lg) * spec;
                let sb = lb + (255.0 - lb) * spec;
                blend(&mut out[idx..idx + 4], sr, sg, sb, led_a);
            }
        }
    }

    out
}

/// Shows, unminimizes, and focuses the main Settings window.
pub fn show_settings_window(app_handle: &AppHandle) {
    if let Some(win) = app_handle.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

struct TrayLabels {
    profile_prefix: &'static str,
    active: &'static str,
    paused: &'static str,
    reconnecting: &'static str,
    error: &'static str,
    pause_action: &'static str,
    resume_action: &'static str,
    haptics_on: &'static str,
    haptics_off: &'static str,
    autostart_on: &'static str,
    autostart_off: &'static str,
    open_settings: &'static str,
    reload_config: &'static str,
    switch_language: &'static str,
    quit: &'static str,
}

fn labels_for(lang: Language) -> TrayLabels {
    match lang {
        Language::En => TrayLabels {
            profile_prefix: "Profile",
            active: "Active",
            paused: "Paused",
            reconnecting: "Reconnecting…",
            error: "Error",
            pause_action: "Pause Remapping",
            resume_action: "Resume Remapping",
            haptics_on: "Haptic Audio: On",
            haptics_off: "Haptic Audio: Off",
            autostart_on: "Start at Login: On",
            autostart_off: "Start at Login: Off",
            open_settings: "Open Settings",
            reload_config: "Reload config.json",
            switch_language: "Language: EN → TR",
            quit: "Quit",
        },
        Language::Tr => TrayLabels {
            profile_prefix: "Profil",
            active: "Aktif",
            paused: "Duraklatıldı",
            reconnecting: "Yeniden bağlanıyor…",
            error: "Hata",
            pause_action: "Remapping'i Duraklat",
            resume_action: "Remapping'i Devam Ettir",
            haptics_on: "Haptik Ses: Açık",
            haptics_off: "Haptik Ses: Kapalı",
            autostart_on: "Açılışta Başlat: Açık",
            autostart_off: "Açılışta Başlat: Kapalı",
            open_settings: "Ayarları Aç",
            reload_config: "config.json Yeniden Yükle",
            switch_language: "Dil: TR → EN",
            quit: "Çıkış",
        },
    }
}

pub fn resolve_status_led(
    paused: bool,
    device_connected: bool,
    has_error: bool,
    lang: Language,
) -> (TrayLedState, &'static str) {
    let l = labels_for(lang);
    if has_error {
        (TrayLedState::Error, l.error)
    } else if !device_connected {
        (TrayLedState::Warning, l.reconnecting)
    } else if paused {
        (TrayLedState::Warning, l.paused)
    } else {
        (TrayLedState::Active, l.active)
    }
}

pub struct TrayController {
    tray: TrayIcon<Wry>,
    icon_active: Image<'static>,
    icon_warning: Image<'static>,
    icon_error: Image<'static>,
    last_led: Mutex<TrayLedState>,
    profile_item: MenuItem<Wry>,
    show_item: MenuItem<Wry>,
    pause_item: MenuItem<Wry>,
    haptics_item: MenuItem<Wry>,
    autostart_item: MenuItem<Wry>,
    reload_item: MenuItem<Wry>,
    lang_item: MenuItem<Wry>,
    quit_item: MenuItem<Wry>,
}

impl TrayController {
    #[allow(clippy::too_many_arguments)]
    pub fn update_status(
        &self,
        profile: &str,
        paused: bool,
        device_connected: bool,
        has_error: bool,
        haptics_enabled: bool,
        autostart_enabled: bool,
        lang: Language,
    ) -> (TrayLedState, String) {
        let l = labels_for(lang);
        let (led, state_label) = resolve_status_led(paused, device_connected, has_error, lang);
        let tooltip = format!("Philips SPK7858 Open Mouse — {profile} ({state_label})");

        let _ = self
            .profile_item
            .set_text(format!("{}: {profile} ({state_label})", l.profile_prefix));
        let _ = self.show_item.set_text(l.open_settings);
        let _ = self.pause_item.set_text(if paused {
            l.resume_action
        } else {
            l.pause_action
        });
        let _ = self.haptics_item.set_text(if haptics_enabled {
            l.haptics_on
        } else {
            l.haptics_off
        });
        let _ = self.autostart_item.set_text(if autostart_enabled {
            l.autostart_on
        } else {
            l.autostart_off
        });
        let _ = self.reload_item.set_text(l.reload_config);
        let _ = self.lang_item.set_text(l.switch_language);
        let _ = self.quit_item.set_text(l.quit);
        let _ = self.tray.set_tooltip(Some(tooltip.clone()));

        if let Ok(mut prev) = self.last_led.lock() {
            if *prev != led {
                let icon = match led {
                    TrayLedState::Active => &self.icon_active,
                    TrayLedState::Warning => &self.icon_warning,
                    TrayLedState::Error => &self.icon_error,
                };
                let _ = self.tray.set_icon(Some(icon.clone()));
                *prev = led;
            }
        }

        (led, tooltip)
    }
}

pub fn setup_tray(
    app: &App,
    initial_lang: Language,
    initial_haptics: bool,
    initial_autostart: bool,
) -> tauri::Result<Option<TrayController>> {
    let l = labels_for(initial_lang);
    let profile_item = MenuItem::with_id(
        app,
        "profile_status",
        format!("{}: Default ({})", l.profile_prefix, l.active),
        false,
        None::<&str>,
    )?;
    let show_item = MenuItem::with_id(app, "show", l.open_settings, true, None::<&str>)?;
    let pause_item = MenuItem::with_id(app, "toggle_pause", l.pause_action, true, None::<&str>)?;
    let haptics_item = MenuItem::with_id(
        app,
        "toggle_haptics",
        if initial_haptics {
            l.haptics_on
        } else {
            l.haptics_off
        },
        true,
        None::<&str>,
    )?;
    let autostart_item = MenuItem::with_id(
        app,
        "toggle_autostart",
        if initial_autostart {
            l.autostart_on
        } else {
            l.autostart_off
        },
        true,
        None::<&str>,
    )?;
    let reload_item = MenuItem::with_id(app, "reload", l.reload_config, true, None::<&str>)?;
    let lang_item = MenuItem::with_id(
        app,
        "toggle_language",
        l.switch_language,
        true,
        None::<&str>,
    )?;
    let quit_item = MenuItem::with_id(app, "quit", l.quit, true, None::<&str>)?;

    let menu = MenuBuilder::new(app)
        .item(&profile_item)
        .separator()
        .item(&show_item)
        .separator()
        .item(&pause_item)
        .item(&haptics_item)
        .item(&autostart_item)
        .item(&reload_item)
        .item(&lang_item)
        .separator()
        .item(&quit_item)
        .build()?;

    let base_icon = Image::from_bytes(include_bytes!("../icons/tray-icon.png"))?;
    let w = base_icon.width();
    let h = base_icon.height();
    let rgba = base_icon.rgba();
    let icon_active = Image::new_owned(render_led_icon(rgba, w, h, TrayLedState::Active), w, h);
    let icon_warning = Image::new_owned(render_led_icon(rgba, w, h, TrayLedState::Warning), w, h);
    let icon_error = Image::new_owned(render_led_icon(rgba, w, h, TrayLedState::Error), w, h);

    let build_result = TrayIconBuilder::with_id("main-tray")
        .icon(icon_active.clone())
        .tooltip(format!(
            "Philips SPK7858 Open Mouse — Default ({})",
            l.active
        ))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray_icon, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left | MouseButton::Middle,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_settings_window(tray_icon.app_handle());
            }
        })
        .on_menu_event(|app_handle, event| match event.id().as_ref() {
            "show" => {
                show_settings_window(app_handle);
            }
            "toggle_pause" => {
                let state = app_handle.state::<AppState>();
                let next_paused = !state.is_paused();
                state.set_paused_state(next_paused);
                let _ = app_handle.emit("engine://status-changed", state.status_dto());
            }
            "toggle_haptics" => {
                let state = app_handle.state::<AppState>();
                let mut cfg = state.config_manager.current();
                cfg.haptics.enabled = !cfg.haptics.enabled;
                match state.config_manager.save(&cfg) {
                    Ok(()) => {
                        state.notify_config_reloaded(cfg);
                        state.sync_tray();
                        let _ = app_handle.emit("config://reloaded", state.status_dto());
                    }
                    Err(err) => {
                        tracing::error!(%err, "tray haptic toggle failed");
                    }
                }
            }
            "toggle_autostart" => {
                let state = app_handle.state::<AppState>();
                let next = !crate::platform::autostart::is_enabled();
                match state.set_autostart_state(next) {
                    Ok(()) => {
                        let _ = app_handle.emit("config://reloaded", state.status_dto());
                    }
                    Err(err) => {
                        tracing::error!(%err, "tray autostart toggle failed");
                    }
                }
            }
            "reload" => {
                let state = app_handle.state::<AppState>();
                match state.config_manager.reload() {
                    Ok(cfg) => {
                        state.notify_config_reloaded(cfg);
                        state.sync_tray();
                        let _ = app_handle.emit("config://reloaded", state.status_dto());
                    }
                    Err(err) => {
                        tracing::error!(%err, "tray reload of config.json failed");
                    }
                }
            }
            "toggle_language" => {
                let state = app_handle.state::<AppState>();
                let mut cfg = state.config_manager.current();
                cfg.language = cfg.language.toggled();
                match state.config_manager.save(&cfg) {
                    Ok(()) => {
                        state.notify_config_reloaded(cfg);
                        state.sync_tray();
                        let _ = app_handle.emit("config://reloaded", state.status_dto());
                    }
                    Err(err) => {
                        tracing::error!(%err, "tray language switch failed");
                    }
                }
            }
            "quit" => {
                let state = app_handle.state::<AppState>();
                state.shutdown();
                app_handle.exit(0);
            }
            _ => {}
        })
        .build(app);

    match build_result {
        Ok(tray) => Ok(Some(TrayController {
            tray,
            icon_active,
            icon_warning,
            icon_error,
            last_led: Mutex::new(TrayLedState::Active),
            profile_item,
            show_item,
            pause_item,
            haptics_item,
            autostart_item,
            reload_item,
            lang_item,
            quit_item,
        })),
        Err(err) => {
            tracing::warn!(
                %err,
                "system tray unavailable; on Arch Linux + GNOME ensure GNOME AppIndicator extension is installed and enabled"
            );
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_labels_are_complete_and_distinct_for_en_and_tr() {
        let en = labels_for(Language::En);
        let tr = labels_for(Language::Tr);

        for text in [
            en.profile_prefix,
            en.active,
            en.paused,
            en.reconnecting,
            en.error,
            en.pause_action,
            en.resume_action,
            en.haptics_on,
            en.haptics_off,
            en.autostart_on,
            en.autostart_off,
            en.open_settings,
            en.reload_config,
            en.switch_language,
            en.quit,
            tr.profile_prefix,
            tr.active,
            tr.paused,
            tr.reconnecting,
            tr.error,
            tr.pause_action,
            tr.resume_action,
            tr.haptics_on,
            tr.haptics_off,
            tr.autostart_on,
            tr.autostart_off,
            tr.open_settings,
            tr.reload_config,
            tr.switch_language,
            tr.quit,
        ] {
            assert!(!text.trim().is_empty());
        }

        assert_ne!(en.quit, tr.quit);
        assert_ne!(en.open_settings, tr.open_settings);
        assert_ne!(en.haptics_on, tr.haptics_on);
        assert_ne!(en.autostart_on, tr.autostart_on);
        assert_ne!(en.switch_language, tr.switch_language);
        assert_ne!(en.reconnecting, tr.reconnecting);
        assert_ne!(en.error, tr.error);
    }

    #[test]
    fn render_led_icon_draws_distinct_status_colors() {
        let size = 32u32;
        let base = vec![0u8; (size * size * 4) as usize];
        let active = render_led_icon(&base, size, size, TrayLedState::Active);
        let warning = render_led_icon(&base, size, size, TrayLedState::Warning);
        let error = render_led_icon(&base, size, size, TrayLedState::Error);

        assert_eq!(active.len(), base.len());
        assert_eq!(warning.len(), base.len());
        assert_eq!(error.len(), base.len());

        let idx = ((25 * size + 25) * 4) as usize;
        assert!(active[idx + 3] > 200);
        assert!(active[idx + 1] > active[idx] && active[idx + 1] > active[idx + 2]);
        assert!(warning[idx] > warning[idx + 2] && warning[idx + 1] > warning[idx + 2]);
        assert!(error[idx] > error[idx + 1] && error[idx] > error[idx + 2]);
    }

    #[test]
    fn resolve_status_led_prioritizes_error_then_reconnecting_then_paused() {
        assert_eq!(
            resolve_status_led(false, true, false, Language::Tr).0,
            TrayLedState::Active
        );
        assert_eq!(
            resolve_status_led(true, true, false, Language::Tr).0,
            TrayLedState::Warning
        );
        assert_eq!(
            resolve_status_led(false, false, false, Language::En),
            (TrayLedState::Warning, "Reconnecting…")
        );
        assert_eq!(
            resolve_status_led(true, false, true, Language::En),
            (TrayLedState::Error, "Error")
        );
    }
}
