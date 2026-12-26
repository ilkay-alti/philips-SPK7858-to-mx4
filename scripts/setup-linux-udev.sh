#!/usr/bin/env bash
set -euo pipefail

# Grants non-root access to /dev/input/event* and /dev/uinput for evdev + uinput,
# and installs Arch Linux + GNOME system tray prerequisites when detected.

TARGET_USER="${SUDO_USER:-$USER}"
UDEV_RULE_PATH="/etc/udev/rules.d/99-philips-spk7858-open-mouse.rules"
MODULES_LOAD_PATH="/etc/modules-load.d/uinput.conf"

if [[ $EUID -ne 0 ]]; then
  echo "Run with sudo: sudo $0"
  exit 1
fi

echo "[1/4] Ensuring uinput kernel module loads on boot..."
echo "uinput" > "$MODULES_LOAD_PATH"
modprobe uinput || true

echo "[2/4] Writing udev rule at $UDEV_RULE_PATH..."
cat <<'EOF' > "$UDEV_RULE_PATH"
KERNEL=="uinput", MODE="0660", GROUP="input", OPTIONS+="static_node=uinput"
EOF

echo "[3/4] Adding user '$TARGET_USER' to 'input' group and reloading udev..."
usermod -aG input "$TARGET_USER"
udevadm control --reload-rules
udevadm trigger --sysname-match=uinput

if [[ -f /etc/arch-release ]]; then
  echo "[4/4] Arch Linux detected: verifying Tauri/Tray packages..."
  pacman -S --needed --noconfirm webkit2gtk-4.1 gtk3 librsvg alsa-lib
  if command -v gnome-shell >/dev/null 2>&1; then
    echo "GNOME Shell detected: installing & enabling AppIndicator top-bar tray extension..."
    pacman -S --needed --noconfirm gnome-shell-extension-appindicator
    if [[ -n "${TARGET_USER:-}" && "$TARGET_USER" != "root" ]]; then
      su - "$TARGET_USER" -c 'gnome-extensions enable appindicatorsupport@rgcjonas.gmail.com' 2>/dev/null || true
    fi
    echo "  - If the top-bar tray icon does not appear immediately on GNOME Wayland, log out and back in once."
  fi
else
  echo "[4/4] Non-Arch distro detected; install libwebkit2gtk-4.1-dev, libgtk-3-dev, librsvg2-dev, and libasound2-dev via your package manager."
fi

echo ""
echo "Done. Log out and back in for the 'input' group membership to take effect."
