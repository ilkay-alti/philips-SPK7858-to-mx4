use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::core::config::{AppConfig, ButtonBinding, HorizontalWheelConfig, ProfileConfig};
use crate::platform::MouseButton;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ActiveWindowInfo {
    pub process_name: String,
    pub app_id: Option<String>,
    pub title: Option<String>,
}

/// Effective profile merged with the `"*"` fallback profile so app-specific profiles
/// (e.g. `Browser`) only need to specify the overrides they care about.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedProfile {
    pub name: String,
    pub horizontal_wheel: Option<HorizontalWheelConfig>,
    pub buttons: BTreeMap<MouseButton, ButtonBinding>,
}

#[derive(Debug, Default)]
pub struct ProfileMatcher;

impl ProfileMatcher {
    pub fn fallback_profile<'a>(&self, config: &'a AppConfig) -> Option<&'a ProfileConfig> {
        config
            .profiles
            .iter()
            .find(|p| p.process_match.iter().any(|m| m.trim() == "*"))
            .or_else(|| config.profiles.first())
    }

    pub fn resolve(
        &self,
        config: &AppConfig,
        window: Option<&ActiveWindowInfo>,
    ) -> ResolvedProfile {
        let fallback = self.fallback_profile(config);

        let specific = window.and_then(|win| {
            config.profiles.iter().find(|profile| {
                profile
                    .process_match
                    .iter()
                    .filter(|pat| pat.trim() != "*")
                    .any(|pat| matches_window(pat, win))
            })
        });

        match (specific, fallback) {
            (Some(spec), Some(base)) if spec.name != base.name => {
                let mut buttons = base.buttons.clone();
                for (btn, binding) in &spec.buttons {
                    buttons.insert(*btn, binding.clone());
                }
                let horizontal_wheel = spec
                    .horizontal_wheel
                    .clone()
                    .or_else(|| base.horizontal_wheel.clone());
                ResolvedProfile {
                    name: spec.name.clone(),
                    horizontal_wheel,
                    buttons,
                }
            }
            (Some(spec), _) => ResolvedProfile {
                name: spec.name.clone(),
                horizontal_wheel: spec.horizontal_wheel.clone(),
                buttons: spec.buttons.clone(),
            },
            (None, Some(base)) => ResolvedProfile {
                name: base.name.clone(),
                horizontal_wheel: base.horizontal_wheel.clone(),
                buttons: base.buttons.clone(),
            },
            (None, None) => ResolvedProfile {
                name: "Default".to_string(),
                horizontal_wheel: None,
                buttons: BTreeMap::new(),
            },
        }
    }
}

fn normalize_identifier(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    let stripped = trimmed
        .strip_suffix(".exe")
        .or_else(|| trimmed.strip_suffix(".desktop"))
        .unwrap_or(&trimmed);
    stripped.to_string()
}

fn matches_pattern(pattern_norm: &str, candidate_norm: &str) -> bool {
    if pattern_norm.is_empty() || candidate_norm.is_empty() {
        return false;
    }
    if let Some(prefix) = pattern_norm.strip_suffix('*') {
        return candidate_norm.starts_with(prefix);
    }
    candidate_norm == pattern_norm
}

fn matches_window(pattern: &str, window: &ActiveWindowInfo) -> bool {
    let pat_norm = normalize_identifier(pattern);
    if pat_norm.is_empty() || pat_norm == "*" {
        return false;
    }

    let proc_norm = normalize_identifier(&window.process_name);
    if matches_pattern(&pat_norm, &proc_norm) {
        return true;
    }

    if let Some(app_id) = &window.app_id {
        let app_norm = normalize_identifier(app_id);
        if matches_pattern(&pat_norm, &app_norm) {
            return true;
        }
        // Handle reverse-DNS Wayland/Flatpak app IDs such as `org.mozilla.firefox` or `com.google.Chrome`.
        if let Some(last_segment) = app_norm.rsplit('.').next() {
            if matches_pattern(&pat_norm, last_segment) {
                return true;
            }
        }
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::actions::{Action, KeyCode, KeyCombo, MediaAction, Modifier};

    #[test]
    fn matches_browser_across_windows_linux_and_wayland_app_ids() {
        let config = AppConfig::default_spk7858();
        let matcher = ProfileMatcher;

        let gnome_firefox = ActiveWindowInfo {
            process_name: "firefox-bin".to_string(),
            app_id: Some("org.mozilla.firefox".to_string()),
            title: Some("Mozilla Firefox".to_string()),
        };
        let resolved = matcher.resolve(&config, Some(&gnome_firefox));
        assert_eq!(resolved.name, "Browser");
        // Overrides horizontal wheel...
        assert_eq!(
            resolved.horizontal_wheel.as_ref().unwrap().right,
            Some(Action::KeyCombo(KeyCombo {
                modifiers: vec![Modifier::Ctrl],
                key: KeyCode::Tab,
            }))
        );
        // ...and inherits Default's side buttons.
        assert!(resolved.buttons.contains_key(&MouseButton::SideBack));
        assert!(resolved.buttons.contains_key(&MouseButton::SideForward));

        let win_chrome = ActiveWindowInfo {
            process_name: "chrome.exe".to_string(),
            app_id: None,
            title: None,
        };
        assert_eq!(matcher.resolve(&config, Some(&win_chrome)).name, "Browser");

        let linux_chrome = ActiveWindowInfo {
            process_name: "chrome".to_string(),
            app_id: Some("google-chrome".to_string()),
            title: None,
        };
        assert_eq!(
            matcher.resolve(&config, Some(&linux_chrome)).name,
            "Browser"
        );
    }

    #[test]
    fn falls_back_to_default_when_no_profile_matches() {
        let config = AppConfig::default_spk7858();
        let matcher = ProfileMatcher;

        let unknown = ActiveWindowInfo {
            process_name: "blender".to_string(),
            app_id: Some("org.blender.Blender".to_string()),
            title: None,
        };
        let resolved = matcher.resolve(&config, Some(&unknown));
        assert_eq!(resolved.name, "Default");
        assert_eq!(
            resolved.horizontal_wheel.as_ref().unwrap().right,
            Some(Action::Media(MediaAction::VolumeUp))
        );
    }

    #[test]
    fn profile_specific_button_overrides_default_binding() {
        let mut config = AppConfig::default_spk7858();
        config.profiles[1].buttons.insert(
            MouseButton::SideForward,
            ButtonBinding {
                tap: Some(Action::None),
                hold: None,
                hold_gesture: None,
                shift_layer: None,
                hold_timeout_ms: None,
            },
        );

        let matcher = ProfileMatcher;
        let win = ActiveWindowInfo {
            process_name: "firefox".to_string(),
            app_id: None,
            title: None,
        };
        let resolved = matcher.resolve(&config, Some(&win));
        assert_eq!(
            resolved.buttons.get(&MouseButton::SideForward).unwrap().tap,
            Some(Action::None)
        );
        assert!(resolved
            .buttons
            .get(&MouseButton::SideForward)
            .unwrap()
            .hold
            .is_none());
    }

    #[test]
    fn matches_prefix_wildcards_desktop_suffixes_and_inherits_wheel() {
        let mut config = AppConfig::default_spk7858();
        config.profiles.push(ProfileConfig {
            name: "Editors".to_string(),
            process_match: vec!["code*".to_string(), "nvim.desktop".to_string()],
            horizontal_wheel: None,
            buttons: BTreeMap::new(),
        });

        let matcher = ProfileMatcher;
        let vscode = ActiveWindowInfo {
            process_name: "code-oss".to_string(),
            app_id: Some("com.visualstudio.code-oss".to_string()),
            title: None,
        };
        let resolved = matcher.resolve(&config, Some(&vscode));
        assert_eq!(resolved.name, "Editors");
        // Inherits Default horizontal_wheel when profile leaves it None.
        assert_eq!(
            resolved.horizontal_wheel.as_ref().unwrap().right,
            Some(Action::Media(MediaAction::VolumeUp))
        );

        let nvim = ActiveWindowInfo {
            process_name: "nvim".to_string(),
            app_id: Some("nvim.desktop".to_string()),
            title: None,
        };
        assert_eq!(matcher.resolve(&config, Some(&nvim)).name, "Editors");

        // None window resolves to Default.
        assert_eq!(matcher.resolve(&config, None).name, "Default");
    }

    #[test]
    fn specific_profile_wins_even_when_listed_after_wildcard() {
        let config = AppConfig::default_spk7858();
        assert_eq!(config.profiles[0].name, "Default");
        assert_eq!(config.profiles[1].name, "Browser");

        let matcher = ProfileMatcher;
        let edge = ActiveWindowInfo {
            process_name: "MSEDGE.EXE".to_string(),
            app_id: None,
            title: None,
        };
        assert_eq!(matcher.resolve(&config, Some(&edge)).name, "Browser");
    }
}
