use evdev::{AttributeSet, KeyCode as EvKey};

use crate::core::actions::{
    KeyCode as CoreKeyCode, MediaAction, Modifier, MouseClickAction, SystemAction,
};
use crate::platform::linux::LinuxDesktop;
use crate::platform::MouseButton;

pub fn evdev_key_to_mouse_button(key: EvKey) -> Option<MouseButton> {
    match key {
        EvKey::BTN_LEFT => Some(MouseButton::Left),
        EvKey::BTN_RIGHT => Some(MouseButton::Right),
        EvKey::BTN_MIDDLE => Some(MouseButton::Middle),
        EvKey::BTN_SIDE | EvKey::BTN_BACK => Some(MouseButton::SideBack),
        EvKey::BTN_EXTRA | EvKey::BTN_FORWARD => Some(MouseButton::SideForward),
        EvKey::BTN_TASK => Some(MouseButton::Extra),
        _ => None,
    }
}

pub fn modifier_to_evdev(modifier: Modifier) -> EvKey {
    match modifier {
        Modifier::Ctrl => EvKey::KEY_LEFTCTRL,
        Modifier::Shift => EvKey::KEY_LEFTSHIFT,
        Modifier::Alt => EvKey::KEY_LEFTALT,
        Modifier::Meta => EvKey::KEY_LEFTMETA,
    }
}

pub fn keycode_to_evdev(key: CoreKeyCode) -> EvKey {
    match key {
        CoreKeyCode::Char(c) => match c.to_ascii_uppercase() {
            'A' => EvKey::KEY_A,
            'B' => EvKey::KEY_B,
            'C' => EvKey::KEY_C,
            'D' => EvKey::KEY_D,
            'E' => EvKey::KEY_E,
            'F' => EvKey::KEY_F,
            'G' => EvKey::KEY_G,
            'H' => EvKey::KEY_H,
            'I' => EvKey::KEY_I,
            'J' => EvKey::KEY_J,
            'K' => EvKey::KEY_K,
            'L' => EvKey::KEY_L,
            'M' => EvKey::KEY_M,
            'N' => EvKey::KEY_N,
            'O' => EvKey::KEY_O,
            'P' => EvKey::KEY_P,
            'Q' => EvKey::KEY_Q,
            'R' => EvKey::KEY_R,
            'S' => EvKey::KEY_S,
            'T' => EvKey::KEY_T,
            'U' => EvKey::KEY_U,
            'V' => EvKey::KEY_V,
            'W' => EvKey::KEY_W,
            'X' => EvKey::KEY_X,
            'Y' => EvKey::KEY_Y,
            'Z' => EvKey::KEY_Z,
            _ => EvKey::KEY_RESERVED,
        },
        CoreKeyCode::Digit(d) => match d {
            '0' => EvKey::KEY_0,
            '1' => EvKey::KEY_1,
            '2' => EvKey::KEY_2,
            '3' => EvKey::KEY_3,
            '4' => EvKey::KEY_4,
            '5' => EvKey::KEY_5,
            '6' => EvKey::KEY_6,
            '7' => EvKey::KEY_7,
            '8' => EvKey::KEY_8,
            '9' => EvKey::KEY_9,
            _ => EvKey::KEY_RESERVED,
        },
        CoreKeyCode::F(n) => match n {
            1 => EvKey::KEY_F1,
            2 => EvKey::KEY_F2,
            3 => EvKey::KEY_F3,
            4 => EvKey::KEY_F4,
            5 => EvKey::KEY_F5,
            6 => EvKey::KEY_F6,
            7 => EvKey::KEY_F7,
            8 => EvKey::KEY_F8,
            9 => EvKey::KEY_F9,
            10 => EvKey::KEY_F10,
            11 => EvKey::KEY_F11,
            12 => EvKey::KEY_F12,
            _ => EvKey::KEY_RESERVED,
        },
        CoreKeyCode::Tab => EvKey::KEY_TAB,
        CoreKeyCode::Enter => EvKey::KEY_ENTER,
        CoreKeyCode::Escape => EvKey::KEY_ESC,
        CoreKeyCode::Space => EvKey::KEY_SPACE,
        CoreKeyCode::Backspace => EvKey::KEY_BACKSPACE,
        CoreKeyCode::Delete => EvKey::KEY_DELETE,
        CoreKeyCode::Insert => EvKey::KEY_INSERT,
        CoreKeyCode::Home => EvKey::KEY_HOME,
        CoreKeyCode::End => EvKey::KEY_END,
        CoreKeyCode::PageUp => EvKey::KEY_PAGEUP,
        CoreKeyCode::PageDown => EvKey::KEY_PAGEDOWN,
        CoreKeyCode::Up => EvKey::KEY_UP,
        CoreKeyCode::Down => EvKey::KEY_DOWN,
        CoreKeyCode::Left => EvKey::KEY_LEFT,
        CoreKeyCode::Right => EvKey::KEY_RIGHT,
        CoreKeyCode::PrintScreen => EvKey::KEY_SYSRQ,
        CoreKeyCode::Minus => EvKey::KEY_MINUS,
        CoreKeyCode::Equal => EvKey::KEY_EQUAL,
        CoreKeyCode::BracketLeft => EvKey::KEY_LEFTBRACE,
        CoreKeyCode::BracketRight => EvKey::KEY_RIGHTBRACE,
    }
}

pub fn media_to_evdev(media: MediaAction) -> EvKey {
    match media {
        MediaAction::VolumeUp => EvKey::KEY_VOLUMEUP,
        MediaAction::VolumeDown => EvKey::KEY_VOLUMEDOWN,
        MediaAction::VolumeMute => EvKey::KEY_MUTE,
        MediaAction::PlayPause => EvKey::KEY_PLAYPAUSE,
        MediaAction::NextTrack => EvKey::KEY_NEXTSONG,
        MediaAction::PrevTrack => EvKey::KEY_PREVIOUSSONG,
    }
}

pub fn mouse_click_to_evdev(click: MouseClickAction) -> EvKey {
    match click {
        MouseClickAction::LeftClick => EvKey::BTN_LEFT,
        MouseClickAction::RightClick => EvKey::BTN_RIGHT,
        MouseClickAction::MiddleClick => EvKey::BTN_MIDDLE,
    }
}

/// Maps high-level system actions to desktop-appropriate key chords (GNOME Wayland default on Arch).
pub fn system_action_to_chord(action: SystemAction, desktop: &LinuxDesktop) -> Option<Vec<EvKey>> {
    match action {
        SystemAction::BrowserBack => Some(vec![EvKey::KEY_BACK]),
        SystemAction::BrowserForward => Some(vec![EvKey::KEY_FORWARD]),
        SystemAction::MaximizeWindow => Some(vec![EvKey::KEY_LEFTMETA, EvKey::KEY_UP]),
        SystemAction::MinimizeWindow => match desktop {
            LinuxDesktop::Kde => Some(vec![EvKey::KEY_LEFTMETA, EvKey::KEY_PAGEDOWN]),
            _ => Some(vec![EvKey::KEY_LEFTMETA, EvKey::KEY_H]),
        },
        SystemAction::PrevWorkspace => match desktop {
            LinuxDesktop::Kde => Some(vec![
                EvKey::KEY_LEFTCTRL,
                EvKey::KEY_LEFTMETA,
                EvKey::KEY_LEFT,
            ]),
            _ => Some(vec![
                EvKey::KEY_LEFTCTRL,
                EvKey::KEY_LEFTALT,
                EvKey::KEY_LEFT,
            ]),
        },
        SystemAction::NextWorkspace => match desktop {
            LinuxDesktop::Kde => Some(vec![
                EvKey::KEY_LEFTCTRL,
                EvKey::KEY_LEFTMETA,
                EvKey::KEY_RIGHT,
            ]),
            _ => Some(vec![
                EvKey::KEY_LEFTCTRL,
                EvKey::KEY_LEFTALT,
                EvKey::KEY_RIGHT,
            ]),
        },
        SystemAction::SnapLeft => Some(vec![EvKey::KEY_LEFTMETA, EvKey::KEY_LEFT]),
        SystemAction::SnapRight => Some(vec![EvKey::KEY_LEFTMETA, EvKey::KEY_RIGHT]),
        SystemAction::LaunchTerminal => None,
    }
}

pub fn all_injectable_keys() -> AttributeSet<EvKey> {
    let mut keys = AttributeSet::<EvKey>::new();

    for modifier in [
        Modifier::Ctrl,
        Modifier::Shift,
        Modifier::Alt,
        Modifier::Meta,
    ] {
        keys.insert(modifier_to_evdev(modifier));
    }

    for ch in 'A'..='Z' {
        keys.insert(keycode_to_evdev(CoreKeyCode::Char(ch)));
    }
    for digit in '0'..='9' {
        keys.insert(keycode_to_evdev(CoreKeyCode::Digit(digit)));
    }
    for f in 1..=12 {
        keys.insert(keycode_to_evdev(CoreKeyCode::F(f)));
    }

    for special in [
        CoreKeyCode::Tab,
        CoreKeyCode::Enter,
        CoreKeyCode::Escape,
        CoreKeyCode::Space,
        CoreKeyCode::Backspace,
        CoreKeyCode::Delete,
        CoreKeyCode::Insert,
        CoreKeyCode::Home,
        CoreKeyCode::End,
        CoreKeyCode::PageUp,
        CoreKeyCode::PageDown,
        CoreKeyCode::Up,
        CoreKeyCode::Down,
        CoreKeyCode::Left,
        CoreKeyCode::Right,
        CoreKeyCode::PrintScreen,
        CoreKeyCode::Minus,
        CoreKeyCode::Equal,
        CoreKeyCode::BracketLeft,
        CoreKeyCode::BracketRight,
    ] {
        keys.insert(keycode_to_evdev(special));
    }

    for media in [
        MediaAction::VolumeUp,
        MediaAction::VolumeDown,
        MediaAction::VolumeMute,
        MediaAction::PlayPause,
        MediaAction::NextTrack,
        MediaAction::PrevTrack,
    ] {
        keys.insert(media_to_evdev(media));
    }

    keys.insert(EvKey::KEY_BACK);
    keys.insert(EvKey::KEY_FORWARD);
    keys.insert(EvKey::BTN_LEFT);
    keys.insert(EvKey::BTN_RIGHT);
    keys.insert(EvKey::BTN_MIDDLE);

    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_mouse_buttons_including_back_and_forward_aliases() {
        assert_eq!(
            evdev_key_to_mouse_button(EvKey::BTN_SIDE),
            Some(MouseButton::SideBack)
        );
        assert_eq!(
            evdev_key_to_mouse_button(EvKey::BTN_BACK),
            Some(MouseButton::SideBack)
        );
        assert_eq!(
            evdev_key_to_mouse_button(EvKey::BTN_EXTRA),
            Some(MouseButton::SideForward)
        );
        assert_eq!(
            evdev_key_to_mouse_button(EvKey::BTN_FORWARD),
            Some(MouseButton::SideForward)
        );
        assert_eq!(evdev_key_to_mouse_button(EvKey::KEY_A), None);
    }

    #[test]
    fn maps_gnome_and_kde_system_shortcuts() {
        assert_eq!(
            system_action_to_chord(SystemAction::MinimizeWindow, &LinuxDesktop::Gnome),
            Some(vec![EvKey::KEY_LEFTMETA, EvKey::KEY_H])
        );
        assert_eq!(
            system_action_to_chord(SystemAction::PrevWorkspace, &LinuxDesktop::Gnome),
            Some(vec![
                EvKey::KEY_LEFTCTRL,
                EvKey::KEY_LEFTALT,
                EvKey::KEY_LEFT
            ])
        );
        assert_eq!(
            system_action_to_chord(SystemAction::NextWorkspace, &LinuxDesktop::Kde),
            Some(vec![
                EvKey::KEY_LEFTCTRL,
                EvKey::KEY_LEFTMETA,
                EvKey::KEY_RIGHT
            ])
        );
        assert_eq!(
            system_action_to_chord(SystemAction::LaunchTerminal, &LinuxDesktop::Gnome),
            None
        );
    }

    #[test]
    fn injectable_keyset_covers_all_core_keys_and_media() {
        let keys = all_injectable_keys();
        for m in [
            Modifier::Ctrl,
            Modifier::Shift,
            Modifier::Alt,
            Modifier::Meta,
        ] {
            assert!(keys.contains(modifier_to_evdev(m)));
        }
        for c in 'A'..='Z' {
            let k = keycode_to_evdev(CoreKeyCode::Char(c));
            assert_ne!(k, EvKey::KEY_RESERVED);
            assert!(keys.contains(k));
        }
        for d in '0'..='9' {
            let k = keycode_to_evdev(CoreKeyCode::Digit(d));
            assert_ne!(k, EvKey::KEY_RESERVED);
            assert!(keys.contains(k));
        }
        for n in 1..=12 {
            let k = keycode_to_evdev(CoreKeyCode::F(n));
            assert_ne!(k, EvKey::KEY_RESERVED);
            assert!(keys.contains(k));
        }
        for media in [
            MediaAction::VolumeUp,
            MediaAction::VolumeDown,
            MediaAction::VolumeMute,
            MediaAction::PlayPause,
            MediaAction::NextTrack,
            MediaAction::PrevTrack,
        ] {
            assert!(keys.contains(media_to_evdev(media)));
        }
        for click in [
            MouseClickAction::LeftClick,
            MouseClickAction::RightClick,
            MouseClickAction::MiddleClick,
        ] {
            assert!(keys.contains(mouse_click_to_evdev(click)));
        }
        for desktop in [
            LinuxDesktop::Gnome,
            LinuxDesktop::Kde,
            LinuxDesktop::Hyprland,
            LinuxDesktop::Sway,
        ] {
            for sys in [
                SystemAction::BrowserBack,
                SystemAction::BrowserForward,
                SystemAction::MaximizeWindow,
                SystemAction::MinimizeWindow,
                SystemAction::PrevWorkspace,
                SystemAction::NextWorkspace,
                SystemAction::SnapLeft,
                SystemAction::SnapRight,
            ] {
                let chord = system_action_to_chord(sys, &desktop).unwrap();
                assert!(!chord.is_empty());
                for k in chord {
                    assert!(keys.contains(k), "missing {k:?} for {sys:?} on {desktop:?}");
                }
            }
        }
    }
}
