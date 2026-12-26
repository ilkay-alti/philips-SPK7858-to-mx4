# Philips SPK7858 Open Mouse

Low-latency, cross-platform (**Linux & Windows**) open-source desktop utility bringing **Logitech MX Master 4 / Options+**-class remapping, 4-way gestures, app-specific profiles, **Software SmartShift**, **Shift Layer**, psychoacoustic audio haptics, and a radial **Actions Ring** to the **Philips SPK7858** (dual-wheel + side buttons) and standard multi-button mice.

Built with **Rust + Tauri v2 + React + TypeScript + Tailwind CSS v4** — no Electron, no database, portable JSON configuration (`config.json`), `< 30 MB` RAM, and `0%` idle CPU.

---

## Download & Install

Pre-built installers for **Windows** (`.exe` / `.msi`) and **Linux** (`.AppImage`, `.deb`, `.rpm`) are published on the [GitHub Releases](https://github.com/ilkay-alti/philips-SPK7858-to-mx4/releases) page.

- **Arch Linux:** Build and install natively using [`packaging/arch/PKGBUILD`](packaging/arch/PKGBUILD):

```bash
cd packaging/arch && makepkg -si
```

---

## Features

- **Smart Button & Horizontal Wheel (`HWHEEL`) Remapping:** Map horizontal scroll (`left`/`right`) with `invert`, `threshold`, and `multiplier` support, plus side/middle buttons to key combos (`Ctrl+Shift+Tab`), media controls (`VolumeUp`/`VolumeDown`), mouse clicks, or system actions.
- **App-Specific Profiles:** Automatically switches profiles based on the focused window (`chrome.exe`, `firefox`, `brave`, `code`, etc.) with inheritance from the `"*"` `Default` profile.
- **Zero-Latency Actions Ring (4–8 Slices) + Hold Progress Ring:** Pre-created transparent, frameless, always-on-top SVG radial menu with live directional highlight and deadzone cancel. Default 2-second middle-wheel hold fills a smooth progress ring and morphs into the Actions Ring while preserving normal middle click on tap.
- **4-Way Mouse Gestures (`tap` vs `hold_gesture`) + OSD Pill:** Hold a side button and drag `UP` / `DOWN` / `LEFT` / `RIGHT` past `gesture_threshold_px` (default `40px`) for workspace switching or window management; a 450 ms click-through OSD pill confirms the triggered action.
- **Psychoacoustic PCM Audio Haptics:** Real-time Rust audio synthesizer (`cpal`) with 3 sound themes (`taptic`, `mechanical`, `digital`) and automatic 2.5 s idle stream drop for `0%` idle CPU.
- **Software SmartShift:** Vertical scroll velocity acceleration (`2x–4x`) with decaying virtual inertia on fast flicks and instant braking on reverse scroll or button click.
- **Shift Layer (Hyper-Shift):** Hold `side_forward` to turn scroll into Zoom (`Ctrl+Equal` / `Ctrl+Minus`), horizontal scroll into track controls (`MediaPrev` / `MediaNext`), and middle click into Zoom Reset (`Ctrl+0`).
- **System Tray, Autostart & Bilingual UI (Türkçe / English):** Silent background autostart on login across **Linux** (XDG Autostart + AppImage support) and **Windows** (`HKCU\...\Run`), single-instance guard, direct left-click top-bar/tray icon to open Settings (`linux-ksni` + Win32), right-click quick controls (Pause/Resume, Haptics, Autostart, live **TR | EN** switch, `config.json` reload), and clean exit (`ungrab` / `UnhookWindowsHookEx`).

---

## Architecture

Platform-specific code is strictly isolated behind `#[cfg(target_os = "linux")]` and `#[cfg(target_os = "windows")]`:

```text
src-tauri/src/
├── core/
│   ├── actions.rs       # OS-agnostic Action enum & string parser ("Ctrl+Tab", "VolumeUp", ...)
│   ├── config.rs        # config.json schema, validation, atomic save, debounced hot-reload
│   ├── gesture.rs       # Relative (dx, dy) 4-way gesture & clockwise ring slice math
│   ├── profile.rs       # Focused window matcher with Default fallback inheritance
│   └── engine.rs        # Zero-I/O state machine & crossbeam-channel worker runtime
├── platform/
│   ├── mod.rs           # InputInterceptor, InputInjector, WindowWatcher traits
│   ├── linux/           # evdev grab() + uinput passthrough/injector, GNOME/X11/Hyprland/Sway watcher
│   └── windows/         # Non-blocking WH_MOUSE_LL hook, SendInput, SetWinEventHook
├── tray.rs              # Dynamic Tauri v2 System Tray controller
├── cli.rs               # Hardware diagnostics & live monitor CLI modes
└── lib.rs / main.rs     # Tauri v2 lifecycle, pre-created overlay control, IPC
```

---

## Linux Setup (Arch Linux & GNOME Wayland)

### 1. Kernel `evdev` / `uinput` Permissions & Packages

Run the included setup script once to grant non-root access to `/dev/input/event*` and `/dev/uinput` (via `input` group + udev rule) and install Arch Linux Tauri/Tray dependencies:

```bash
sudo ./scripts/setup-linux-udev.sh
```

**Log out and back in** (or use `newgrp input` in a shell) for the `input` group membership to take effect.

On Debian/Ubuntu-based distros, install Tauri v2 & ALSA prerequisites:

```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libasound2-dev pkg-config
```

### 2. GNOME Wayland Notes

- **System Tray Icon:** Uses pure-Rust D-Bus StatusNotifierItem (`linux-ksni`), so left-clicking the top-bar icon opens Settings directly and right-click opens quick controls. On **Ubuntu**, AppIndicator support is pre-installed; on **Arch GNOME**, `sudo ./scripts/setup-linux-udev.sh` installs and enables `gnome-shell-extension-appindicator` automatically (re-login once on Wayland if installed for the first time). If unavailable, the app still runs cleanly without crashing.
- **App-Specific Profiles on GNOME Wayland:** GNOME Wayland restricts arbitrary active-window queries by default. Install either the **Focused Window D-Bus** or **Window Calls** GNOME Shell extension to enable automatic per-app profile switching; without them, the engine runs on the `Default` profile with zero polling overhead. (X11 via `xprop`, Hyprland via `hyprctl`, and Sway via `swaymsg` work out of the box.)
- **Actions Ring Position on Wayland:** Because Wayland hides global cursor coordinates from clients, the Actions Ring centers cleanly on screen and tracks relative `evdev` `(dx, dy)` movement directly.

---

## Windows 10/11 Setup & UIPI

### Prerequisites

- Rust stable toolchain (`rustup`), Node.js 20+, and Microsoft Edge WebView2 Runtime (pre-installed on Windows 11).

### UIPI (User Interface Privilege Isolation) Notice

Windows **UIPI** blocks non-elevated `WH_MOUSE_LL` hooks and `SendInput` calls from interacting with elevated (Administrator) windows such as Task Manager, Device Manager, or Admin PowerShell/CMD.

- For normal desktop apps, browsers, and editors, standard user privileges are sufficient.
- If you need remapping, gestures, or Actions Ring to work while an **Administrator** window has focus, run `philips-spk7858-open-mouse.exe` **as Administrator** (or configure a Windows Task Scheduler logon task with _Run with highest privileges_ and `--background`).

---

## Configuration (`config.json`)

Resolution order:

1. `OPEN_MOUSE_CONFIG` environment variable (if set).
2. Portable mode: `./config.json` next to the executable (if present).
3. OS config directory (auto-generated with Philips SPK7858 defaults on first launch):
   - **Linux:** `~/.config/philips-spk7858-open-mouse/config.json`
   - **Windows:** `%APPDATA%\openmouse\philips-spk7858-open-mouse\config\config.json`

Edits to `config.json` hot-reload automatically (250 ms debounce); invalid edits are logged and rejected without disturbing the active configuration.

---

## Running, Diagnostics & Packaging

### Development & Live Hardware Verification

```bash
npm install

# Launch full Tauri desktop app (Settings UI + System Tray + Engine + Actions Ring)
npm run tauri dev

# Start silently in System Tray (when tray is available)
cd src-tauri && cargo run -- --background

# Linux evdev diagnostics & live terminal tests
cd src-tauri
cargo run -- --list-devices
cargo run -- --monitor --swallow-test
cargo run -- --run-engine
cargo run -- --test-inject VolumeUp
```

### Verification & Release Packaging

```bash
# Typecheck, frontend tests & bundle, Rust unit/integration tests & strict lints
npm test && npm run build
cd src-tauri && cargo test && cargo clippy --all-targets -- -D warnings

# Cross-check Windows Win32 adapter from Linux (requires `mingw-w64-binutils` for `tauri-winres`)
cd src-tauri && cargo check --target x86_64-pc-windows-gnu

# Build native installers (.AppImage / .deb / .rpm on Linux; .msi / NSIS .exe on Windows)
npm run tauri build
```
