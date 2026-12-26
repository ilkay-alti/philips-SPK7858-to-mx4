use std::fmt;
use std::str::FromStr;

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum ActionParseError {
    #[error("action string cannot be empty")]
    Empty,
    #[error("duplicate modifier '{0}' in key combo '{1}'")]
    DuplicateModifier(String, String),
    #[error("missing trigger key in combo '{0}'")]
    MissingKey(String),
    #[error("unknown action or key token '{0}'")]
    UnknownToken(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Modifier {
    Ctrl,
    Shift,
    Alt,
    Meta,
}

impl Modifier {
    fn from_token(token: &str) -> Option<Self> {
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => Some(Self::Ctrl),
            "shift" => Some(Self::Shift),
            "alt" => Some(Self::Alt),
            "meta" | "super" | "win" | "cmd" => Some(Self::Meta),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ctrl => "Ctrl",
            Self::Shift => "Shift",
            Self::Alt => "Alt",
            Self::Meta => "Meta",
        }
    }
}

impl fmt::Display for Modifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    Char(char),
    Digit(char),
    F(u8),
    Tab,
    Enter,
    Escape,
    Space,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    PrintScreen,
    Minus,
    Equal,
    BracketLeft,
    BracketRight,
}

impl KeyCode {
    fn from_token(token: &str) -> Option<Self> {
        if token.len() == 1 {
            let ch = token.chars().next()?;
            if ch.is_ascii_alphabetic() {
                return Some(Self::Char(ch.to_ascii_uppercase()));
            }
            if ch.is_ascii_digit() {
                return Some(Self::Digit(ch));
            }
        }

        let lower = token.to_ascii_lowercase();
        if let Some(num_str) = lower.strip_prefix('f') {
            if let Ok(n) = num_str.parse::<u8>() {
                if (1..=12).contains(&n) {
                    return Some(Self::F(n));
                }
            }
        }

        match lower.as_str() {
            "tab" => Some(Self::Tab),
            "enter" | "return" => Some(Self::Enter),
            "escape" | "esc" => Some(Self::Escape),
            "space" => Some(Self::Space),
            "backspace" => Some(Self::Backspace),
            "delete" | "del" => Some(Self::Delete),
            "insert" | "ins" => Some(Self::Insert),
            "home" => Some(Self::Home),
            "end" => Some(Self::End),
            "pageup" | "pgup" => Some(Self::PageUp),
            "pagedown" | "pgdn" => Some(Self::PageDown),
            "up" | "arrowup" => Some(Self::Up),
            "down" | "arrowdown" => Some(Self::Down),
            "left" | "arrowleft" => Some(Self::Left),
            "right" | "arrowright" => Some(Self::Right),
            "printscreen" | "prtsc" | "sysrq" => Some(Self::PrintScreen),
            "minus" | "-" => Some(Self::Minus),
            "equal" | "=" => Some(Self::Equal),
            "bracketleft" | "[" => Some(Self::BracketLeft),
            "bracketright" | "]" => Some(Self::BracketRight),
            _ => None,
        }
    }
}

impl fmt::Display for KeyCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Char(c) | Self::Digit(c) => write!(f, "{c}"),
            Self::F(n) => write!(f, "F{n}"),
            Self::Tab => f.write_str("Tab"),
            Self::Enter => f.write_str("Enter"),
            Self::Escape => f.write_str("Escape"),
            Self::Space => f.write_str("Space"),
            Self::Backspace => f.write_str("Backspace"),
            Self::Delete => f.write_str("Delete"),
            Self::Insert => f.write_str("Insert"),
            Self::Home => f.write_str("Home"),
            Self::End => f.write_str("End"),
            Self::PageUp => f.write_str("PageUp"),
            Self::PageDown => f.write_str("PageDown"),
            Self::Up => f.write_str("Up"),
            Self::Down => f.write_str("Down"),
            Self::Left => f.write_str("Left"),
            Self::Right => f.write_str("Right"),
            Self::PrintScreen => f.write_str("PrintScreen"),
            Self::Minus => f.write_str("Minus"),
            Self::Equal => f.write_str("Equal"),
            Self::BracketLeft => f.write_str("BracketLeft"),
            Self::BracketRight => f.write_str("BracketRight"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyCombo {
    pub modifiers: Vec<Modifier>,
    pub key: KeyCode,
}

impl fmt::Display for KeyCombo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for modifier in &self.modifiers {
            write!(f, "{modifier}+")?;
        }
        write!(f, "{}", self.key)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaAction {
    VolumeUp,
    VolumeDown,
    VolumeMute,
    PlayPause,
    NextTrack,
    PrevTrack,
}

impl fmt::Display for MediaAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::VolumeUp => "VolumeUp",
            Self::VolumeDown => "VolumeDown",
            Self::VolumeMute => "VolumeMute",
            Self::PlayPause => "MediaPlayPause",
            Self::NextTrack => "MediaNext",
            Self::PrevTrack => "MediaPrev",
        };
        f.write_str(s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SystemAction {
    BrowserBack,
    BrowserForward,
    MaximizeWindow,
    MinimizeWindow,
    PrevWorkspace,
    NextWorkspace,
    SnapLeft,
    SnapRight,
    LaunchTerminal,
}

impl fmt::Display for SystemAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::BrowserBack => "BrowserBack",
            Self::BrowserForward => "BrowserForward",
            Self::MaximizeWindow => "MaximizeWindow",
            Self::MinimizeWindow => "MinimizeWindow",
            Self::PrevWorkspace => "PrevWorkspace",
            Self::NextWorkspace => "NextWorkspace",
            Self::SnapLeft => "SnapLeft",
            Self::SnapRight => "SnapRight",
            Self::LaunchTerminal => "LaunchTerminal",
        };
        f.write_str(s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseClickAction {
    LeftClick,
    RightClick,
    MiddleClick,
}

impl fmt::Display for MouseClickAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::LeftClick => "LeftClick",
            Self::RightClick => "RightClick",
            Self::MiddleClick => "MiddleClick",
        };
        f.write_str(s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Action {
    None,
    KeyCombo(KeyCombo),
    Media(MediaAction),
    System(SystemAction),
    MouseClick(MouseClickAction),
    TriggerActionsRing,
}

impl FromStr for Action {
    type Err = ActionParseError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ActionParseError::Empty);
        }

        match trimmed.to_ascii_lowercase().as_str() {
            "none" | "passthrough" => return Ok(Self::None),
            "triggeractionsring" => return Ok(Self::TriggerActionsRing),
            "volumeup" => return Ok(Self::Media(MediaAction::VolumeUp)),
            "volumedown" => return Ok(Self::Media(MediaAction::VolumeDown)),
            "volumemute" | "mute" => return Ok(Self::Media(MediaAction::VolumeMute)),
            "mediaplaypause" | "playpause" => return Ok(Self::Media(MediaAction::PlayPause)),
            "medianext" | "nexttrack" => return Ok(Self::Media(MediaAction::NextTrack)),
            "mediaprev" | "prevtrack" => return Ok(Self::Media(MediaAction::PrevTrack)),
            "browserback" => return Ok(Self::System(SystemAction::BrowserBack)),
            "browserforward" => return Ok(Self::System(SystemAction::BrowserForward)),
            "maximizewindow" => return Ok(Self::System(SystemAction::MaximizeWindow)),
            "minimizewindow" => return Ok(Self::System(SystemAction::MinimizeWindow)),
            "prevworkspace" => return Ok(Self::System(SystemAction::PrevWorkspace)),
            "nextworkspace" => return Ok(Self::System(SystemAction::NextWorkspace)),
            "snapleft" => return Ok(Self::System(SystemAction::SnapLeft)),
            "snapright" => return Ok(Self::System(SystemAction::SnapRight)),
            "launchterminal" => return Ok(Self::System(SystemAction::LaunchTerminal)),
            "leftclick" => return Ok(Self::MouseClick(MouseClickAction::LeftClick)),
            "rightclick" => return Ok(Self::MouseClick(MouseClickAction::RightClick)),
            "middleclick" => return Ok(Self::MouseClick(MouseClickAction::MiddleClick)),
            _ => {}
        }

        let parts: Vec<&str> = trimmed.split('+').map(str::trim).collect();
        if parts.iter().any(|p| p.is_empty()) {
            return Err(ActionParseError::MissingKey(trimmed.to_string()));
        }

        let (mod_parts, key_part) = parts.split_at(parts.len() - 1);
        let mut modifiers = Vec::with_capacity(mod_parts.len());

        for &part in mod_parts {
            let modifier = Modifier::from_token(part)
                .ok_or_else(|| ActionParseError::UnknownToken(part.to_string()))?;
            if modifiers.contains(&modifier) {
                return Err(ActionParseError::DuplicateModifier(
                    modifier.to_string(),
                    trimmed.to_string(),
                ));
            }
            modifiers.push(modifier);
        }

        let key = KeyCode::from_token(key_part[0])
            .ok_or_else(|| ActionParseError::UnknownToken(key_part[0].to_string()))?;

        Ok(Self::KeyCombo(KeyCombo { modifiers, key }))
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("None"),
            Self::KeyCombo(combo) => combo.fmt(f),
            Self::Media(media) => media.fmt(f),
            Self::System(system) => system.fmt(f),
            Self::MouseClick(click) => click.fmt(f),
            Self::TriggerActionsRing => f.write_str("TriggerActionsRing"),
        }
    }
}

impl Serialize for Action {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Action {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse::<Action>().map_err(de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_reference_actions() {
        let samples = [
            "None",
            "VolumeDown",
            "VolumeUp",
            "VolumeMute",
            "MediaPlayPause",
            "MediaNext",
            "MediaPrev",
            "BrowserBack",
            "BrowserForward",
            "MaximizeWindow",
            "MinimizeWindow",
            "PrevWorkspace",
            "NextWorkspace",
            "SnapLeft",
            "SnapRight",
            "TriggerActionsRing",
            "Ctrl+Shift+Tab",
            "Ctrl+Tab",
            "Ctrl+C",
            "Ctrl+V",
            "Ctrl+Equal",
            "Ctrl+Minus",
            "Ctrl+0",
            "Alt+F4",
            "Meta+Left",
            "PrintScreen",
            "LaunchTerminal",
            "LeftClick",
            "RightClick",
            "MiddleClick",
        ];

        for sample in samples {
            let parsed: Action = sample
                .parse()
                .unwrap_or_else(|e| panic!("failed to parse '{sample}': {e}"));
            assert_eq!(parsed.to_string(), sample);
        }
    }

    #[test]
    fn parses_case_insensitive_combos_and_aliases() {
        let action: Action = "  control + shift + tab  ".parse().unwrap();
        assert_eq!(
            action,
            Action::KeyCombo(KeyCombo {
                modifiers: vec![Modifier::Ctrl, Modifier::Shift],
                key: KeyCode::Tab,
            })
        );
        assert_eq!(action.to_string(), "Ctrl+Shift+Tab");

        for alias in ["super+d", "win+d", "cmd+d", "meta+d"] {
            let parsed: Action = alias.parse().unwrap();
            assert_eq!(parsed.to_string(), "Meta+D");
        }

        assert_eq!("passthrough".parse::<Action>().unwrap(), Action::None);
        assert_eq!(
            "mute".parse::<Action>().unwrap(),
            Action::Media(MediaAction::VolumeMute)
        );
        assert_eq!(
            "playpause".parse::<Action>().unwrap(),
            Action::Media(MediaAction::PlayPause)
        );
        assert_eq!(
            "nexttrack".parse::<Action>().unwrap(),
            Action::Media(MediaAction::NextTrack)
        );
        assert_eq!(
            "prevtrack".parse::<Action>().unwrap(),
            Action::Media(MediaAction::PrevTrack)
        );
        assert_eq!(
            "prtsc".parse::<Action>().unwrap().to_string(),
            "PrintScreen"
        );
        assert_eq!(
            "sysrq".parse::<Action>().unwrap().to_string(),
            "PrintScreen"
        );
        assert_eq!(
            "ctrl+-".parse::<Action>().unwrap().to_string(),
            "Ctrl+Minus"
        );
        assert_eq!(
            "ctrl+=".parse::<Action>().unwrap().to_string(),
            "Ctrl+Equal"
        );
        assert_eq!(
            "ctrl+[".parse::<Action>().unwrap().to_string(),
            "Ctrl+BracketLeft"
        );
        assert_eq!(
            "ctrl+]".parse::<Action>().unwrap().to_string(),
            "Ctrl+BracketRight"
        );
        assert_eq!("return".parse::<Action>().unwrap().to_string(), "Enter");
        assert_eq!("esc".parse::<Action>().unwrap().to_string(), "Escape");
        assert_eq!("del".parse::<Action>().unwrap().to_string(), "Delete");
        assert_eq!("ins".parse::<Action>().unwrap().to_string(), "Insert");
        assert_eq!("pgup".parse::<Action>().unwrap().to_string(), "PageUp");
        assert_eq!("pgdn".parse::<Action>().unwrap().to_string(), "PageDown");
        assert_eq!("arrowup".parse::<Action>().unwrap().to_string(), "Up");
        assert_eq!("arrowdown".parse::<Action>().unwrap().to_string(), "Down");
        assert_eq!("arrowleft".parse::<Action>().unwrap().to_string(), "Left");
        assert_eq!("arrowright".parse::<Action>().unwrap().to_string(), "Right");
    }

    #[test]
    fn parses_all_letters_digits_and_function_keys() {
        for ch in 'a'..='z' {
            let parsed: Action = ch.to_string().parse().unwrap();
            assert_eq!(parsed.to_string(), ch.to_ascii_uppercase().to_string());
        }
        for d in '0'..='9' {
            let parsed: Action = d.to_string().parse().unwrap();
            assert_eq!(parsed.to_string(), d.to_string());
        }
        for n in 1..=12 {
            let token = format!("F{n}");
            let parsed: Action = token.parse().unwrap();
            assert_eq!(parsed.to_string(), token);
        }
    }

    #[test]
    fn serde_json_roundtrips_and_rejects_bad_strings() {
        let action = Action::KeyCombo(KeyCombo {
            modifiers: vec![Modifier::Ctrl, Modifier::Alt],
            key: KeyCode::Delete,
        });
        let json = serde_json::to_string(&action).unwrap();
        assert_eq!(json, "\"Ctrl+Alt+Delete\"");
        let decoded: Action = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, action);

        assert!(serde_json::from_str::<Action>("\"Ctrl+BogusKey\"").is_err());
        assert!(serde_json::from_str::<Action>("\"\"").is_err());
    }

    #[test]
    fn rejects_invalid_actions() {
        assert_eq!("".parse::<Action>(), Err(ActionParseError::Empty));
        assert_eq!("   ".parse::<Action>(), Err(ActionParseError::Empty));
        assert!(matches!(
            "Ctrl+".parse::<Action>(),
            Err(ActionParseError::MissingKey(_))
        ));
        assert!(matches!(
            "+C".parse::<Action>(),
            Err(ActionParseError::MissingKey(_))
        ));
        assert!(matches!(
            "Ctrl+Ctrl+C".parse::<Action>(),
            Err(ActionParseError::DuplicateModifier(_, _))
        ));
        assert!(matches!(
            "Ctrl+Control+C".parse::<Action>(),
            Err(ActionParseError::DuplicateModifier(_, _))
        ));
        assert!(matches!(
            "Ctrl".parse::<Action>(),
            Err(ActionParseError::UnknownToken(_))
        ));
        assert!(matches!(
            "Ctrl+InvalidKey".parse::<Action>(),
            Err(ActionParseError::UnknownToken(_))
        ));
        assert!("F0".parse::<Action>().is_err());
        assert!("F13".parse::<Action>().is_err());
    }
}
