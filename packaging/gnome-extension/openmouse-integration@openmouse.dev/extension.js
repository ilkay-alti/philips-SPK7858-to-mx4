import Clutter from "gi://Clutter";
import Gio from "gi://Gio";
import GLib from "gi://GLib";
import Meta from "gi://Meta";
import St from "gi://St";
import * as Main from "resource:///org/gnome/shell/ui/main.js";
import * as PanelMenu from "resource:///org/gnome/shell/ui/panelMenu.js";
import { Extension } from "resource:///org/gnome/shell/extensions/extension.js";

const DBUS_NAME = "dev.openmouse.GnomeIntegration";
const DBUS_PATH = "/dev/openmouse/GnomeIntegration";
const SNI_WATCHER_NAME = "org.kde.StatusNotifierWatcher";
const APP_INSTANCE_NAME = "dev.openmouse.philips-spk7858.SingleInstance";

const LED_COLORS = {
  active: "#22c55e",
  warning: "#f59e0b",
  error: "#ef4444",
};

const DBUS_XML = `
<node>
  <interface name="${DBUS_NAME}">
    <method name="Ping">
      <arg type="s" direction="out" name="status"/>
    </method>
    <method name="GetPointerAndWorkArea">
      <arg type="i" direction="out" name="cursor_x"/>
      <arg type="i" direction="out" name="cursor_y"/>
      <arg type="i" direction="out" name="work_x"/>
      <arg type="i" direction="out" name="work_y"/>
      <arg type="i" direction="out" name="work_w"/>
      <arg type="i" direction="out" name="work_h"/>
    </method>
    <method name="PlaceWindow">
      <arg type="s" direction="in" name="title"/>
      <arg type="i" direction="in" name="x"/>
      <arg type="i" direction="in" name="y"/>
      <arg type="b" direction="out" name="moved"/>
    </method>
    <method name="GetFocusedWindow">
      <arg type="s" direction="out" name="wm_class"/>
      <arg type="s" direction="out" name="title"/>
    </method>
    <method name="SetStatus">
      <arg type="s" direction="in" name="state"/>
      <arg type="s" direction="in" name="tooltip"/>
      <arg type="s" direction="in" name="exec_path"/>
    </method>
    <method name="ClearStatus"/>
  </interface>
</node>`;

export default class OpenMouseIntegrationExtension extends Extension {
  enable() {
    this._pending = null;
    this._hasSniWatcher = false;
    this._daemonRunning = false;
    this._statusState = "active";
    this._execPath = "";

    this._createPanelIndicator();

    this._sniWatchId = Gio.DBus.session.watch_name(
      SNI_WATCHER_NAME,
      Gio.BusNameWatcherFlags.NONE,
      () => {
        this._hasSniWatcher = true;
        this._syncIndicatorVisibility();
      },
      () => {
        this._hasSniWatcher = false;
        this._syncIndicatorVisibility();
      },
    );

    this._daemonWatchId = Gio.DBus.session.watch_name(
      APP_INSTANCE_NAME,
      Gio.BusNameWatcherFlags.NONE,
      () => {
        this._daemonRunning = true;
        this._syncIndicatorVisibility();
      },
      () => {
        this._daemonRunning = false;
        this._syncIndicatorVisibility();
      },
    );

    this._dbus = Gio.DBusExportedObject.wrapJSObject(DBUS_XML, this);
    this._dbus.export(Gio.DBus.session, DBUS_PATH);
    this._nameId = Gio.bus_own_name(
      Gio.BusType.SESSION,
      DBUS_NAME,
      Gio.BusNameOwnerFlags.REPLACE,
      null,
      null,
      null,
    );

    this._windowCreatedId = global.display.connect("window-created", (_display, win) => {
      this._tryApplyPending(win);
    });
    this._windowMappedId = global.window_manager.connect("map", (_wm, actor) => {
      const win = actor?.get_meta_window?.();
      if (win) this._tryApplyPending(win);
    });
  }

  disable() {
    this._pending = null;
    if (this._windowCreatedId) {
      global.display.disconnect(this._windowCreatedId);
      this._windowCreatedId = null;
    }
    if (this._windowMappedId) {
      global.window_manager.disconnect(this._windowMappedId);
      this._windowMappedId = null;
    }
    if (this._sniWatchId) {
      Gio.DBus.session.unwatch_name(this._sniWatchId);
      this._sniWatchId = null;
    }
    if (this._daemonWatchId) {
      Gio.DBus.session.unwatch_name(this._daemonWatchId);
      this._daemonWatchId = null;
    }
    if (this._indicator) {
      this._indicator.destroy();
      this._indicator = null;
      this._ledDot = null;
    }
    if (this._dbus) {
      this._dbus.unexport();
      this._dbus = null;
    }
    if (this._nameId) {
      Gio.bus_unown_name(this._nameId);
      this._nameId = null;
    }
  }

  _createPanelIndicator() {
    this._indicator = new PanelMenu.Button(0.0, "Philips SPK7858 Open Mouse", true);
    const box = new St.BoxLayout({
      style_class: "panel-status-indicators-box",
      y_align: Clutter.ActorAlign.CENTER,
    });
    const icon = new St.Icon({
      icon_name: "input-mouse-symbolic",
      style_class: "system-status-icon",
    });
    this._ledDot = new St.Widget({
      width: 7,
      height: 7,
      y_align: Clutter.ActorAlign.CENTER,
      style: this._ledStyle("active"),
    });
    box.add_child(icon);
    box.add_child(this._ledDot);
    this._indicator.add_child(box);
    this._indicator.accessible_name = "Philips SPK7858 Open Mouse";

    this._indicator.connect("button-press-event", () => {
      this._openSettings();
      return Clutter.EVENT_STOP;
    });

    Main.panel.addToStatusArea("openmouse-status", this._indicator, 1, "right");
    this._indicator.visible = false;
  }

  _ledStyle(state) {
    const color = LED_COLORS[state] ?? LED_COLORS.active;
    return `background-color: ${color}; border-radius: 99px; margin-left: 2px; margin-right: 4px; box-shadow: 0 0 4px ${color};`;
  }

  _syncIndicatorVisibility() {
    if (!this._indicator) return;
    // Show native GNOME Shell LED only when the daemon is alive and no AppIndicator watcher owns the tray.
    this._indicator.visible =
      this._daemonRunning && !this._hasSniWatcher && this._statusState !== "hidden";
  }

  _openSettings() {
    try {
      const cmd = this._execPath ? [this._execPath] : ["philips-spk7858-open-mouse"];
      Gio.Subprocess.new(cmd, Gio.SubprocessFlags.NONE);
    } catch {
      // Ignore launch errors if binary moved before next sync.
    }
  }

  Ping() {
    return "ok";
  }

  SetStatus(state, tooltip, execPath) {
    const normalized = state in LED_COLORS || state === "hidden" ? state : "active";
    this._statusState = normalized;
    if (execPath) {
      this._execPath = execPath;
    }
    if (this._ledDot && normalized !== "hidden") {
      this._ledDot.set_style(this._ledStyle(normalized));
    }
    if (this._indicator && tooltip) {
      this._indicator.accessible_name = tooltip;
    }
    this._syncIndicatorVisibility();
  }

  ClearStatus() {
    this._statusState = "hidden";
    this._syncIndicatorVisibility();
  }

  GetPointerAndWorkArea() {
    const [cx, cy] = global.get_pointer();
    const monitors = Main.layoutManager.monitors || [];
    let monIdx = Main.layoutManager.primaryIndex ?? 0;
    for (let i = 0; i < monitors.length; i++) {
      const m = monitors[i];
      if (cx >= m.x && cx < m.x + m.width && cy >= m.y && cy < m.y + m.height) {
        monIdx = i;
        break;
      }
    }
    const wa = Main.layoutManager.getWorkAreaForMonitor(monIdx);
    return [cx, cy, wa.x, wa.y, wa.width, wa.height];
  }

  PlaceWindow(title, x, y) {
    this._pending = {
      title,
      x,
      y,
      expiresAt: GLib.get_monotonic_time() + 1_000_000,
    };

    let moved = false;
    for (const actor of global.get_window_actors()) {
      const win = actor.get_meta_window?.();
      if (win && win.get_title?.() === title) {
        this._moveWindow(win, x, y);
        moved = true;
      }
    }
    return moved;
  }

  GetFocusedWindow() {
    const win = global.display.get_focus_window();
    if (!win) {
      return ["", ""];
    }
    const wmClass = win.get_wm_class?.() || win.get_wm_class_instance?.() || "";
    const title = win.get_title?.() || "";
    return [wmClass, title];
  }

  _tryApplyPending(win) {
    if (!this._pending) return;
    if (GLib.get_monotonic_time() > this._pending.expiresAt) {
      this._pending = null;
      return;
    }
    if (win.get_title?.() === this._pending.title) {
      this._moveWindow(win, this._pending.x, this._pending.y);
    }
  }

  _moveWindow(win, x, y) {
    try {
      const isMax =
        typeof win.is_maximized === "function"
          ? win.is_maximized()
          : (win.get_maximized?.() ?? 0) !== 0;
      if (isMax) {
        try {
          win.unmaximize();
        } catch {
          win.unmaximize(Meta.MaximizeFlags.BOTH);
        }
      }
      win.stick?.();
      win.make_above?.();
      win.move_frame(false, x, y);
    } catch {
      // Ignore transient window-state errors during rapid hide/show transitions.
    }
  }
}
