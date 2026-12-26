use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crossbeam_channel::{bounded, Sender};
use philips_spk7858_open_mouse_lib::core::actions::{
    Action, KeyCode, KeyCombo, MediaAction, Modifier, MouseClickAction, SystemAction,
};
use philips_spk7858_open_mouse_lib::core::config::{AppConfig, ConfigManager};
use philips_spk7858_open_mouse_lib::core::engine::{EngineObserver, EngineRuntime, RingUiCommand};
use philips_spk7858_open_mouse_lib::core::profile::ActiveWindowInfo;
use philips_spk7858_open_mouse_lib::platform::{
    InputCallback, InputInjector, InputInterceptor, InterceptDecision, MouseButton, PlatformError,
    RawInputEvent, WindowWatcher,
};

static INTEG_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = INTEG_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "open-mouse-integ-{tag}-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct MockInterceptor {
    cb: Arc<Mutex<Option<InputCallback>>>,
}

impl InputInterceptor for MockInterceptor {
    fn start(&mut self, _filter: &str, callback: InputCallback) -> Result<(), PlatformError> {
        *self.cb.lock().unwrap() = Some(callback);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), PlatformError> {
        *self.cb.lock().unwrap() = None;
        Ok(())
    }
}

struct RecordingInjector {
    actions_tx: Sender<Action>,
    wheels_tx: Sender<(i32, i32)>,
}

impl InputInjector for RecordingInjector {
    fn execute(&self, action: &Action) -> Result<(), PlatformError> {
        let _ = self.actions_tx.send(action.clone());
        Ok(())
    }

    fn inject_wheel(&self, delta_x: i32, delta_y: i32) -> Result<(), PlatformError> {
        let _ = self.wheels_tx.send((delta_x, delta_y));
        Ok(())
    }
}

struct ControlledWindowWatcher {
    tx_slot: Arc<Mutex<Option<Sender<ActiveWindowInfo>>>>,
}

impl WindowWatcher for ControlledWindowWatcher {
    fn start(&mut self, tx: Sender<ActiveWindowInfo>) -> Result<(), PlatformError> {
        *self.tx_slot.lock().unwrap() = Some(tx);
        Ok(())
    }

    fn current_window(&self) -> Result<Option<ActiveWindowInfo>, PlatformError> {
        Ok(None)
    }

    fn stop(&mut self) -> Result<(), PlatformError> {
        *self.tx_slot.lock().unwrap() = None;
        Ok(())
    }
}

struct RecordingObserver {
    ring_tx: Sender<RingUiCommand>,
    profile_tx: Sender<String>,
}

impl EngineObserver for RecordingObserver {
    fn on_ring_command(&self, cmd: RingUiCommand) {
        let _ = self.ring_tx.send(cmd);
    }

    fn on_profile_changed(&self, profile_name: &str) {
        let _ = self.profile_tx.send(profile_name.to_string());
    }
}

#[test]
fn full_pipeline_gestures_profiles_shift_layer_ring_smartshift_and_pause() {
    let mut cfg = AppConfig::default_spk7858();
    cfg.haptics.enabled = false;
    cfg.haptics.visual_osd = false;
    // Configure middle hold explicitly for the HoldProgress + hold-ring path (default is single-click toggle).
    let mid = cfg.profiles[0]
        .buttons
        .get_mut(&MouseButton::Middle)
        .unwrap();
    mid.tap = Some(Action::MouseClick(MouseClickAction::MiddleClick));
    mid.hold = Some(Action::TriggerActionsRing);
    mid.hold_timeout_ms = Some(360);

    let cb_slot = Arc::new(Mutex::new(None));
    let win_slot = Arc::new(Mutex::new(None));
    let (actions_tx, actions_rx) = bounded::<Action>(64);
    let (wheels_tx, wheels_rx) = bounded::<(i32, i32)>(64);
    let (ring_tx, ring_rx) = bounded::<RingUiCommand>(64);
    let (profile_tx, profile_rx) = bounded::<String>(16);

    let mut runtime = EngineRuntime::start(
        cfg,
        Box::new(MockInterceptor {
            cb: Arc::clone(&cb_slot),
        }),
        Box::new(RecordingInjector {
            actions_tx,
            wheels_tx,
        }),
        Box::new(ControlledWindowWatcher {
            tx_slot: Arc::clone(&win_slot),
        }),
        Arc::new(RecordingObserver {
            ring_tx,
            profile_tx,
        }),
    )
    .unwrap();

    let send_ev = |ev: RawInputEvent| -> InterceptDecision {
        let cb = cb_slot.lock().unwrap().as_ref().unwrap().clone();
        cb(ev)
    };

    // 1. Default profile HWHEEL right -> VolumeUp.
    assert_eq!(
        send_ev(RawInputEvent::Wheel {
            delta_x: 1,
            delta_y: 0
        }),
        InterceptDecision::Swallow
    );
    assert_eq!(
        actions_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        Action::Media(MediaAction::VolumeUp)
    );

    // 2. Switch active window to Firefox -> Browser profile activates.
    win_slot
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .send(ActiveWindowInfo {
            process_name: "firefox".to_string(),
            app_id: Some("org.mozilla.firefox".to_string()),
            title: Some("Mozilla Firefox".to_string()),
        })
        .unwrap();
    assert_eq!(
        profile_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        "Browser"
    );

    // Browser overrides HWHEEL right -> Ctrl+Tab...
    assert_eq!(
        send_ev(RawInputEvent::Wheel {
            delta_x: 1,
            delta_y: 0
        }),
        InterceptDecision::Swallow
    );
    assert_eq!(
        actions_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        Action::KeyCombo(KeyCombo {
            modifiers: vec![Modifier::Ctrl],
            key: KeyCode::Tab,
        })
    );

    // ...and inherits Default's Shift Layer on SideForward (hold + vertical wheel -> Ctrl+Equal Zoom).
    assert_eq!(
        send_ev(RawInputEvent::Button {
            button: MouseButton::SideForward,
            pressed: true,
        }),
        InterceptDecision::Swallow
    );
    assert_eq!(
        send_ev(RawInputEvent::Wheel {
            delta_x: 0,
            delta_y: 1,
        }),
        InterceptDecision::Swallow
    );
    assert_eq!(
        actions_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        Action::KeyCombo(KeyCombo {
            modifiers: vec![Modifier::Ctrl],
            key: KeyCode::Equal,
        })
    );
    assert_eq!(
        send_ev(RawInputEvent::Button {
            button: MouseButton::SideForward,
            pressed: false,
        }),
        InterceptDecision::Swallow
    );

    // 3. Middle button short tap -> MiddleClick (no ring opened).
    assert_eq!(
        send_ev(RawInputEvent::Button {
            button: MouseButton::Middle,
            pressed: true,
        }),
        InterceptDecision::Swallow
    );
    assert_eq!(
        send_ev(RawInputEvent::Button {
            button: MouseButton::Middle,
            pressed: false,
        }),
        InterceptDecision::Swallow
    );
    assert_eq!(
        actions_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        Action::MouseClick(MouseClickAction::MiddleClick)
    );

    // 4. Middle button hold past grace (180ms) -> HoldProgress -> at 360ms -> Show Ring -> drag Right -> Ctrl+V.
    send_ev(RawInputEvent::Button {
        button: MouseButton::Middle,
        pressed: true,
    });
    assert!(matches!(
        ring_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        RingUiCommand::HoldProgress { total_ms: 360, .. }
    ));
    assert!(matches!(
        ring_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        RingUiCommand::Show { items, .. } if items.len() == 4
    ));
    send_ev(RawInputEvent::Move {
        dx: 60,
        dy: 0,
        cursor: None,
    });
    assert!(matches!(
        ring_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        RingUiCommand::Highlight { index: Some(1), .. }
    ));
    send_ev(RawInputEvent::Button {
        button: MouseButton::Middle,
        pressed: false,
    });
    assert_eq!(
        ring_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        RingUiCommand::Hide
    );
    assert_eq!(
        actions_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        Action::KeyCombo(KeyCombo {
            modifiers: vec![Modifier::Ctrl],
            key: KeyCode::Char('V'),
        })
    );

    // 5. SmartShift rapid vertical flick injects extra wheel steps via InputInjector.
    assert_eq!(
        send_ev(RawInputEvent::Wheel {
            delta_x: 0,
            delta_y: -1
        }),
        InterceptDecision::PassThrough
    );
    thread::sleep(Duration::from_millis(20));
    assert_eq!(
        send_ev(RawInputEvent::Wheel {
            delta_x: 0,
            delta_y: -1
        }),
        InterceptDecision::PassThrough
    );
    let (dx, dy) = wheels_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(dx, 0);
    assert!(dy < 0);

    // 6. Pause passes remapped SideBack directly through.
    runtime.set_paused(true);
    thread::sleep(Duration::from_millis(30));
    assert_eq!(
        send_ev(RawInputEvent::Button {
            button: MouseButton::SideBack,
            pressed: true,
        }),
        InterceptDecision::PassThrough
    );

    // Resume and verify 4-way gesture works again.
    runtime.set_paused(false);
    thread::sleep(Duration::from_millis(30));
    assert_eq!(
        send_ev(RawInputEvent::Button {
            button: MouseButton::SideBack,
            pressed: true,
        }),
        InterceptDecision::Swallow
    );
    send_ev(RawInputEvent::Move {
        dx: 0,
        dy: 60,
        cursor: None,
    });
    send_ev(RawInputEvent::Button {
        button: MouseButton::SideBack,
        pressed: false,
    });
    assert_eq!(
        actions_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        Action::System(SystemAction::MinimizeWindow)
    );

    runtime.stop();
}

#[test]
fn disk_hot_reload_updates_live_engine_bindings() {
    let tmp = TempDir::new("hotreload");
    let cfg_path = tmp.0.join("config.json");
    let manager = ConfigManager::load_or_create(cfg_path).unwrap();

    let mut initial = manager.current();
    initial.haptics.enabled = false;
    initial.haptics.visual_osd = false;
    manager.save(&initial).unwrap();

    let cb_slot = Arc::new(Mutex::new(None));
    let win_slot = Arc::new(Mutex::new(None));
    let (actions_tx, actions_rx) = bounded::<Action>(16);
    let (wheels_tx, _wheels_rx) = bounded::<(i32, i32)>(16);
    let (ring_tx, _ring_rx) = bounded::<RingUiCommand>(16);
    let (profile_tx, _profile_rx) = bounded::<String>(16);

    let mut runtime = EngineRuntime::start(
        manager.current(),
        Box::new(MockInterceptor {
            cb: Arc::clone(&cb_slot),
        }),
        Box::new(RecordingInjector {
            actions_tx,
            wheels_tx,
        }),
        Box::new(ControlledWindowWatcher {
            tx_slot: Arc::clone(&win_slot),
        }),
        Arc::new(RecordingObserver {
            ring_tx,
            profile_tx,
        }),
    )
    .unwrap();

    // Update config on disk to invert HWHEEL and reload into live runtime.
    let mut updated = manager.current();
    updated.profiles[0]
        .horizontal_wheel
        .as_mut()
        .unwrap()
        .invert = true;
    manager.save(&updated).unwrap();
    runtime.reload_config(manager.reload().unwrap());
    thread::sleep(Duration::from_millis(40));

    let cb = cb_slot.lock().unwrap().as_ref().unwrap().clone();
    assert_eq!(
        cb(RawInputEvent::Wheel {
            delta_x: 1,
            delta_y: 0
        }),
        InterceptDecision::Swallow
    );
    // Inverted right scroll now fires VolumeDown instead of VolumeUp.
    assert_eq!(
        actions_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        Action::Media(MediaAction::VolumeDown)
    );

    runtime.stop();
}
