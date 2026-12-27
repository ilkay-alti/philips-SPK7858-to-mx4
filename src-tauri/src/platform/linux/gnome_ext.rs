use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

use crate::core::profile::ActiveWindowInfo;
use crate::platform::PlatformError;

pub const EXTENSION_UUID: &str = "openmouse-integration@openmouse.dev";
const DBUS_DEST: &str = "dev.openmouse.GnomeIntegration";
const DBUS_PATH: &str = "/dev/openmouse/GnomeIntegration";
const DBUS_IFACE: &str = "dev.openmouse.GnomeIntegration";

const METADATA_JSON: &str = include_str!(
    "../../../../packaging/gnome-extension/openmouse-integration@openmouse.dev/metadata.json"
);
const EXTENSION_JS: &str = include_str!(
    "../../../../packaging/gnome-extension/openmouse-integration@openmouse.dev/extension.js"
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GnomeIntegrationStatus {
    pub installed: bool,
    pub enabled: bool,
    pub active: bool,
    pub extension_dir: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GnomePointerWorkArea {
    pub cursor_x: i32,
    pub cursor_y: i32,
    pub work_x: i32,
    pub work_y: i32,
    pub work_width: u32,
    pub work_height: u32,
}

fn default_extensions_root() -> Result<PathBuf, PlatformError> {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(xdg).join("gnome-shell").join("extensions"));
    }
    let home = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .ok_or_else(|| PlatformError::Backend("HOME environment variable not set".into()))?;
    Ok(PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("gnome-shell")
        .join("extensions"))
}

pub fn extension_dir() -> Result<PathBuf, PlatformError> {
    Ok(default_extensions_root()?.join(EXTENSION_UUID))
}

fn install_files_into(ext_dir: &Path) -> Result<(), PlatformError> {
    fs::create_dir_all(ext_dir)?;
    fs::write(ext_dir.join("metadata.json"), METADATA_JSON)?;
    fs::write(ext_dir.join("extension.js"), EXTENSION_JS)?;
    Ok(())
}

/// Updates already-installed companion extension files on disk when upgrading the app binary.
pub fn sync_installed_files() {
    let Ok(dir) = extension_dir() else {
        return;
    };
    if !dir.is_dir() {
        return;
    }
    let meta_path = dir.join("metadata.json");
    let js_path = dir.join("extension.js");
    if fs::read_to_string(&meta_path).ok().as_deref() != Some(METADATA_JSON) {
        let _ = fs::write(&meta_path, METADATA_JSON);
    }
    if fs::read_to_string(&js_path).ok().as_deref() != Some(EXTENSION_JS) {
        let _ = fs::write(&js_path, EXTENSION_JS);
    }
}

/// Pushes the live 3-state LED indicator status to the companion GNOME Shell extension (non-blocking).
pub fn set_panel_status(state: &str, tooltip: &str, exec_path: &str) {
    let state = state.to_string();
    let tooltip = tooltip.to_string();
    let exec_path = exec_path.to_string();
    std::thread::spawn(move || {
        let _ = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                DBUS_DEST,
                "--object-path",
                DBUS_PATH,
                "--method",
                &format!("{DBUS_IFACE}.SetStatus"),
                "--timeout",
                "1",
                &state,
                &tooltip,
                &exec_path,
            ])
            .output();
    });
}

/// Hides the native GNOME Shell LED indicator cleanly on daemon exit.
pub fn clear_panel_status() {
    let _ = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            DBUS_DEST,
            "--object-path",
            DBUS_PATH,
            "--method",
            &format!("{DBUS_IFACE}.ClearStatus"),
            "--timeout",
            "1",
        ])
        .output();
}

/// Checks if the companion GNOME Shell extension is actively answering on session D-Bus.
pub fn is_active() -> bool {
    Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            DBUS_DEST,
            "--object-path",
            DBUS_PATH,
            "--method",
            &format!("{DBUS_IFACE}.Ping"),
            "--timeout",
            "1",
        ])
        .output()
        .ok()
        .is_some_and(|out| out.status.success())
}

fn is_enabled_via_cli() -> bool {
    if let Ok(out) = Command::new("gnome-extensions")
        .args(["list", "--enabled"])
        .output()
    {
        if out.status.success()
            && String::from_utf8_lossy(&out.stdout)
                .lines()
                .any(|line| line.trim() == EXTENSION_UUID)
        {
            return true;
        }
    }
    if let Ok(out) = Command::new("gsettings")
        .args(["get", "org.gnome.shell", "enabled-extensions"])
        .output()
    {
        if out.status.success() {
            return String::from_utf8_lossy(&out.stdout).contains(EXTENSION_UUID);
        }
    }
    false
}

/// Appends `uuid` to a GVariant `gsettings` string array (e.g. `@as []` or `['foo']`),
/// preserving existing entries and avoiding duplicates.
pub fn append_gsettings_extension(current: &str, uuid: &str) -> String {
    let trimmed = current.trim();
    let mut items: Vec<String> = Vec::new();
    if let Some(inner) = trimmed
        .strip_prefix("@as ")
        .unwrap_or(trimmed)
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
    {
        for token in inner.split(',') {
            let cleaned = token.trim().trim_matches('\'').trim_matches('"');
            if !cleaned.is_empty() && !items.iter().any(|x| x == cleaned) {
                items.push(cleaned.to_string());
            }
        }
    }
    if !items.iter().any(|x| x == uuid) {
        items.push(uuid.to_string());
    }
    let quoted: Vec<String> = items.into_iter().map(|u| format!("'{u}'")).collect();
    format!("[{}]", quoted.join(", "))
}

fn pre_enable_in_gsettings(uuid: &str) {
    let current = Command::new("gsettings")
        .args(["get", "org.gnome.shell", "enabled-extensions"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_else(|| "@as []".to_string());
    let next = append_gsettings_extension(&current, uuid);
    let _ = Command::new("gsettings")
        .args(["set", "org.gnome.shell", "enabled-extensions", &next])
        .output();
}

pub fn status() -> GnomeIntegrationStatus {
    let dir = extension_dir().unwrap_or_default();
    let installed = dir.join("extension.js").is_file() && dir.join("metadata.json").is_file();
    let active = is_active();
    let enabled = active || (installed && is_enabled_via_cli());
    GnomeIntegrationStatus {
        installed,
        enabled,
        active,
        extension_dir: dir.display().to_string(),
    }
}

/// Installs the embedded GNOME Shell extension into `~/.local/share/gnome-shell/extensions/`,
/// enables it via `gnome-extensions enable`, and pre-registers its UUID in `gsettings` so
/// GNOME Wayland automatically activates it on the very next session login.
pub fn install_and_enable() -> Result<GnomeIntegrationStatus, PlatformError> {
    let dir = extension_dir()?;
    install_files_into(&dir)?;

    let _ = Command::new("gnome-extensions")
        .args(["enable", EXTENSION_UUID])
        .output();
    pre_enable_in_gsettings(EXTENSION_UUID);

    Ok(status())
}

/// Queries the exact compositor logical pointer coordinates and active monitor work area
/// across any number of monitors (1, 2, 3, 4+) via `dev.openmouse.GnomeIntegration`.
pub fn query_pointer_and_work_area() -> Option<GnomePointerWorkArea> {
    let out = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            DBUS_DEST,
            "--object-path",
            DBUS_PATH,
            "--method",
            &format!("{DBUS_IFACE}.GetPointerAndWorkArea"),
            "--timeout",
            "1",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_pointer_work_area_output(&String::from_utf8_lossy(&out.stdout))
}

/// Places the named overlay window (`"Actions Ring"`) at exact logical compositor coordinates `(x, y)`.
pub fn place_window(title: &str, x: i32, y: i32) -> bool {
    Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            DBUS_DEST,
            "--object-path",
            DBUS_PATH,
            "--method",
            &format!("{DBUS_IFACE}.PlaceWindow"),
            "--timeout",
            "1",
            title,
            &x.to_string(),
            &y.to_string(),
        ])
        .output()
        .ok()
        .is_some_and(|out| out.status.success())
}

/// Queries the currently focused window's WM class and title for automatic per-app profiles.
pub fn query_focused_window() -> Option<ActiveWindowInfo> {
    let out = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            DBUS_DEST,
            "--object-path",
            DBUS_PATH,
            "--method",
            &format!("{DBUS_IFACE}.GetFocusedWindow"),
            "--timeout",
            "1",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_focused_window_output(&String::from_utf8_lossy(&out.stdout))
}

/// Parses `gdbus` tuple `(1065, 655, 0, 32, 1920, 1048)`.
pub fn parse_pointer_work_area_output(raw: &str) -> Option<GnomePointerWorkArea> {
    let trimmed = raw.trim().trim_start_matches('(').trim_end_matches(')');
    let nums: Vec<i32> = trimmed
        .split(',')
        .map(|part| part.trim().trim_start_matches("int32 ").parse::<i32>().ok())
        .collect::<Option<Vec<_>>>()?;
    if nums.len() != 6 || nums[4] <= 0 || nums[5] <= 0 {
        return None;
    }
    Some(GnomePointerWorkArea {
        cursor_x: nums[0],
        cursor_y: nums[1],
        work_x: nums[2],
        work_y: nums[3],
        work_width: nums[4] as u32,
        work_height: nums[5] as u32,
    })
}

/// Parses `gdbus` tuple `('firefox', 'GitHub - Mozilla Firefox')`.
pub fn parse_focused_window_output(raw: &str) -> Option<ActiveWindowInfo> {
    let trimmed = raw.trim();
    let inner = trimmed.strip_prefix('(')?.strip_suffix(')')?;
    let mut parts = Vec::with_capacity(2);
    let mut cur = String::new();
    let mut in_quote = false;
    let mut escaped = false;
    for ch in inner.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quote {
            escaped = true;
            continue;
        }
        if ch == '\'' {
            if in_quote {
                parts.push(std::mem::take(&mut cur));
                in_quote = false;
            } else {
                in_quote = true;
            }
            continue;
        }
        if in_quote {
            cur.push(ch);
        }
    }
    let wm_class = parts.first()?.trim().to_string();
    if wm_class.is_empty() {
        return None;
    }
    let title = parts
        .get(1)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Some(ActiveWindowInfo {
        process_name: wm_class.clone(),
        app_id: Some(wm_class),
        title,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gnome_pointer_work_area_including_negative_monitor_offsets() {
        let parsed =
            parse_pointer_work_area_output("(-920, 420, -1920, 32, 1920, 1048)\n").unwrap();
        assert_eq!(
            parsed,
            GnomePointerWorkArea {
                cursor_x: -920,
                cursor_y: 420,
                work_x: -1920,
                work_y: 32,
                work_width: 1920,
                work_height: 1048,
            }
        );

        let typed = parse_pointer_work_area_output(
            "(int32 2400, int32 400, int32 1920, int32 0, int32 1440, int32 900)",
        )
        .unwrap();
        assert_eq!(typed.cursor_x, 2400);
        assert_eq!(typed.work_x, 1920);
        assert_eq!(typed.work_width, 1440);

        assert!(parse_pointer_work_area_output("(0, 0, 0, 0, 0, 0)").is_none());
        assert!(parse_pointer_work_area_output("invalid").is_none());
    }

    #[test]
    fn parses_gnome_focused_window_tuple_and_escapes() {
        let win =
            parse_focused_window_output("('code', 'engine.rs — ilkay\\'s workspace')\n").unwrap();
        assert_eq!(win.process_name, "code");
        assert_eq!(win.app_id.as_deref(), Some("code"));
        assert_eq!(win.title.as_deref(), Some("engine.rs — ilkay's workspace"));

        assert!(parse_focused_window_output("('', '')").is_none());
    }

    #[test]
    fn appends_uuid_into_gsettings_extension_array_without_duplicates() {
        assert_eq!(
            append_gsettings_extension("@as []\n", EXTENSION_UUID),
            "['openmouse-integration@openmouse.dev']"
        );
        assert_eq!(
            append_gsettings_extension(
                "['appindicatorsupport@rgcjonas.gmail.com']\n",
                EXTENSION_UUID
            ),
            "['appindicatorsupport@rgcjonas.gmail.com', 'openmouse-integration@openmouse.dev']"
        );
        assert_eq!(
            append_gsettings_extension("['openmouse-integration@openmouse.dev']", EXTENSION_UUID),
            "['openmouse-integration@openmouse.dev']"
        );
    }

    #[test]
    fn embeds_valid_gnome_extension_files_and_installs_cleanly() {
        let meta: serde_json::Value = serde_json::from_str(METADATA_JSON).unwrap();
        assert_eq!(meta["uuid"].as_str(), Some(EXTENSION_UUID));
        assert!(EXTENSION_JS.contains("GetPointerAndWorkArea"));
        assert!(EXTENSION_JS.contains("PlaceWindow"));
        assert!(EXTENSION_JS.contains("GetFocusedWindow"));
        assert!(EXTENSION_JS.contains("SetStatus"));
        assert!(EXTENSION_JS.contains("ClearStatus"));
        assert!(EXTENSION_JS.contains("StatusNotifierWatcher"));
        assert!(EXTENSION_JS.contains("PanelMenu"));
        assert!(EXTENSION_JS.contains("input-mouse-symbolic"));

        let tmp = std::env::temp_dir().join(format!(
            "openmouse-gnome-ext-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        install_files_into(&tmp).unwrap();
        assert!(tmp.join("metadata.json").is_file());
        assert!(tmp.join("extension.js").is_file());
        let _ = fs::remove_dir_all(&tmp);
    }
}
