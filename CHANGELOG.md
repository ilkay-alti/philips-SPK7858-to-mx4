# Changelog

All notable changes to **Philips SPK7858 Open Mouse** are documented in this file.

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
