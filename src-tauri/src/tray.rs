use tauri::{
    image::Image,
    menu::{MenuBuilder, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
    App, AppHandle, Emitter, Manager, Wry,
};

use crate::core::config::Language;
use crate::AppState;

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

pub struct TrayController {
    tray: TrayIcon<Wry>,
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
    pub fn update_status(
        &self,
        profile: &str,
        paused: bool,
        haptics_enabled: bool,
        autostart_enabled: bool,
        lang: Language,
    ) {
        let l = labels_for(lang);
        let state_label = if paused { l.paused } else { l.active };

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
        let _ = self.tray.set_tooltip(Some(format!(
            "Philips SPK7858 Open Mouse — {profile} ({state_label})"
        )));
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

    let icon = Image::from_bytes(include_bytes!("../icons/tray-icon.png"))?;

    let build_result = TrayIconBuilder::with_id("main-tray")
        .icon(icon)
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
    }
}
