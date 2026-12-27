# Changelog

All notable changes to **Philips SPK7858 Open Mouse** are documented in this file.

## [1.2.1] - 2026-12-27

### Added

- **Live 3-State Status LED Indicator (System Tray & GNOME Top Bar):**
  - Renders a crisp anti-aliased status LED dot directly on the cross-platform System Tray icon (green = active/connected, amber = paused/reconnecting, red = error) across Windows, Ubuntu, KDE, and GNOME with AppIndicator.
  - Added a native GNOME Shell top-bar `PanelMenu.Button` LED indicator inside `openmouse-integration@openmouse.dev` that automatically hides when `org.kde.StatusNotifierWatcher` (AppIndicator) is active — zero duplicate icons.
  - Automatically syncs already-installed GNOME companion extension files on app upgrade (`sync_installed_files()`).
- **Automatic Linux `evdev` Hotplug & Suspend/Resume Reconnection:**
  - `LinuxInputInterceptor` now watches for USB receiver disconnects/suspends and reconnects automatically with bounded backoff (`500ms → 1500ms → 3000ms`), reporting live connection transitions to the status LED.

### Fixed

- **GNOME Wayland Login Autostart Race:** `LinuxWindowWatcher` retries D-Bus extension discovery for up to 30 seconds at startup so per-app profiles activate reliably on login.

## [1.2.0] - 2026-12-26

### Added

- **Zero-Offset Real-Time Cursor Detection & Multi-Monitor Actions Ring Placement:**
  - Added zero-dependency `libX11.so.6` cursor prober (`platform/linux/x11_cursor.rs`) using a 100% transparent 32-bit RGBA `override-redirect` XWayland probe so the Actions Ring opens immediately at the exact live cursor pixel across 1–4+ monitors on GNOME/Arch/Ubuntu/Fedora/KDE/Hyprland/Sway Wayland and X11 with zero extension or re-login required.
  - Auto-configured `GDK_BACKEND=x11` when `DISPLAY` is available for exact per-monitor `work_area()` clamping and window placement, plus `tao` mixed-HiDPI `LogicalPosition` handling on Linux and native Win32 `PhysicalPosition` on Windows.
  - Added pure-Rust multi-monitor HiDPI placement engine (`core/placement.rs`) supporting negative coordinates, mixed scaling (`100%/125%/150%/200%`), and monitor-seam clamping, plus embedded companion GNOME Shell 45–52 extension (`openmouse-integration@openmouse.dev`) for GNOME Wayland per-app profile switching and pure-Wayland fallback.
- **Single-Click Middle Wheel Actions Ring & Native Mouse DPI:**
  - Switched default Middle button binding to single-click toggle (`tap: TriggerActionsRing`) while preserving OS native mouse DPI/acceleration (`PassThrough` during hover, left/middle click confirms, right click or center deadzone cancels).
  - Mirrored physical mouse `input_id` and device properties onto the Linux `uinput` virtual device so `libinput` applies the exact physical mouse DPI/acceleration curve.

### Fixed

- Fixed `tao-0.38.0` GTK3/Wayland panic by calling `win.show()` before `win.set_ignore_cursor_events()`.
- Removed SmartShift `"Free-Spin"` OSD popup and defaulted `visual_osd` to `false`.
- Upgraded GitHub Actions workflows to `@v7` (Node 24) and added NVM `PATH` support in Husky hooks.

## [1.1.0] - 2026-12-26

### Added

- **Cross-Platform Silent Autostart (`platform/autostart.rs`):**
  - Linux (Arch, Ubuntu, Debian, Fedora, AppImage): XDG Autostart (`~/.config/autostart/philips-spk7858-open-mouse.desktop`) with `--background` and automatic `$APPIMAGE` path preservation.
  - Windows 10/11 (NSIS `.exe`, `.msi`, portable): non-elevated `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` registration with `--background`.
  - Enabled by default (`"autostart": true` in `config.json`) with live toggles in **Settings -> Device & System** and the **System Tray** menu.
- **Direct Left-Click System Tray & `linux-ksni` Backend:**
  - Switched Linux tray to Tauri v2's pure-Rust D-Bus `linux-ksni` (`StatusNotifierItem`), removing runtime `libayatana-appindicator` `.so` coupling across distros.
  - Left-clicking (or middle-clicking) the top-bar / taskbar tray icon now opens and focuses the Settings window directly on both Linux and Windows; right-click opens the full quick-action menu.
  - Upgraded `tray-icon.png` with a high-contrast anti-aliased ring icon visible on both dark and light panels.
- **Single-Instance Guard & Zero-Flash Background Startup:**
  - Added `tauri-plugin-single-instance` so launching the app while already running in the background focuses the existing Settings window instead of conflicting on `evdev`.
  - Set `main` window initially hidden (`visible: false`) so `--background` login launches never flash a window on screen.
- **Arch GNOME Setup Automation:**
  - Updated `scripts/setup-linux-udev.sh` to automatically install and enable `gnome-shell-extension-appindicator` on Arch GNOME systems, and added `/etc/xdg/autostart` to `packaging/arch/PKGBUILD`.

## [1.0.0] - 2026-12-26

### Added

- **Cross-Platform Core Input Engine (Linux & Windows):**
  - Linux `evdev` exclusive grab + `uinput` virtual passthrough/injector with `eventfd` zero-idle-CPU wakeups and `Drop`-guaranteed `ungrab()`.
  - Windows Win32 non-blocking `WH_MOUSE_LL` hook, `SendInput` keyboard/mouse/wheel injection, and `SetWinEventHook` foreground window watcher.
- **Smart Button & Horizontal Wheel (`HWHEEL`) Remapping:**
  - Configurable horizontal scroll `invert`, `threshold`, `multiplier`, and key/media/system/mouse actions.
  - Per-button `tap`, `hold`, `hold_timeout_ms`, 4-way `hold_gesture`, and `shift_layer` bindings.
- **App-Specific Profiles:**
  - Instant profile switching by focused process/window name (`chrome.exe`, `firefox`, `brave`, `code`, etc.) with `Default` (`"*"`) inheritance.
  - Supports Windows Win32, X11 (`xprop`), GNOME Wayland (`Focused Window D-Bus` / `Window Calls`), Hyprland (`hyprctl`), and Sway (`swaymsg`).
- **Actions Ring (4–8 Slice Radial Menu):**
  - Pre-created transparent, frameless, always-on-top SVG overlay with directional hover highlight and deadzone cancel.
  - Default 2-second Middle Scroll hold opens the Actions Ring (with tap preserving normal middle click).
- **4-Way Mouse Gestures:**
  - Hold a side button and drag `UP` / `DOWN` / `LEFT` / `RIGHT` past `gesture_threshold_px` (`40px`) for virtual desktop switching and window management.
- **Psychoacoustic PCM Audio Haptics:**
  - Real-time Rust PCM synthesizer (`cpal`) with 3 sound themes (`taptic`, `mechanical`, `digital`) and automatic 2.5s idle stream drop (`0%` idle CPU).
- **Visual Micro-Haptics:**
  - Animated Hold Progress Ring (180ms grace -> hold completion morphing into Actions Ring) and 450ms click-through OSD pill for gestures, SmartShift Free-Spin, and Shift Layer chords.
- **Software SmartShift:**
  - Vertical scroll velocity acceleration (`2x–4x`) with 5-step decaying virtual inertia and instant reverse/click braking.
- **Shift Layer (Hyper-Shift):**
  - Hold `side_forward` + scroll for Zoom (`Ctrl+Equal`/`Ctrl+Minus`), horizontal scroll for media track (`MediaPrev`/`MediaNext`), or middle click to reset zoom (`Ctrl+0`).
- **Bilingual UI & System Tray (Türkçe / English):**
  - Live `TR | EN` switcher in the Settings Dashboard and System Tray, persisted in `config.json`.
  - Portable JSON config with 250ms debounced hot-reload and atomic saves.
- **Quality & Packaging:**
  - 76 automated tests across Rust core, Linux/Windows platform adapters, end-to-end runtime integration, and frontend TypeScript modules.
  - Native Windows (`.exe` NSIS bilingual TR/EN installer, `.msi`), Linux (`.AppImage`, `.deb`, `.rpm`), and Arch Linux (`PKGBUILD`) packaging.
