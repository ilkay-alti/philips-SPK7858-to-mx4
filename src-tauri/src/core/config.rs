use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use directories::ProjectDirs;
use notify_debouncer_mini::notify::RecursiveMode;
use notify_debouncer_mini::{new_debouncer, DebounceEventResult, DebouncedEventBatch, Debouncer};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::core::actions::{
    Action, KeyCode, KeyCombo, MediaAction, Modifier, MouseClickAction, SystemAction,
};
use crate::platform::MouseButton;

pub const CONFIG_FILE_NAME: &str = "config.json";
pub const CONFIG_ENV_OVERRIDE: &str = "OPEN_MOUSE_CONFIG";
const HOT_RELOAD_DEBOUNCE_MS: u64 = 250;

fn default_device_filter() -> String {
    "Philips SPK7858".to_string()
}

fn default_gesture_threshold_px() -> u32 {
    40
}

fn default_hold_timeout_ms() -> u64 {
    200
}

fn default_ring_deadzone_px() -> u32 {
    28
}

fn default_wheel_threshold() -> u32 {
    1
}

fn default_wheel_multiplier() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

fn default_haptic_volume() -> f32 {
    0.45
}

fn default_smart_shift_velocity_hz() -> f32 {
    9.0
}

fn default_smart_shift_max_multiplier() -> u32 {
    4
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HapticTheme {
    #[default]
    Taptic,
    Mechanical,
    Digital,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HapticsConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub theme: HapticTheme,
    #[serde(default = "default_haptic_volume")]
    pub volume: f32,
    #[serde(default = "default_true")]
    pub vertical_wheel_ticks: bool,
    #[serde(default = "default_true")]
    pub horizontal_wheel_ticks: bool,
    #[serde(default = "default_true")]
    pub ring_and_gesture_cues: bool,
    #[serde(default = "default_true")]
    pub visual_osd: bool,
}

impl Default for HapticsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            theme: HapticTheme::Taptic,
            volume: default_haptic_volume(),
            vertical_wheel_ticks: true,
            horizontal_wheel_ticks: true,
            ring_and_gesture_cues: true,
            visual_osd: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmartShiftConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_smart_shift_velocity_hz")]
    pub velocity_threshold_hz: f32,
    #[serde(default = "default_smart_shift_max_multiplier")]
    pub max_multiplier: u32,
    #[serde(default = "default_true")]
    pub inertia_enabled: bool,
}

impl Default for SmartShiftConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            velocity_threshold_hz: default_smart_shift_velocity_hz(),
            max_multiplier: default_smart_shift_max_multiplier(),
            inertia_enabled: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ShiftLayerBindings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wheel_up: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wheel_down: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hwheel_left: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hwheel_right: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_click: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_click: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub middle_click: Option<Action>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Tr,
}

impl Language {
    pub fn toggled(self) -> Self {
        match self {
            Self::En => Self::Tr,
            Self::Tr => Self::En,
        }
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("could not resolve platform configuration directory")]
    PathResolutionFailed,
    #[error("I/O error accessing config at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse config JSON at {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("config validation error: {0}")]
    Validation(String),
    #[error("failed to initialize config file watcher: {0}")]
    Watcher(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HorizontalWheelConfig {
    #[serde(default)]
    pub invert: bool,
    #[serde(default = "default_wheel_threshold")]
    pub threshold: u32,
    #[serde(default = "default_wheel_multiplier")]
    pub multiplier: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Action>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GestureBindings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub down: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Action>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ButtonBinding {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tap: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold_gesture: Option<GestureBindings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shift_layer: Option<ShiftLayerBindings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold_timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileConfig {
    pub name: String,
    pub process_match: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub horizontal_wheel: Option<HorizontalWheelConfig>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub buttons: BTreeMap<MouseButton, ButtonBinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RingItem {
    pub label: String,
    pub icon: String,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub language: Language,
    #[serde(default = "default_true")]
    pub autostart: bool,
    #[serde(default = "default_device_filter")]
    pub device_filter: String,
    #[serde(default = "default_gesture_threshold_px")]
    pub gesture_threshold_px: u32,
    #[serde(default = "default_hold_timeout_ms")]
    pub hold_timeout_ms: u64,
    #[serde(default = "default_ring_deadzone_px")]
    pub ring_deadzone_px: u32,
    #[serde(default)]
    pub haptics: HapticsConfig,
    #[serde(default)]
    pub smart_shift: SmartShiftConfig,
    pub profiles: Vec<ProfileConfig>,
    #[serde(default)]
    pub actions_ring: Vec<RingItem>,
}

impl AppConfig {
    pub fn default_spk7858() -> Self {
        let mut default_buttons = BTreeMap::new();
        default_buttons.insert(
            MouseButton::Middle,
            ButtonBinding {
                tap: Some(Action::MouseClick(MouseClickAction::MiddleClick)),
                hold: Some(Action::TriggerActionsRing),
                hold_gesture: None,
                shift_layer: None,
                hold_timeout_ms: Some(2000),
            },
        );
        default_buttons.insert(
            MouseButton::SideBack,
            ButtonBinding {
                tap: Some(Action::System(SystemAction::BrowserBack)),
                hold: None,
                hold_gesture: Some(GestureBindings {
                    up: Some(Action::System(SystemAction::MaximizeWindow)),
                    down: Some(Action::System(SystemAction::MinimizeWindow)),
                    left: Some(Action::System(SystemAction::PrevWorkspace)),
                    right: Some(Action::System(SystemAction::NextWorkspace)),
                }),
                shift_layer: None,
                hold_timeout_ms: None,
            },
        );
        default_buttons.insert(
            MouseButton::SideForward,
            ButtonBinding {
                tap: Some(Action::System(SystemAction::BrowserForward)),
                hold: None,
                hold_gesture: None,
                shift_layer: Some(ShiftLayerBindings {
                    wheel_up: Some(Action::KeyCombo(KeyCombo {
                        modifiers: vec![Modifier::Ctrl],
                        key: KeyCode::Equal,
                    })),
                    wheel_down: Some(Action::KeyCombo(KeyCombo {
                        modifiers: vec![Modifier::Ctrl],
                        key: KeyCode::Minus,
                    })),
                    hwheel_left: Some(Action::Media(MediaAction::PrevTrack)),
                    hwheel_right: Some(Action::Media(MediaAction::NextTrack)),
                    left_click: None,
                    right_click: None,
                    middle_click: Some(Action::KeyCombo(KeyCombo {
                        modifiers: vec![Modifier::Ctrl],
                        key: KeyCode::Digit('0'),
                    })),
                }),
                hold_timeout_ms: None,
            },
        );

        let default_profile = ProfileConfig {
            name: "Default".to_string(),
            process_match: vec!["*".to_string()],
            horizontal_wheel: Some(HorizontalWheelConfig {
                invert: false,
                threshold: default_wheel_threshold(),
                multiplier: default_wheel_multiplier(),
                left: Some(Action::Media(MediaAction::VolumeDown)),
                right: Some(Action::Media(MediaAction::VolumeUp)),
            }),
            buttons: default_buttons,
        };

        let browser_profile = ProfileConfig {
            name: "Browser".to_string(),
            process_match: vec![
                "chrome.exe".to_string(),
                "firefox".to_string(),
                "brave".to_string(),
                "msedge.exe".to_string(),
            ],
            horizontal_wheel: Some(HorizontalWheelConfig {
                invert: false,
                threshold: default_wheel_threshold(),
                multiplier: default_wheel_multiplier(),
                left: Some(Action::KeyCombo(KeyCombo {
                    modifiers: vec![Modifier::Ctrl, Modifier::Shift],
                    key: KeyCode::Tab,
                })),
                right: Some(Action::KeyCombo(KeyCombo {
                    modifiers: vec![Modifier::Ctrl],
                    key: KeyCode::Tab,
                })),
            }),
            buttons: BTreeMap::new(),
        };

        let actions_ring = vec![
            RingItem {
                label: "Copy".to_string(),
                icon: "copy".to_string(),
                action: Action::KeyCombo(KeyCombo {
                    modifiers: vec![Modifier::Ctrl],
                    key: KeyCode::Char('C'),
                }),
            },
            RingItem {
                label: "Paste".to_string(),
                icon: "clipboard".to_string(),
                action: Action::KeyCombo(KeyCombo {
                    modifiers: vec![Modifier::Ctrl],
                    key: KeyCode::Char('V'),
                }),
            },
            RingItem {
                label: "Screenshot".to_string(),
                icon: "camera".to_string(),
                action: Action::KeyCombo(KeyCombo {
                    modifiers: vec![],
                    key: KeyCode::PrintScreen,
                }),
            },
            RingItem {
                label: "Terminal".to_string(),
                icon: "terminal".to_string(),
                action: Action::System(SystemAction::LaunchTerminal),
            },
        ];

        Self {
            language: Language::default(),
            autostart: true,
            device_filter: default_device_filter(),
            gesture_threshold_px: default_gesture_threshold_px(),
            hold_timeout_ms: default_hold_timeout_ms(),
            ring_deadzone_px: default_ring_deadzone_px(),
            haptics: HapticsConfig::default(),
            smart_shift: SmartShiftConfig::default(),
            profiles: vec![default_profile, browser_profile],
            actions_ring,
        }
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.device_filter.trim().is_empty() {
            return Err(ConfigError::Validation(
                "device_filter cannot be empty".to_string(),
            ));
        }

        if !(10..=500).contains(&self.gesture_threshold_px) {
            return Err(ConfigError::Validation(format!(
                "gesture_threshold_px must be within 10..=500 (got {})",
                self.gesture_threshold_px
            )));
        }

        if !(50..=5000).contains(&self.hold_timeout_ms) {
            return Err(ConfigError::Validation(format!(
                "hold_timeout_ms must be within 50..=5000 (got {})",
                self.hold_timeout_ms
            )));
        }

        if !(8..=150).contains(&self.ring_deadzone_px) {
            return Err(ConfigError::Validation(format!(
                "ring_deadzone_px must be within 8..=150 (got {})",
                self.ring_deadzone_px
            )));
        }

        if !self.haptics.volume.is_finite() || !(0.0..=1.0).contains(&self.haptics.volume) {
            return Err(ConfigError::Validation(format!(
                "haptics.volume must be within 0.0..=1.0 (got {})",
                self.haptics.volume
            )));
        }

        if !self.smart_shift.velocity_threshold_hz.is_finite()
            || !(3.0..=40.0).contains(&self.smart_shift.velocity_threshold_hz)
        {
            return Err(ConfigError::Validation(format!(
                "smart_shift.velocity_threshold_hz must be within 3.0..=40.0 (got {})",
                self.smart_shift.velocity_threshold_hz
            )));
        }

        if !(1..=12).contains(&self.smart_shift.max_multiplier) {
            return Err(ConfigError::Validation(format!(
                "smart_shift.max_multiplier must be within 1..=12 (got {})",
                self.smart_shift.max_multiplier
            )));
        }

        if self.profiles.is_empty() {
            return Err(ConfigError::Validation(
                "at least one profile is required".to_string(),
            ));
        }

        let mut seen_names = HashSet::with_capacity(self.profiles.len());
        let mut ring_referenced = false;

        for profile in &self.profiles {
            let trimmed_name = profile.name.trim();
            if trimmed_name.is_empty() {
                return Err(ConfigError::Validation(
                    "profile name cannot be empty".to_string(),
                ));
            }
            if !seen_names.insert(trimmed_name.to_ascii_lowercase()) {
                return Err(ConfigError::Validation(format!(
                    "duplicate profile name '{}'",
                    profile.name
                )));
            }
            if profile.process_match.is_empty()
                || profile.process_match.iter().any(|p| p.trim().is_empty())
            {
                return Err(ConfigError::Validation(format!(
                    "profile '{}' must define at least one non-empty process_match entry",
                    profile.name
                )));
            }

            if let Some(wheel) = &profile.horizontal_wheel {
                if wheel.threshold == 0 {
                    return Err(ConfigError::Validation(format!(
                        "profile '{}' horizontal_wheel.threshold must be >= 1",
                        profile.name
                    )));
                }
                if !wheel.multiplier.is_finite() || !(0.1..=10.0).contains(&wheel.multiplier) {
                    return Err(ConfigError::Validation(format!(
                        "profile '{}' horizontal_wheel.multiplier must be within 0.1..=10.0",
                        profile.name
                    )));
                }
            }

            for (button, binding) in &profile.buttons {
                let hold_modes = u8::from(binding.hold.is_some())
                    + u8::from(binding.hold_gesture.is_some())
                    + u8::from(binding.shift_layer.is_some());
                if hold_modes > 1 {
                    return Err(ConfigError::Validation(format!(
                        "profile '{}' button '{button:?}' can define at most one of 'hold', 'hold_gesture', or 'shift_layer'",
                        profile.name
                    )));
                }
                if let Some(ms) = binding.hold_timeout_ms {
                    if !(50..=5000).contains(&ms) {
                        return Err(ConfigError::Validation(format!(
                            "profile '{}' button '{button:?}' hold_timeout_ms must be within 50..=5000 (got {ms})",
                            profile.name
                        )));
                    }
                }
                if matches!(binding.hold, Some(Action::TriggerActionsRing))
                    || matches!(binding.tap, Some(Action::TriggerActionsRing))
                {
                    ring_referenced = true;
                }
            }
        }

        if ring_referenced || !self.actions_ring.is_empty() {
            if !(4..=8).contains(&self.actions_ring.len()) {
                return Err(ConfigError::Validation(format!(
                    "actions_ring must contain between 4 and 8 items (got {})",
                    self.actions_ring.len()
                )));
            }
            for item in &self.actions_ring {
                if item.label.trim().is_empty() {
                    return Err(ConfigError::Validation(
                        "actions_ring item label cannot be empty".to_string(),
                    ));
                }
            }
        }

        Ok(())
    }
}

pub struct ConfigWatcherHandle {
    _debouncer: Debouncer<notify_debouncer_mini::notify::RecommendedWatcher>,
}

pub struct ConfigManager {
    path: PathBuf,
    current: Arc<RwLock<AppConfig>>,
}

impl ConfigManager {
    pub fn resolve_config_path() -> Result<PathBuf, ConfigError> {
        if let Some(override_path) = std::env::var_os(CONFIG_ENV_OVERRIDE) {
            if !override_path.is_empty() {
                return Ok(PathBuf::from(override_path));
            }
        }

        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(exe_dir) = exe_path.parent() {
                let portable = exe_dir.join(CONFIG_FILE_NAME);
                if portable.exists() {
                    return Ok(portable);
                }
            }
        }

        let dirs = ProjectDirs::from("dev", "openmouse", "philips-spk7858-open-mouse")
            .ok_or(ConfigError::PathResolutionFailed)?;
        Ok(dirs.config_dir().join(CONFIG_FILE_NAME))
    }

    pub fn load_default_location() -> Result<Self, ConfigError> {
        let path = Self::resolve_config_path()?;
        Self::load_or_create(path)
    }

    pub fn load_or_create(path: PathBuf) -> Result<Self, ConfigError> {
        if !path.exists() {
            let default_cfg = AppConfig::default_spk7858();
            default_cfg.validate()?;
            write_config_atomic(&path, &default_cfg)?;
            return Ok(Self {
                path,
                current: Arc::new(RwLock::new(default_cfg)),
            });
        }

        let loaded = read_and_validate(&path)?;
        Ok(Self {
            path,
            current: Arc::new(RwLock::new(loaded)),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn current(&self) -> AppConfig {
        self.current.read().expect("config RwLock poisoned").clone()
    }

    pub fn reload(&self) -> Result<AppConfig, ConfigError> {
        let reloaded = read_and_validate(&self.path)?;
        let mut guard = self.current.write().expect("config RwLock poisoned");
        *guard = reloaded.clone();
        Ok(reloaded)
    }

    pub fn save(&self, config: &AppConfig) -> Result<(), ConfigError> {
        config.validate()?;
        write_config_atomic(&self.path, config)?;
        let mut guard = self.current.write().expect("config RwLock poisoned");
        *guard = config.clone();
        Ok(())
    }

    pub fn start_watcher<F>(&self, on_reload: F) -> Result<ConfigWatcherHandle, ConfigError>
    where
        F: Fn(AppConfig) + Send + Sync + 'static,
    {
        let watch_dir = self
            .path
            .parent()
            .ok_or_else(|| ConfigError::Watcher("config path has no parent directory".into()))?
            .to_path_buf();

        let target_file_name = self
            .path
            .file_name()
            .ok_or_else(|| ConfigError::Watcher("config path has no file name".into()))?
            .to_os_string();

        let path_clone = self.path.clone();
        let current_arc = Arc::clone(&self.current);

        let mut debouncer = new_debouncer(
            Duration::from_millis(HOT_RELOAD_DEBOUNCE_MS),
            move |res: DebounceEventResult| match res {
                Ok(batch) => {
                    let should_reload = match batch {
                        DebouncedEventBatch::Events(events) => events
                            .iter()
                            .any(|ev| ev.path.file_name() == Some(target_file_name.as_os_str())),
                        DebouncedEventBatch::Rescan => true,
                        _ => false,
                    };
                    if !should_reload {
                        return;
                    }

                    match read_and_validate(&path_clone) {
                        Ok(updated) => {
                            if let Ok(mut guard) = current_arc.write() {
                                *guard = updated.clone();
                            }
                            tracing::info!(
                                path = %path_clone.display(),
                                "hot-reloaded config.json"
                            );
                            on_reload(updated);
                        }
                        Err(err) => {
                            tracing::error!(
                                %err,
                                path = %path_clone.display(),
                                "ignored invalid config.json edit; keeping previous config"
                            );
                        }
                    }
                }
                Err(err) => {
                    tracing::warn!(%err, "config file watcher reported error");
                }
            },
        )
        .map_err(|e| ConfigError::Watcher(e.to_string()))?;

        debouncer
            .watcher()
            .watch(&watch_dir, RecursiveMode::NonRecursive)
            .map_err(|e| ConfigError::Watcher(e.to_string()))?;

        Ok(ConfigWatcherHandle {
            _debouncer: debouncer,
        })
    }
}

fn read_and_validate(path: &Path) -> Result<AppConfig, ConfigError> {
    let raw = fs::read_to_string(path).map_err(|source| ConfigError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let parsed: AppConfig = serde_json::from_str(&raw).map_err(|source| ConfigError::Parse {
        path: path.to_path_buf(),
        source,
    })?;
    parsed.validate()?;
    Ok(parsed)
}

fn write_config_atomic(path: &Path, config: &AppConfig) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| ConfigError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }

    let serialized = serde_json::to_string_pretty(config).map_err(|source| ConfigError::Parse {
        path: path.to_path_buf(),
        source,
    })?;

    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, serialized).map_err(|source| ConfigError::Io {
        path: tmp_path.clone(),
        source,
    })?;
    fs::rename(&tmp_path, path).map_err(|source| ConfigError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "open-mouse-test-{label}-{}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn parses_exact_reference_schema_verbatim() {
        let reference_json = r#"{
          "device_filter": "Philips SPK7858",
          "gesture_threshold_px": 40,
          "profiles": [
            {
              "name": "Default",
              "process_match": ["*"],
              "horizontal_wheel": {
                "invert": false,
                "left": "VolumeDown",
                "right": "VolumeUp"
              },
              "buttons": {
                "side_back": {
                  "tap": "BrowserBack",
                  "hold_gesture": {
                    "up": "MaximizeWindow",
                    "down": "MinimizeWindow",
                    "left": "PrevWorkspace",
                    "right": "NextWorkspace"
                  }
                },
                "side_forward": {
                  "hold": "TriggerActionsRing"
                }
              }
            },
            {
              "name": "Browser",
              "process_match": ["chrome.exe", "firefox", "brave", "msedge.exe"],
              "horizontal_wheel": {
                "invert": false,
                "left": "Ctrl+Shift+Tab",
                "right": "Ctrl+Tab"
              }
            }
          ],
          "actions_ring": [
            { "label": "Copy", "icon": "copy", "action": "Ctrl+C" },
            { "label": "Paste", "icon": "clipboard", "action": "Ctrl+V" },
            { "label": "Screenshot", "icon": "camera", "action": "PrintScreen" },
            { "label": "Terminal", "icon": "terminal", "action": "LaunchTerminal" }
          ]
        }"#;

        let cfg: AppConfig = serde_json::from_str(reference_json).unwrap();
        cfg.validate().unwrap();
        assert_eq!(cfg.device_filter, "Philips SPK7858");
        assert_eq!(cfg.gesture_threshold_px, 40);
        assert_eq!(cfg.profiles.len(), 2);
        assert_eq!(cfg.actions_ring.len(), 4);
        assert_eq!(
            cfg.profiles[0].horizontal_wheel.as_ref().unwrap().threshold,
            1
        );
        assert!(cfg.profiles[1].buttons.is_empty());
        assert_eq!(cfg.language, Language::En);
    }

    #[test]
    fn roundtrips_turkish_language_setting() {
        let mut cfg = AppConfig::default_spk7858();
        cfg.language = Language::Tr;
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains("\"language\":\"tr\""));
        let decoded: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.language, Language::Tr);
    }

    #[test]
    fn creates_default_config_and_keeps_last_good_on_bad_reload() {
        let tmp = TempDirGuard::new("lifecycle");
        let cfg_path = tmp.path().join("config.json");

        let manager = ConfigManager::load_or_create(cfg_path.clone()).unwrap();
        assert!(cfg_path.exists());
        assert_eq!(manager.current().device_filter, "Philips SPK7858");

        fs::write(&cfg_path, "{ malformed json").unwrap();
        assert!(manager.reload().is_err());
        assert_eq!(manager.current().device_filter, "Philips SPK7858");
    }

    #[test]
    fn rejects_conflicting_hold_and_invalid_ring_size() {
        let mut cfg = AppConfig::default_spk7858();
        let side_back = cfg.profiles[0]
            .buttons
            .get_mut(&MouseButton::SideBack)
            .unwrap();
        side_back.hold = Some(Action::TriggerActionsRing);
        assert!(matches!(cfg.validate(), Err(ConfigError::Validation(_))));

        let mut cfg_shift_conflict = AppConfig::default_spk7858();
        let side_fwd = cfg_shift_conflict.profiles[0]
            .buttons
            .get_mut(&MouseButton::SideForward)
            .unwrap();
        side_fwd.hold = Some(Action::TriggerActionsRing);
        assert!(matches!(
            cfg_shift_conflict.validate(),
            Err(ConfigError::Validation(_))
        ));

        let mut cfg_small_ring = AppConfig::default_spk7858();
        cfg_small_ring.actions_ring.truncate(2);
        assert!(matches!(
            cfg_small_ring.validate(),
            Err(ConfigError::Validation(_))
        ));

        let mut cfg_large_ring = AppConfig::default_spk7858();
        while cfg_large_ring.actions_ring.len() < 9 {
            cfg_large_ring.actions_ring.push(RingItem {
                label: "Extra".to_string(),
                icon: "bolt".to_string(),
                action: Action::None,
            });
        }
        assert!(matches!(
            cfg_large_ring.validate(),
            Err(ConfigError::Validation(_))
        ));
    }

    #[test]
    fn validates_all_numeric_and_structural_boundaries() {
        let mut c = AppConfig::default_spk7858();
        c.device_filter = "   ".to_string();
        assert!(c.validate().is_err());

        for bad_thresh in [9, 501] {
            let mut c = AppConfig::default_spk7858();
            c.gesture_threshold_px = bad_thresh;
            assert!(c.validate().is_err());
        }
        for good_thresh in [10, 500] {
            let mut c = AppConfig::default_spk7858();
            c.gesture_threshold_px = good_thresh;
            assert!(c.validate().is_ok());
        }

        for bad_hold in [49, 5001] {
            let mut c = AppConfig::default_spk7858();
            c.hold_timeout_ms = bad_hold;
            assert!(c.validate().is_err());
        }
        let mut bad_btn_timeout = AppConfig::default_spk7858();
        bad_btn_timeout.profiles[0]
            .buttons
            .get_mut(&MouseButton::Middle)
            .unwrap()
            .hold_timeout_ms = Some(6000);
        assert!(bad_btn_timeout.validate().is_err());

        for bad_dz in [7, 151] {
            let mut c = AppConfig::default_spk7858();
            c.ring_deadzone_px = bad_dz;
            assert!(c.validate().is_err());
        }

        for bad_vol in [-0.01, 1.01, f32::NAN, f32::INFINITY] {
            let mut c = AppConfig::default_spk7858();
            c.haptics.volume = bad_vol;
            assert!(c.validate().is_err());
        }

        for bad_vel in [2.9, 40.1, f32::NAN] {
            let mut c = AppConfig::default_spk7858();
            c.smart_shift.velocity_threshold_hz = bad_vel;
            assert!(c.validate().is_err());
        }

        for bad_mult in [0, 13] {
            let mut c = AppConfig::default_spk7858();
            c.smart_shift.max_multiplier = bad_mult;
            assert!(c.validate().is_err());
        }

        let mut empty_profiles = AppConfig::default_spk7858();
        empty_profiles.profiles.clear();
        assert!(empty_profiles.validate().is_err());

        let mut dup_profiles = AppConfig::default_spk7858();
        let dup = dup_profiles.profiles[0].clone();
        dup_profiles.profiles.push(dup);
        assert!(dup_profiles.validate().is_err());

        let mut empty_match = AppConfig::default_spk7858();
        empty_match.profiles[0].process_match.clear();
        assert!(empty_match.validate().is_err());

        let mut bad_wheel = AppConfig::default_spk7858();
        bad_wheel.profiles[0]
            .horizontal_wheel
            .as_mut()
            .unwrap()
            .threshold = 0;
        assert!(bad_wheel.validate().is_err());

        let mut bad_wheel_mult = AppConfig::default_spk7858();
        bad_wheel_mult.profiles[0]
            .horizontal_wheel
            .as_mut()
            .unwrap()
            .multiplier = 0.05;
        assert!(bad_wheel_mult.validate().is_err());

        let mut empty_slice_label = AppConfig::default_spk7858();
        empty_slice_label.actions_ring[0].label = "  ".to_string();
        assert!(empty_slice_label.validate().is_err());
    }

    #[test]
    fn save_persists_atomically_and_hot_reload_watcher_detects_edits() {
        let tmp = TempDirGuard::new("watcher");
        let cfg_path = tmp.path().join("config.json");
        let manager = ConfigManager::load_or_create(cfg_path.clone()).unwrap();

        let (tx, rx) = crossbeam_channel::bounded::<AppConfig>(4);
        let _watcher = manager
            .start_watcher(move |updated| {
                let _ = tx.try_send(updated);
            })
            .unwrap();

        // Save a valid update and verify disk + watcher notification.
        let mut modified = manager.current();
        modified.gesture_threshold_px = 75;
        modified.language = Language::Tr;
        modified.haptics.theme = HapticTheme::Mechanical;
        manager.save(&modified).unwrap();

        let reloaded = rx
            .recv_timeout(Duration::from_secs(3))
            .expect("watcher should deliver reloaded config");
        assert_eq!(reloaded.gesture_threshold_px, 75);
        assert_eq!(reloaded.language, Language::Tr);
        assert_eq!(reloaded.haptics.theme, HapticTheme::Mechanical);

        // Write invalid JSON directly -> watcher ignores it and keeps previous valid state.
        fs::write(&cfg_path, "{ broken").unwrap();
        std::thread::sleep(Duration::from_millis(450));
        assert_eq!(manager.current().gesture_threshold_px, 75);
    }

    #[test]
    fn language_toggle_switches_both_directions() {
        assert_eq!(Language::En.toggled(), Language::Tr);
        assert_eq!(Language::Tr.toggled(), Language::En);
    }

    #[test]
    fn autostart_defaults_true_for_legacy_configs_and_roundtrips_false() {
        let default_cfg = AppConfig::default_spk7858();
        assert!(default_cfg.autostart);

        let mut disabled = default_cfg;
        disabled.autostart = false;
        let json = serde_json::to_string(&disabled).unwrap();
        let parsed: AppConfig = serde_json::from_str(&json).unwrap();
        assert!(!parsed.autostart);
    }
}
