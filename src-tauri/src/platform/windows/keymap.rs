use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_BACK, VK_BROWSER_BACK, VK_BROWSER_FORWARD, VK_DELETE, VK_DOWN, VK_END,
    VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_NEXT, VK_OEM_4, VK_OEM_6,
    VK_OEM_MINUS, VK_OEM_PLUS, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SNAPSHOT, VK_SPACE, VK_TAB, VK_UP,
    VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};

use crate::core::actions::{KeyCode, KeyCombo, MediaAction, Modifier, SystemAction};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinKeySpec {
    pub vk: VIRTUAL_KEY,
    pub extended: bool,
}

impl WinKeySpec {
    pub const fn standard(vk: VIRTUAL_KEY) -> Self {
        Self {
            vk,
            extended: false,
        }
    }

    pub const fn extended(vk: VIRTUAL_KEY) -> Self {
        Self { vk, extended: true }
    }
}

pub fn modifier_to_win(modifier: Modifier) -> WinKeySpec {
    match modifier {
        Modifier::Ctrl => WinKeySpec::standard(VK_LCONTROL),
        Modifier::Shift => WinKeySpec::standard(VK_LSHIFT),
        Modifier::Alt => WinKeySpec::standard(VK_LMENU),
        Modifier::Meta => WinKeySpec::extended(VK_LWIN),
    }
}

pub fn keycode_to_win(key: KeyCode) -> Option<WinKeySpec> {
    let spec = match key {
        KeyCode::Char(c) => {
            let upper = c.to_ascii_uppercase();
            if upper.is_ascii_uppercase() {
                WinKeySpec::standard(upper as u16)
            } else {
                return None;
            }
        }
        KeyCode::Digit(d) => {
            if d.is_ascii_digit() {
                WinKeySpec::standard(d as u16)
            } else {
                return None;
            }
        }
        KeyCode::F(n) if (1..=12).contains(&n) => WinKeySpec::standard(VK_F1 + u16::from(n - 1)),
        KeyCode::F(_) => return None,
        KeyCode::Tab => WinKeySpec::standard(VK_TAB),
        KeyCode::Enter => WinKeySpec::standard(VK_RETURN),
        KeyCode::Escape => WinKeySpec::standard(VK_ESCAPE),
        KeyCode::Space => WinKeySpec::standard(VK_SPACE),
        KeyCode::Backspace => WinKeySpec::standard(VK_BACK),
        KeyCode::Delete => WinKeySpec::extended(VK_DELETE),
        KeyCode::Insert => WinKeySpec::extended(VK_INSERT),
        KeyCode::Home => WinKeySpec::extended(VK_HOME),
        KeyCode::End => WinKeySpec::extended(VK_END),
        KeyCode::PageUp => WinKeySpec::extended(VK_PRIOR),
        KeyCode::PageDown => WinKeySpec::extended(VK_NEXT),
        KeyCode::Up => WinKeySpec::extended(VK_UP),
        KeyCode::Down => WinKeySpec::extended(VK_DOWN),
        KeyCode::Left => WinKeySpec::extended(VK_LEFT),
        KeyCode::Right => WinKeySpec::extended(VK_RIGHT),
        KeyCode::PrintScreen => WinKeySpec::extended(VK_SNAPSHOT),
        KeyCode::Minus => WinKeySpec::standard(VK_OEM_MINUS),
        KeyCode::Equal => WinKeySpec::standard(VK_OEM_PLUS),
        KeyCode::BracketLeft => WinKeySpec::standard(VK_OEM_4),
        KeyCode::BracketRight => WinKeySpec::standard(VK_OEM_6),
    };
    Some(spec)
}

pub fn media_to_win(media: MediaAction) -> WinKeySpec {
    match media {
        MediaAction::VolumeUp => WinKeySpec::extended(VK_VOLUME_UP),
        MediaAction::VolumeDown => WinKeySpec::extended(VK_VOLUME_DOWN),
        MediaAction::VolumeMute => WinKeySpec::extended(VK_VOLUME_MUTE),
        MediaAction::PlayPause => WinKeySpec::extended(VK_MEDIA_PLAY_PAUSE),
        MediaAction::NextTrack => WinKeySpec::extended(VK_MEDIA_NEXT_TRACK),
        MediaAction::PrevTrack => WinKeySpec::extended(VK_MEDIA_PREV_TRACK),
    }
}

pub fn combo_to_win_chord(combo: &KeyCombo) -> Vec<WinKeySpec> {
    let mut keys: Vec<WinKeySpec> = combo
        .modifiers
        .iter()
        .copied()
        .map(modifier_to_win)
        .collect();
    if let Some(trigger) = keycode_to_win(combo.key) {
        keys.push(trigger);
    }
    keys
}

/// Maps abstract system actions to native Windows 10/11 virtual key chords.
pub fn system_action_to_win_chord(action: SystemAction) -> Option<Vec<WinKeySpec>> {
    match action {
        SystemAction::BrowserBack => Some(vec![WinKeySpec::extended(VK_BROWSER_BACK)]),
        SystemAction::BrowserForward => Some(vec![WinKeySpec::extended(VK_BROWSER_FORWARD)]),
        SystemAction::MaximizeWindow => Some(vec![
            WinKeySpec::extended(VK_LWIN),
            WinKeySpec::extended(VK_UP),
        ]),
        SystemAction::MinimizeWindow => Some(vec![
            WinKeySpec::extended(VK_LWIN),
            WinKeySpec::extended(VK_DOWN),
        ]),
        SystemAction::PrevWorkspace => Some(vec![
            WinKeySpec::extended(VK_LWIN),
            WinKeySpec::standard(VK_LCONTROL),
            WinKeySpec::extended(VK_LEFT),
        ]),
        SystemAction::NextWorkspace => Some(vec![
            WinKeySpec::extended(VK_LWIN),
            WinKeySpec::standard(VK_LCONTROL),
            WinKeySpec::extended(VK_RIGHT),
        ]),
        SystemAction::SnapLeft => Some(vec![
            WinKeySpec::extended(VK_LWIN),
            WinKeySpec::extended(VK_LEFT),
        ]),
        SystemAction::SnapRight => Some(vec![
            WinKeySpec::extended(VK_LWIN),
            WinKeySpec::extended(VK_RIGHT),
        ]),
        SystemAction::LaunchTerminal => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_windows_virtual_desktop_and_media_keys() {
        assert_eq!(
            system_action_to_win_chord(SystemAction::PrevWorkspace),
            Some(vec![
                WinKeySpec::extended(VK_LWIN),
                WinKeySpec::standard(VK_LCONTROL),
                WinKeySpec::extended(VK_LEFT),
            ])
        );
        assert_eq!(
            media_to_win(MediaAction::VolumeUp),
            WinKeySpec::extended(VK_VOLUME_UP)
        );
        assert_eq!(
            keycode_to_win(KeyCode::Char('c')),
            Some(WinKeySpec::standard(b'C' as u16))
        );
        assert_eq!(
            keycode_to_win(KeyCode::F(12)),
            Some(WinKeySpec::standard(VK_F1 + 11))
        );
        assert_eq!(keycode_to_win(KeyCode::F(0)), None);
        assert_eq!(keycode_to_win(KeyCode::F(13)), None);
    }

    #[test]
    fn sets_extended_flag_on_navigation_meta_and_media_keys() {
        assert!(modifier_to_win(Modifier::Meta).extended);
        assert!(!modifier_to_win(Modifier::Ctrl).extended);
        assert!(keycode_to_win(KeyCode::PrintScreen).unwrap().extended);
        assert!(keycode_to_win(KeyCode::Delete).unwrap().extended);
        assert!(keycode_to_win(KeyCode::Left).unwrap().extended);
        assert!(!keycode_to_win(KeyCode::Tab).unwrap().extended);
        assert!(media_to_win(MediaAction::PlayPause).extended);
        assert!(system_action_to_win_chord(SystemAction::LaunchTerminal).is_none());

        let combo = KeyCombo {
            modifiers: vec![Modifier::Ctrl, Modifier::Shift],
            key: KeyCode::Tab,
        };
        let chord = combo_to_win_chord(&combo);
        assert_eq!(chord.len(), 3);
        assert_eq!(chord[0].vk, VK_LCONTROL);
        assert_eq!(chord[1].vk, VK_LSHIFT);
        assert_eq!(chord[2].vk, VK_TAB);
    }
}
