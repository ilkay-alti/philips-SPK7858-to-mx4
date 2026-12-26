use std::path::{Path, PathBuf};

use crate::platform::PlatformError;

#[cfg(target_os = "linux")]
const LINUX_AUTOSTART_FILE: &str = "philips-spk7858-open-mouse.desktop";

#[cfg(any(target_os = "windows", test))]
pub const WINDOWS_RUN_VALUE_NAME: &str = "PhilipsSPK7858OpenMouse";

/// Formats the quoted command line used by OS autostart entries (`"<exe>" --background`).
pub fn format_autostart_exec(exe_path: &Path) -> String {
    let raw = exe_path.to_string_lossy();
    let escaped = raw.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\" --background")
}

/// Formats the Windows Registry `Run` value data (`"<exe>" --background`).
#[cfg(any(target_os = "windows", test))]
pub fn format_windows_run_command(exe_path: &Path) -> String {
    let raw = exe_path.to_string_lossy();
    let escaped = raw.replace('"', "");
    format!("\"{escaped}\" --background")
}

/// Resolves the executable path that should be registered for autostart.
/// On Linux AppImage runs, preserves the outer `$APPIMAGE` path rather than the ephemeral FUSE mount.
pub fn resolve_autostart_executable() -> Result<PathBuf, PlatformError> {
    #[cfg(target_os = "linux")]
    if let Some(appimage) = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(appimage));
    }

    std::env::current_exe().map_err(PlatformError::Io)
}

#[cfg(target_os = "linux")]
mod imp {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::{format_autostart_exec, resolve_autostart_executable, LINUX_AUTOSTART_FILE};
    use crate::platform::PlatformError;

    pub(super) fn desktop_entry_path_in(config_home: &Path) -> PathBuf {
        config_home.join("autostart").join(LINUX_AUTOSTART_FILE)
    }

    fn system_desktop_entry_path() -> PathBuf {
        PathBuf::from("/etc/xdg/autostart").join(LINUX_AUTOSTART_FILE)
    }

    fn default_config_home() -> Result<PathBuf, PlatformError> {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            return Ok(PathBuf::from(xdg));
        }
        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .ok_or_else(|| PlatformError::Backend("HOME environment variable not set".into()))?;
        Ok(PathBuf::from(home).join(".config"))
    }

    pub(super) fn build_desktop_entry(exe_path: &Path) -> String {
        let exec_line = format_autostart_exec(exe_path);
        format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Version=1.0\n\
             Name=Philips SPK7858 Open Mouse\n\
             Comment=Low-latency remapper, gestures, SmartShift & Actions Ring\n\
             Exec={exec_line}\n\
             Icon=philips-spk7858-open-mouse\n\
             Terminal=false\n\
             StartupNotify=false\n\
             Categories=Utility;Settings;\n\
             X-GNOME-Autostart-enabled=true\n\
             X-KDE-autostart-after=panel\n"
        )
    }

    fn build_disabled_override_entry() -> &'static str {
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name=Philips SPK7858 Open Mouse\n\
         Hidden=true\n\
         X-GNOME-Autostart-enabled=false\n"
    }

    fn parse_entry_enabled(content: &str) -> bool {
        let explicitly_disabled = content.lines().any(|line| {
            let trimmed = line.trim();
            trimmed.eq_ignore_ascii_case("Hidden=true")
                || trimmed.eq_ignore_ascii_case("X-GNOME-Autostart-enabled=false")
        });
        !explicitly_disabled && content.lines().any(|line| line.trim().starts_with("Exec="))
    }

    pub(super) fn set_enabled_in(
        config_home: &Path,
        system_entry: &Path,
        exe_path: &Path,
        enabled: bool,
    ) -> Result<(), PlatformError> {
        let target = desktop_entry_path_in(config_home);
        if enabled {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let content = build_desktop_entry(exe_path);
            let tmp = target.with_extension("desktop.tmp");
            fs::write(&tmp, content)?;
            fs::rename(&tmp, &target)?;
        } else if system_entry.exists() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let tmp = target.with_extension("desktop.tmp");
            fs::write(&tmp, build_disabled_override_entry())?;
            fs::rename(&tmp, &target)?;
        } else if target.exists() {
            fs::remove_file(&target)?;
        }
        Ok(())
    }

    pub(super) fn is_enabled_in(config_home: &Path, system_entry: &Path) -> bool {
        let user_target = desktop_entry_path_in(config_home);
        if let Ok(content) = fs::read_to_string(&user_target) {
            return parse_entry_enabled(&content);
        }
        fs::read_to_string(system_entry)
            .map(|content| parse_entry_enabled(&content))
            .unwrap_or(false)
    }

    pub fn is_enabled() -> bool {
        let system_entry = system_desktop_entry_path();
        default_config_home()
            .map(|dir| is_enabled_in(&dir, &system_entry))
            .unwrap_or(false)
    }

    pub fn set_enabled(enabled: bool) -> Result<(), PlatformError> {
        let config_home = default_config_home()?;
        let system_entry = system_desktop_entry_path();
        let exe_path = resolve_autostart_executable()?;
        set_enabled_in(&config_home, &system_entry, &exe_path, enabled)
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        RRF_RT_REG_SZ,
    };

    use super::{format_windows_run_command, resolve_autostart_executable, WINDOWS_RUN_VALUE_NAME};
    use crate::platform::PlatformError;

    const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

    fn to_wide_null(text: &str) -> Vec<u16> {
        OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn is_enabled() -> bool {
        let subkey = to_wide_null(RUN_SUBKEY);
        let value_name = to_wide_null(WINDOWS_RUN_VALUE_NAME);
        let mut hkey: HKEY = null_mut();
        let open_status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_QUERY_VALUE,
                &mut hkey,
            )
        };
        if open_status != ERROR_SUCCESS {
            return false;
        }
        let mut bytes: u32 = 0;
        let query_status = unsafe {
            RegGetValueW(
                hkey,
                null(),
                value_name.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                null_mut(),
                &mut bytes,
            )
        };
        unsafe {
            RegCloseKey(hkey);
        }
        query_status == ERROR_SUCCESS && bytes > 2
    }

    pub fn set_enabled(enabled: bool) -> Result<(), PlatformError> {
        let subkey = to_wide_null(RUN_SUBKEY);
        let value_name = to_wide_null(WINDOWS_RUN_VALUE_NAME);
        let mut hkey: HKEY = null_mut();
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                null(),
                &mut hkey,
                null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(PlatformError::Backend(format!(
                "RegCreateKeyExW(Run) failed with Win32 error {status}"
            )));
        }

        let op_result = if enabled {
            let exe = resolve_autostart_executable()?;
            let command = format_windows_run_command(&exe);
            let wide = to_wide_null(&command);
            let byte_len = (wide.len() * std::mem::size_of::<u16>()) as u32;
            let set_status = unsafe {
                RegSetValueExW(
                    hkey,
                    value_name.as_ptr(),
                    0,
                    REG_SZ,
                    wide.as_ptr() as *const u8,
                    byte_len,
                )
            };
            if set_status == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(PlatformError::Backend(format!(
                    "RegSetValueExW(Run) failed with Win32 error {set_status}"
                )))
            }
        } else {
            let del_status = unsafe { RegDeleteValueW(hkey, value_name.as_ptr()) };
            if del_status == ERROR_SUCCESS || del_status == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                Err(PlatformError::Backend(format!(
                    "RegDeleteValueW(Run) failed with Win32 error {del_status}"
                )))
            }
        };

        unsafe {
            RegCloseKey(hkey);
        }
        op_result
    }
}

pub fn is_enabled() -> bool {
    imp::is_enabled()
}

pub fn set_enabled(enabled: bool) -> Result<(), PlatformError> {
    imp::set_enabled(enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_autostart_exec_with_quotes_and_background_flag() {
        let p = Path::new("/opt/Philips SPK7858/philips-spk7858-open-mouse");
        assert_eq!(
            format_autostart_exec(p),
            "\"/opt/Philips SPK7858/philips-spk7858-open-mouse\" --background"
        );

        let win = Path::new(r"C:\Users\ilkay\AppData\Local\Philips SPK7858 Open Mouse\app.exe");
        assert_eq!(
            format_windows_run_command(win),
            r#""C:\Users\ilkay\AppData\Local\Philips SPK7858 Open Mouse\app.exe" --background"#
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_xdg_autostart_creates_reads_removes_and_overrides_system_entry() {
        let tmp = std::env::temp_dir().join(format!(
            "openmouse-autostart-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let user_cfg = tmp.join("user_cfg");
        let sys_entry = tmp.join("sys_autostart.desktop");
        let exe = Path::new("/usr/bin/philips-spk7858-open-mouse");

        // No user or system entry -> disabled.
        assert!(!imp::is_enabled_in(&user_cfg, &sys_entry));
        imp::set_enabled_in(&user_cfg, &sys_entry, exe, true).expect("enable autostart");
        assert!(imp::is_enabled_in(&user_cfg, &sys_entry));

        let entry_path = imp::desktop_entry_path_in(&user_cfg);
        let content = std::fs::read_to_string(&entry_path).expect("read desktop file");
        assert!(content.contains("Exec=\"/usr/bin/philips-spk7858-open-mouse\" --background"));
        assert!(content.contains("X-GNOME-Autostart-enabled=true"));
        assert!(content.contains("Icon=philips-spk7858-open-mouse"));

        imp::set_enabled_in(&user_cfg, &sys_entry, exe, false).expect("disable autostart");
        assert!(!imp::is_enabled_in(&user_cfg, &sys_entry));
        assert!(!entry_path.exists());

        // System-wide /etc/xdg/autostart entry present -> detected as enabled; disabling writes Hidden=true override.
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(&sys_entry, imp::build_desktop_entry(exe)).unwrap();
        assert!(imp::is_enabled_in(&user_cfg, &sys_entry));

        imp::set_enabled_in(&user_cfg, &sys_entry, exe, false)
            .expect("override system autostart with Hidden=true");
        assert!(!imp::is_enabled_in(&user_cfg, &sys_entry));
        let override_text = std::fs::read_to_string(&entry_path).unwrap();
        assert!(override_text.contains("Hidden=true"));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
