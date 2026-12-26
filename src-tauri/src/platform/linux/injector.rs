use std::io;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, EventType, InputEvent, KeyCode as EvKey, RelativeAxisCode};

use crate::core::actions::{Action, KeyCombo, SystemAction};
use crate::platform::linux::keymap::{
    all_injectable_keys, keycode_to_evdev, media_to_evdev, modifier_to_evdev, mouse_click_to_evdev,
    system_action_to_chord,
};
use crate::platform::linux::LinuxDesktop;
use crate::platform::{InputInjector, PlatformError};

pub const INJECTOR_DEVICE_NAME: &str = "OpenMouse Virtual Injector";
const UINPUT_REGISTER_SETTLE_MS: u64 = 80;
const KEY_EVENT_SETTLE_MS: u64 = 4;

/// Builds atomic press/release frames for a chord (modifiers down -> key down -> key up -> modifiers up).
pub fn build_chord_frames(keys: &[EvKey]) -> Vec<Vec<InputEvent>> {
    if keys.is_empty() {
        return Vec::new();
    }

    let (modifiers, trigger) = keys.split_at(keys.len() - 1);
    let trigger_key = trigger[0];
    let mut frames = Vec::with_capacity(4);

    if !modifiers.is_empty() {
        frames.push(
            modifiers
                .iter()
                .map(|&k| InputEvent::new(EventType::KEY.0, k.0, 1))
                .collect(),
        );
    }

    frames.push(vec![InputEvent::new(EventType::KEY.0, trigger_key.0, 1)]);
    frames.push(vec![InputEvent::new(EventType::KEY.0, trigger_key.0, 0)]);

    if !modifiers.is_empty() {
        frames.push(
            modifiers
                .iter()
                .rev()
                .map(|&k| InputEvent::new(EventType::KEY.0, k.0, 0))
                .collect(),
        );
    }

    frames
}

pub fn combo_to_evdev_chord(combo: &KeyCombo) -> Vec<EvKey> {
    let mut keys: Vec<EvKey> = combo
        .modifiers
        .iter()
        .copied()
        .map(modifier_to_evdev)
        .collect();
    keys.push(keycode_to_evdev(combo.key));
    keys
}

pub struct LinuxInputInjector {
    desktop: LinuxDesktop,
    device: Mutex<Option<VirtualDevice>>,
}

impl LinuxInputInjector {
    pub fn new(desktop: LinuxDesktop) -> Self {
        Self {
            desktop,
            device: Mutex::new(None),
        }
    }

    fn emit_chord(&self, chord: &[EvKey]) -> Result<(), PlatformError> {
        let frames = build_chord_frames(chord);
        if frames.is_empty() {
            return Ok(());
        }

        let mut guard = self
            .device
            .lock()
            .map_err(|_| PlatformError::Backend("injector mutex poisoned".to_string()))?;

        if guard.is_none() {
            let vdev = create_virtual_injector()?;
            *guard = Some(vdev);
            // Allow udev/libinput/Mutter to register the new virtual keyboard before first chord.
            thread::sleep(Duration::from_millis(UINPUT_REGISTER_SETTLE_MS));
        }

        let vdev = guard
            .as_mut()
            .expect("virtual injector device must exist after init");

        for (idx, frame) in frames.iter().enumerate() {
            vdev.emit(frame).map_err(map_uinput_error)?;
            if idx + 1 < frames.len() {
                thread::sleep(Duration::from_millis(KEY_EVENT_SETTLE_MS));
            }
        }

        Ok(())
    }

    fn spawn_terminal(&self) -> Result<(), PlatformError> {
        let mut candidates: Vec<String> = Vec::new();
        if let Ok(env_term) = std::env::var("TERMINAL") {
            let trimmed = env_term.trim();
            if !trimmed.is_empty() {
                candidates.push(trimmed.to_string());
            }
        }

        // GNOME 47+ (Arch) uses ptyxis / kgx (GNOME Console) / gnome-terminal, followed by common Linux terminals.
        for candidate in [
            "ptyxis",
            "kgx",
            "gnome-terminal",
            "alacritty",
            "kitty",
            "foot",
            "wezterm",
            "konsole",
            "xterm",
        ] {
            candidates.push(candidate.to_string());
        }

        for binary in &candidates {
            match Command::new(binary)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(_) => {
                    tracing::info!(terminal = %binary, "launched terminal");
                    return Ok(());
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => {
                    tracing::warn!(terminal = %binary, %err, "failed to launch terminal candidate");
                }
            }
        }

        Err(PlatformError::Backend(
            "no supported terminal emulator found (set $TERMINAL or install kgx/ptyxis/gnome-terminal)".to_string(),
        ))
    }
}

impl InputInjector for LinuxInputInjector {
    fn execute(&self, action: &Action) -> Result<(), PlatformError> {
        match action {
            Action::None | Action::TriggerActionsRing => Ok(()),
            Action::KeyCombo(combo) => {
                let chord = combo_to_evdev_chord(combo);
                self.emit_chord(&chord)
            }
            Action::Media(media) => self.emit_chord(&[media_to_evdev(*media)]),
            Action::MouseClick(click) => self.emit_chord(&[mouse_click_to_evdev(*click)]),
            Action::System(SystemAction::LaunchTerminal) => self.spawn_terminal(),
            Action::System(sys) => {
                if let Some(chord) = system_action_to_chord(*sys, &self.desktop) {
                    self.emit_chord(&chord)
                } else {
                    Ok(())
                }
            }
        }
    }

    fn inject_wheel(&self, delta_x: i32, delta_y: i32) -> Result<(), PlatformError> {
        if delta_x == 0 && delta_y == 0 {
            return Ok(());
        }

        let mut guard = self
            .device
            .lock()
            .map_err(|_| PlatformError::Backend("injector mutex poisoned".to_string()))?;

        if guard.is_none() {
            let vdev = create_virtual_injector()?;
            *guard = Some(vdev);
            thread::sleep(Duration::from_millis(UINPUT_REGISTER_SETTLE_MS));
        }

        let vdev = guard
            .as_mut()
            .expect("virtual injector device must exist after init");

        let mut events = Vec::with_capacity(4);
        if delta_y != 0 {
            events.push(InputEvent::new(
                EventType::RELATIVE.0,
                RelativeAxisCode::REL_WHEEL.0,
                delta_y,
            ));
            events.push(InputEvent::new(
                EventType::RELATIVE.0,
                RelativeAxisCode::REL_WHEEL_HI_RES.0,
                delta_y.saturating_mul(120),
            ));
        }
        if delta_x != 0 {
            events.push(InputEvent::new(
                EventType::RELATIVE.0,
                RelativeAxisCode::REL_HWHEEL.0,
                delta_x,
            ));
            events.push(InputEvent::new(
                EventType::RELATIVE.0,
                RelativeAxisCode::REL_HWHEEL_HI_RES.0,
                delta_x.saturating_mul(120),
            ));
        }

        vdev.emit(&events).map_err(map_uinput_error)
    }

    fn inject_pointer_nudge(&self) -> Result<(), PlatformError> {
        let mut guard = self
            .device
            .lock()
            .map_err(|_| PlatformError::Backend("injector mutex poisoned".to_string()))?;

        if guard.is_none() {
            let vdev = create_virtual_injector()?;
            *guard = Some(vdev);
            thread::sleep(Duration::from_millis(UINPUT_REGISTER_SETTLE_MS));
        }

        let vdev = guard
            .as_mut()
            .expect("virtual injector device must exist after init");

        // Emit +1 and -1 separated by one display frame (~16 ms) so libinput/Mutter does not
        // coalesce them into zero delta; net cursor displacement stays 0 px while guaranteeing
        // Wayland delivers a fresh `wl_pointer.motion` coordinate to the newly mapped overlay.
        vdev.emit(&[InputEvent::new(
            EventType::RELATIVE.0,
            RelativeAxisCode::REL_X.0,
            1,
        )])
        .map_err(map_uinput_error)?;
        thread::sleep(Duration::from_millis(16));
        vdev.emit(&[InputEvent::new(
            EventType::RELATIVE.0,
            RelativeAxisCode::REL_X.0,
            -1,
        )])
        .map_err(map_uinput_error)
    }
}

fn create_virtual_injector() -> Result<VirtualDevice, PlatformError> {
    let keys = all_injectable_keys();
    let mut rel_axes = AttributeSet::<RelativeAxisCode>::new();
    rel_axes.insert(RelativeAxisCode::REL_X);
    rel_axes.insert(RelativeAxisCode::REL_Y);
    rel_axes.insert(RelativeAxisCode::REL_WHEEL);
    rel_axes.insert(RelativeAxisCode::REL_WHEEL_HI_RES);
    rel_axes.insert(RelativeAxisCode::REL_HWHEEL);
    rel_axes.insert(RelativeAxisCode::REL_HWHEEL_HI_RES);
    VirtualDevice::builder()
        .map_err(map_uinput_error)?
        .name(INJECTOR_DEVICE_NAME)
        .with_keys(&keys)
        .map_err(map_uinput_error)?
        .with_relative_axes(&rel_axes)
        .map_err(map_uinput_error)?
        .build()
        .map_err(map_uinput_error)
}

fn map_uinput_error(err: io::Error) -> PlatformError {
    if err.kind() == io::ErrorKind::PermissionDenied {
        PlatformError::PermissionDenied(
            "cannot open /dev/uinput — run `sudo ./scripts/setup-linux-udev.sh` and re-login"
                .to_string(),
        )
    } else {
        PlatformError::Io(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::actions::{KeyCode as CoreKeyCode, Modifier};

    #[test]
    fn builds_ordered_press_and_reverse_release_frames() {
        let combo = KeyCombo {
            modifiers: vec![Modifier::Ctrl, Modifier::Shift],
            key: CoreKeyCode::Tab,
        };
        let chord = combo_to_evdev_chord(&combo);
        let frames = build_chord_frames(&chord);

        assert_eq!(frames.len(), 4);
        // Frame 0: Ctrl down, Shift down
        assert_eq!(frames[0][0].code(), EvKey::KEY_LEFTCTRL.0);
        assert_eq!(frames[0][0].value(), 1);
        assert_eq!(frames[0][1].code(), EvKey::KEY_LEFTSHIFT.0);
        assert_eq!(frames[0][1].value(), 1);

        // Frame 1: Tab down
        assert_eq!(frames[1][0].code(), EvKey::KEY_TAB.0);
        assert_eq!(frames[1][0].value(), 1);

        // Frame 2: Tab up
        assert_eq!(frames[2][0].code(), EvKey::KEY_TAB.0);
        assert_eq!(frames[2][0].value(), 0);

        // Frame 3: Shift up, Ctrl up (reverse release order)
        assert_eq!(frames[3][0].code(), EvKey::KEY_LEFTSHIFT.0);
        assert_eq!(frames[3][0].value(), 0);
        assert_eq!(frames[3][1].code(), EvKey::KEY_LEFTCTRL.0);
        assert_eq!(frames[3][1].value(), 0);
    }

    #[test]
    fn builds_two_frames_for_single_key() {
        let frames = build_chord_frames(&[EvKey::KEY_VOLUMEUP]);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0][0].value(), 1);
        assert_eq!(frames[1][0].value(), 0);
    }

    #[test]
    fn handles_empty_chord_and_three_modifier_reverse_release() {
        assert!(build_chord_frames(&[]).is_empty());

        let chord = vec![
            EvKey::KEY_LEFTCTRL,
            EvKey::KEY_LEFTSHIFT,
            EvKey::KEY_LEFTALT,
            EvKey::KEY_F5,
        ];
        let frames = build_chord_frames(&chord);
        assert_eq!(frames.len(), 4);
        assert_eq!(frames[0].len(), 3);
        assert_eq!(frames[3][0].code(), EvKey::KEY_LEFTALT.0);
        assert_eq!(frames[3][1].code(), EvKey::KEY_LEFTSHIFT.0);
        assert_eq!(frames[3][2].code(), EvKey::KEY_LEFTCTRL.0);

        let mid = build_chord_frames(&[EvKey::BTN_MIDDLE]);
        assert_eq!(mid.len(), 2);
        assert_eq!(mid[0][0].code(), EvKey::BTN_MIDDLE.0);
        assert_eq!(mid[0][0].value(), 1);
        assert_eq!(mid[1][0].value(), 0);
    }
}
