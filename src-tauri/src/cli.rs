use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::core::actions::Action;
use crate::core::config::ConfigManager;
use crate::core::engine::{EngineObserver, EngineRuntime, RingUiCommand};
use crate::platform::{self, InterceptDecision, MouseButton, RawInputEvent};

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "linux")]
extern "C" fn handle_termination_signal(_sig: libc::c_int) {
    STOP_REQUESTED.store(true, Ordering::SeqCst);
}

#[cfg(target_os = "linux")]
fn install_signal_handlers() {
    STOP_REQUESTED.store(false, Ordering::SeqCst);
    unsafe {
        libc::signal(
            libc::SIGINT,
            handle_termination_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGTERM,
            handle_termination_signal as *const () as libc::sighandler_t,
        );
    }
}

#[cfg(not(target_os = "linux"))]
fn install_signal_handlers() {
    STOP_REQUESTED.store(false, Ordering::SeqCst);
}

/// Runs Phase 2 CLI verification modes when flags are passed; returns `None` to launch Tauri GUI.
pub fn try_run_cli(args: &[String]) -> Option<i32> {
    if args.len() <= 1 {
        return None;
    }

    match args[1].as_str() {
        "--background" | "--minimized" => None,
        "-h" | "--help" => {
            print_usage(&args[0]);
            Some(0)
        }
        "--list-devices" => Some(run_list_devices()),
        "--monitor" => Some(run_monitor(&args[2..])),
        "--run-engine" => Some(run_engine_cli(&args[2..])),
        "--test-inject" => Some(run_test_inject(&args[2..])),
        other => {
            eprintln!("Unknown argument: {other}");
            print_usage(&args[0]);
            Some(2)
        }
    }
}

fn print_usage(bin: &str) {
    println!("Philips SPK7858 Open Mouse — Phase 2 Verification CLI");
    println!("Usage:");
    println!("  {bin}                               Launch Tauri desktop app");
    println!("  {bin} --list-devices                List readable evdev input devices");
    println!("  {bin} --monitor [OPTIONS]           Grab matched mouse and print live events");
    println!("      --filter <name>               Override config.json device_filter");
    println!("      --swallow-test                Swallow SideBack/SideForward/HWHEEL (passthrough rest)");
    println!("      --show-move                   Also print relative mouse Move events");
    println!("  {bin} --run-engine [--filter <name>] Run full Phase 3 remapper/gesture/profile engine in terminal");
    println!("  {bin} --test-inject <ACTION>        Inject an Action (e.g. VolumeUp, Ctrl+C)");
}

fn run_list_devices() -> i32 {
    #[cfg(target_os = "linux")]
    {
        let cfg_filter = ConfigManager::load_default_location()
            .map(|m| m.current().device_filter)
            .unwrap_or_else(|_| "Philips SPK7858".to_string());

        let devices = platform::linux::discover_input_devices();
        if devices.is_empty() {
            eprintln!(
                "No readable /dev/input/event* devices. Run `sudo ./scripts/setup-linux-udev.sh` and re-login (or test via `sg input`)."
            );
            return 1;
        }

        let matched = platform::linux::select_matching_device(&devices, &cfg_filter);
        println!("Configured device_filter: \"{cfg_filter}\"");
        println!("Detected input devices ({}):", devices.len());
        for dev in &devices {
            let is_match = matched.as_ref().is_some_and(|(m, _)| m.path == dev.path);
            let marker = if is_match { "*" } else { " " };
            println!(
                " {marker} {:<20} | {:<36} | ptr={} side={} hwheel={}",
                dev.path.display(),
                dev.name,
                dev.is_pointer,
                dev.has_side_buttons,
                dev.has_hwheel
            );
        }
        0
    }

    #[cfg(not(target_os = "linux"))]
    {
        eprintln!("--list-devices is currently implemented for Linux evdev only.");
        1
    }
}

fn run_monitor(opts: &[String]) -> i32 {
    let mut filter_override: Option<String> = None;
    let mut swallow_test = false;
    let mut show_move = false;

    let mut i = 0;
    while i < opts.len() {
        match opts[i].as_str() {
            "--swallow-test" => swallow_test = true,
            "--show-move" => show_move = true,
            "--filter" => {
                if let Some(val) = opts.get(i + 1) {
                    filter_override = Some(val.clone());
                    i += 1;
                } else {
                    eprintln!("--filter requires a value");
                    return 2;
                }
            }
            other => {
                eprintln!("Unknown --monitor option: {other}");
                return 2;
            }
        }
        i += 1;
    }

    let filter = filter_override.unwrap_or_else(|| {
        ConfigManager::load_default_location()
            .map(|m| m.current().device_filter)
            .unwrap_or_else(|_| "Philips SPK7858".to_string())
    });

    let mut backend = platform::create_backend();
    install_signal_handlers();

    println!(
        "Starting live input monitor | filter=\"{filter}\" | swallow_test={swallow_test} | show_move={show_move}"
    );
    println!("Press Ctrl+C to release device grab cleanly.");

    let cb = Arc::new(move |ev: RawInputEvent| {
        let decision = if swallow_test {
            match ev {
                RawInputEvent::Button {
                    button: MouseButton::SideBack | MouseButton::SideForward,
                    ..
                } => InterceptDecision::Swallow,
                RawInputEvent::Wheel { delta_x, .. } if delta_x != 0 => InterceptDecision::Swallow,
                _ => InterceptDecision::PassThrough,
            }
        } else {
            InterceptDecision::PassThrough
        };

        let tag = match decision {
            InterceptDecision::PassThrough => "PASS   ",
            InterceptDecision::Swallow => "SWALLOW",
        };

        match ev {
            RawInputEvent::Button { button, pressed } => {
                let state = if pressed { "DOWN" } else { "UP  " };
                println!("[{tag}] Button {button:?} {state}");
            }
            RawInputEvent::Wheel { delta_x, delta_y } => {
                println!("[{tag}] Wheel  dx={delta_x} dy={delta_y}");
            }
            RawInputEvent::Move { dx, dy, .. } => {
                if show_move {
                    println!("[{tag}] Move   dx={dx} dy={dy}");
                }
            }
        }

        decision
    });

    if let Err(err) = backend.interceptor.start(&filter, cb) {
        eprintln!("Failed to start input interceptor: {err}");
        return 1;
    }

    while !STOP_REQUESTED.load(Ordering::Acquire) {
        thread::sleep(Duration::from_millis(50));
    }

    println!("\nStopping monitor and releasing device grab...");
    if let Err(err) = backend.interceptor.stop() {
        eprintln!("Warning while stopping interceptor: {err}");
    }
    println!("Released cleanly.");
    0
}

struct CliEngineObserver;

impl EngineObserver for CliEngineObserver {
    fn on_ring_command(&self, cmd: RingUiCommand) {
        match cmd {
            RingUiCommand::HoldProgress {
                total_ms,
                elapsed_ms,
                ..
            } => {
                println!("[HOLD] PROGRESS {elapsed_ms}/{total_ms}ms");
            }
            RingUiCommand::Show { x, y, items, .. } => {
                println!("[RING] SHOW pos=({x:?}, {y:?}) slices={}", items.len());
            }
            RingUiCommand::Highlight { index, dx, dy } => {
                println!("[RING] HIGHLIGHT slice={index:?} vec=({dx:.0}, {dy:.0})");
            }
            RingUiCommand::Osd {
                title, subtitle, ..
            } => {
                println!("[OSD]  {title} ({subtitle:?})");
            }
            RingUiCommand::Hide => {
                println!("[RING] HIDE");
            }
        }
    }

    fn on_profile_changed(&self, profile_name: &str) {
        println!("[PROFILE] Active -> {profile_name}");
    }

    fn on_action_executed(&self, action: &Action) {
        println!("[ACTION] Executed -> {action}");
    }
}

fn run_engine_cli(opts: &[String]) -> i32 {
    let mut filter_override: Option<String> = None;
    let mut i = 0;
    while i < opts.len() {
        match opts[i].as_str() {
            "--filter" => {
                if let Some(val) = opts.get(i + 1) {
                    filter_override = Some(val.clone());
                    i += 1;
                } else {
                    eprintln!("--filter requires a value");
                    return 2;
                }
            }
            other => {
                eprintln!("Unknown --run-engine option: {other}");
                return 2;
            }
        }
        i += 1;
    }

    let manager = match ConfigManager::load_default_location() {
        Ok(m) => m,
        Err(err) => {
            eprintln!("Failed to load config.json: {err}");
            return 1;
        }
    };

    let mut cfg = manager.current();
    if let Some(filter) = filter_override {
        cfg.device_filter = filter;
    }

    let backend = platform::create_backend();
    install_signal_handlers();

    println!(
        "Starting Phase 3 engine | config={} | filter=\"{}\"",
        manager.path().display(),
        cfg.device_filter
    );
    println!("Press Ctrl+C to stop and release device grab cleanly.");

    let mut runtime = match EngineRuntime::start(
        cfg,
        backend.interceptor,
        backend.injector,
        backend.watcher,
        Arc::new(CliEngineObserver),
    ) {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("Failed to start engine runtime: {err}");
            return 1;
        }
    };

    while !STOP_REQUESTED.load(Ordering::Acquire) {
        thread::sleep(Duration::from_millis(50));
    }

    println!("\nStopping engine and releasing device grab...");
    runtime.stop();
    println!("Stopped cleanly.");
    0
}

fn run_test_inject(opts: &[String]) -> i32 {
    let Some(raw_action) = opts.first() else {
        eprintln!("--test-inject requires an action string (e.g. VolumeUp, Ctrl+C)");
        return 2;
    };

    let action: Action = match raw_action.parse() {
        Ok(a) => a,
        Err(err) => {
            eprintln!("Invalid action '{raw_action}': {err}");
            return 2;
        }
    };

    let backend = platform::create_backend();
    println!("Injecting action: {action}");
    match backend.injector.execute(&action) {
        Ok(()) => {
            println!("Injected successfully.");
            0
        }
        Err(err) => {
            eprintln!("Injection failed: {err}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| (*x).to_string()).collect()
    }

    #[test]
    fn gui_launch_flags_return_none() {
        assert_eq!(try_run_cli(&s(&["open-mouse"])), None);
        assert_eq!(try_run_cli(&s(&["open-mouse", "--background"])), None);
        assert_eq!(try_run_cli(&s(&["open-mouse", "--minimized"])), None);
    }

    #[test]
    fn help_and_invalid_cli_arguments_return_expected_exit_codes() {
        assert_eq!(try_run_cli(&s(&["open-mouse", "--help"])), Some(0));
        assert_eq!(try_run_cli(&s(&["open-mouse", "-h"])), Some(0));
        assert_eq!(try_run_cli(&s(&["open-mouse", "--nope"])), Some(2));
        assert_eq!(try_run_cli(&s(&["open-mouse", "--test-inject"])), Some(2));
        assert_eq!(
            try_run_cli(&s(&["open-mouse", "--test-inject", "InvalidAction"])),
            Some(2)
        );
        assert_eq!(
            try_run_cli(&s(&["open-mouse", "--monitor", "--filter"])),
            Some(2)
        );
        assert_eq!(
            try_run_cli(&s(&["open-mouse", "--monitor", "--bogus"])),
            Some(2)
        );
        assert_eq!(
            try_run_cli(&s(&["open-mouse", "--run-engine", "--filter"])),
            Some(2)
        );
        assert_eq!(
            try_run_cli(&s(&["open-mouse", "--run-engine", "--bogus"])),
            Some(2)
        );
    }
}
