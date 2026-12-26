import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AppConfig,
  ConfigStatus,
  GestureBindings,
  HapticsConfig,
  HapticTheme,
  HorizontalWheelConfig,
  Language,
  MouseButton,
  ProfileConfig,
  RingItem,
  ShiftLayerBindings,
  SmartShiftConfig,
} from "../types/config";
import { TRANSLATIONS } from "../i18n";
import { ActionsRingSvg } from "./ActionsRing";
import { ICON_OPTIONS } from "./Icons";

type TabId = "profiles" | "ring" | "haptics" | "system";

function cloneConfig(cfg: AppConfig): AppConfig {
  return JSON.parse(JSON.stringify(cfg)) as AppConfig;
}

function emptyToNull(val: string): string | null {
  const trimmed = val.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function SettingsDashboard() {
  const [status, setStatus] = useState<ConfigStatus | null>(null);
  const [draft, setDraft] = useState<AppConfig | null>(null);
  const [selectedProfileIdx, setSelectedProfileIdx] = useState(0);
  const [tab, setTab] = useState<TabId>("profiles");
  const [saving, setSaving] = useState(false);
  const [reloading, setReloading] = useState(false);
  const [ringPreviewOpen, setRingPreviewOpen] = useState(false);
  const [inlinePreviewHover, setInlinePreviewHover] = useState<{
    index: number | null;
    dx: number;
    dy: number;
  }>({ index: null, dx: 0, dy: 0 });
  const [feedback, setFeedback] = useState<{
    kind: "ok" | "error";
    text: string;
  } | null>(null);

  const lang: Language = draft?.language ?? status?.config.language ?? "en";
  const t = TRANSLATIONS[lang];

  const isDirty = useMemo(() => {
    if (!status || !draft) return false;
    return JSON.stringify(status.config) !== JSON.stringify(draft);
  }, [status, draft]);

  const applyStatus = useCallback((next: ConfigStatus, syncDraft: boolean) => {
    setStatus(next);
    if (syncDraft) {
      setDraft(cloneConfig(next.config));
      setSelectedProfileIdx((idx) => (idx < next.config.profiles.length ? idx : 0));
    }
  }, []);

  useEffect(() => {
    let active = true;
    invoke<ConfigStatus>("get_config_status")
      .then((data) => {
        if (active) applyStatus(data, true);
      })
      .catch((err) => {
        if (active) setFeedback({ kind: "error", text: String(err) });
      });

    const cleanups: Array<() => void> = [];
    listen<ConfigStatus>("config://reloaded", (ev) => {
      if (!active) return;
      applyStatus(ev.payload, true);
      setFeedback({
        kind: "ok",
        text: TRANSLATIONS[ev.payload.config.language].msgReloaded,
      });
    })
      .then((fn) => {
        if (active) cleanups.push(fn);
        else fn();
      })
      .catch(() => {});

    listen<ConfigStatus>("engine://status-changed", (ev) => {
      if (active) applyStatus(ev.payload, false);
    })
      .then((fn) => {
        if (active) cleanups.push(fn);
        else fn();
      })
      .catch(() => {});

    listen<string>("engine://profile-changed", (ev) => {
      if (active) {
        setStatus((prev) => (prev ? { ...prev, active_profile: ev.payload } : prev));
      }
    })
      .then((fn) => {
        if (active) cleanups.push(fn);
        else fn();
      })
      .catch(() => {});

    return () => {
      active = false;
      for (const fn of cleanups) fn();
    };
  }, [applyStatus]);

  async function handleLanguageSwitch(nextLang: Language) {
    if (nextLang === lang) return;
    setFeedback(null);
    try {
      const data = await invoke<ConfigStatus>("set_language", {
        language: nextLang,
      });
      setStatus(data);
      setDraft((prev) => (prev ? { ...prev, language: nextLang } : cloneConfig(data.config)));
    } catch (err) {
      setFeedback({ kind: "error", text: String(err) });
    }
  }

  async function handleAutostartToggle(enabled: boolean) {
    setFeedback(null);
    try {
      const data = await invoke<ConfigStatus>("set_autostart", { enabled });
      setStatus(data);
      setDraft((prev) => (prev ? { ...prev, autostart: enabled } : cloneConfig(data.config)));
      const msgT = TRANSLATIONS[data.config.language];
      setFeedback({
        kind: "ok",
        text: enabled ? msgT.autostartEnabledMsg : msgT.autostartDisabledMsg,
      });
    } catch (err) {
      setFeedback({ kind: "error", text: String(err) });
    }
  }

  async function handleInstallGnomeExtension() {
    setFeedback(null);
    try {
      const data = await invoke<ConfigStatus>("install_gnome_integration");
      setStatus(data);
      setFeedback({
        kind: "ok",
        text: TRANSLATIONS[data.config.language].gnomeExtInstalledMsg,
      });
    } catch (err) {
      setFeedback({ kind: "error", text: String(err) });
    }
  }

  async function handleReload() {
    setReloading(true);
    setFeedback(null);
    try {
      const data = await invoke<ConfigStatus>("reload_config");
      applyStatus(data, true);
      setFeedback({
        kind: "ok",
        text: TRANSLATIONS[data.config.language].msgReloadedFromDisk,
      });
    } catch (err) {
      setFeedback({ kind: "error", text: String(err) });
    } finally {
      setReloading(false);
    }
  }

  async function handleSave() {
    if (!draft) return;
    setSaving(true);
    setFeedback(null);
    try {
      const data = await invoke<ConfigStatus>("save_config", { config: draft });
      applyStatus(data, true);
      setFeedback({
        kind: "ok",
        text: TRANSLATIONS[data.config.language].msgSavedLive,
      });
    } catch (err) {
      setFeedback({ kind: "error", text: String(err) });
    } finally {
      setSaving(false);
    }
  }

  async function handleTogglePause() {
    if (!status) return;
    try {
      const data = await invoke<ConfigStatus>("set_paused", {
        paused: !status.paused,
      });
      applyStatus(data, false);
    } catch (err) {
      setFeedback({ kind: "error", text: String(err) });
    }
  }

  async function handleToggleRingPreview() {
    const next = !ringPreviewOpen;
    setRingPreviewOpen(next);
    try {
      await invoke("preview_actions_ring", { open: next });
    } catch (err) {
      setRingPreviewOpen(false);
      setFeedback({ kind: "error", text: String(err) });
    }
  }

  async function handleTestSound() {
    if (!draft) return;
    try {
      await invoke("test_haptic_sound", {
        theme: draft.haptics.theme,
        volume: draft.haptics.volume,
      });
    } catch (err) {
      setFeedback({ kind: "error", text: String(err) });
    }
  }

  function updateHaptics(patch: Partial<HapticsConfig>) {
    setDraft((prev) => (prev ? { ...prev, haptics: { ...prev.haptics, ...patch } } : prev));
  }

  function updateSmartShift(patch: Partial<SmartShiftConfig>) {
    setDraft((prev) => (prev ? { ...prev, smart_shift: { ...prev.smart_shift, ...patch } } : prev));
  }

  function updateProfile(idx: number, updater: (profile: ProfileConfig) => ProfileConfig) {
    setDraft((prev) => {
      if (!prev) return prev;
      const next = cloneConfig(prev);
      next.profiles[idx] = updater(next.profiles[idx]);
      return next;
    });
  }

  function updateWheel(idx: number, patch: Partial<HorizontalWheelConfig>) {
    updateProfile(idx, (profile) => {
      const base: HorizontalWheelConfig = profile.horizontal_wheel ?? {
        invert: false,
        threshold: 1,
        multiplier: 1,
        left: null,
        right: null,
      };
      return {
        ...profile,
        horizontal_wheel: { ...base, ...patch },
      };
    });
  }

  function updateButtonField(
    idx: number,
    button: MouseButton,
    field: "tap" | "hold",
    value: string,
  ) {
    updateProfile(idx, (profile) => {
      const buttons = { ...(profile.buttons ?? {}) };
      const current = { ...(buttons[button] ?? {}) };
      const normalized = emptyToNull(value);
      if (field === "hold") {
        current.hold = normalized;
        if (normalized) {
          current.hold_gesture = null;
          current.shift_layer = null;
        }
      } else {
        current.tap = normalized;
      }
      buttons[button] = current;
      return { ...profile, buttons };
    });
  }

  function updateButtonTimeout(idx: number, button: MouseButton, raw: string) {
    updateProfile(idx, (profile) => {
      const buttons = { ...(profile.buttons ?? {}) };
      const current = { ...(buttons[button] ?? {}) };
      const trimmed = raw.trim();
      const parsed = Number(trimmed);
      current.hold_timeout_ms =
        trimmed.length > 0 && Number.isFinite(parsed) && parsed > 0 ? Math.round(parsed) : null;
      buttons[button] = current;
      return { ...profile, buttons };
    });
  }

  function updateGesture(
    idx: number,
    button: MouseButton,
    dir: keyof GestureBindings,
    value: string,
  ) {
    updateProfile(idx, (profile) => {
      const buttons = { ...(profile.buttons ?? {}) };
      const current = { ...(buttons[button] ?? {}) };
      const gestures: GestureBindings = { ...(current.hold_gesture ?? {}) };
      gestures[dir] = emptyToNull(value);
      const anySet = Boolean(gestures.up || gestures.down || gestures.left || gestures.right);
      current.hold_gesture = anySet ? gestures : null;
      if (anySet) {
        current.hold = null;
        current.shift_layer = null;
      }
      buttons[button] = current;
      return { ...profile, buttons };
    });
  }

  function updateShiftLayer(
    idx: number,
    button: MouseButton,
    field: keyof ShiftLayerBindings,
    value: string,
  ) {
    updateProfile(idx, (profile) => {
      const buttons = { ...(profile.buttons ?? {}) };
      const current = { ...(buttons[button] ?? {}) };
      const layer: ShiftLayerBindings = { ...(current.shift_layer ?? {}) };
      layer[field] = emptyToNull(value);
      const anySet = Boolean(
        layer.wheel_up ||
        layer.wheel_down ||
        layer.hwheel_left ||
        layer.hwheel_right ||
        layer.left_click ||
        layer.right_click ||
        layer.middle_click,
      );
      current.shift_layer = anySet ? layer : null;
      if (anySet) {
        current.hold = null;
        current.hold_gesture = null;
      }
      buttons[button] = current;
      return { ...profile, buttons };
    });
  }

  function updateRingItem(idx: number, patch: Partial<RingItem>) {
    setDraft((prev) => {
      if (!prev) return prev;
      const next = cloneConfig(prev);
      next.actions_ring[idx] = { ...next.actions_ring[idx], ...patch };
      return next;
    });
  }

  function addRingSlice() {
    setDraft((prev) => {
      if (!prev || prev.actions_ring.length >= 8) return prev;
      const next = cloneConfig(prev);
      next.actions_ring.push({
        label: `${t.newSlicePrefix} ${next.actions_ring.length + 1}`,
        icon: "bolt",
        action: "Ctrl+C",
      });
      return next;
    });
  }

  function removeRingSlice(idx: number) {
    setDraft((prev) => {
      if (!prev || prev.actions_ring.length <= 4) return prev;
      const next = cloneConfig(prev);
      next.actions_ring.splice(idx, 1);
      return next;
    });
  }

  const activeDraftProfile = draft?.profiles[selectedProfileIdx] ?? null;

  const gestureLabels: Record<keyof GestureBindings, string> = {
    up: t.gestureUp,
    down: t.gestureDown,
    left: t.gestureLeft,
    right: t.gestureRight,
  };

  const themeOptions: Array<[HapticTheme, string]> = [
    ["taptic", t.themeTaptic],
    ["mechanical", t.themeMechanical],
    ["digital", t.themeDigital],
  ];

  return (
    <main className="flex h-full flex-col bg-zinc-950 text-zinc-100">
      {/* Top Status Bar */}
      <header className="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-800/90 bg-zinc-900/70 px-5 py-3.5">
        <div className="flex items-center gap-3">
          <div className="flex h-8 w-8 items-center justify-center rounded-lg border border-sky-500/30 bg-sky-500/15 text-xs font-bold text-sky-400">
            SPK
          </div>
          <div>
            <h1 className="text-sm font-semibold tracking-tight text-zinc-100">
              Philips SPK7858 Open Mouse
            </h1>
            <div className="mt-0.5 flex items-center gap-2 text-[11px] text-zinc-400">
              <span>
                {t.appSubtitleProfile}:{" "}
                <strong className="font-medium text-sky-400">
                  {status?.active_profile ?? "Default"}
                </strong>
              </span>
              <span>•</span>
              {status?.engine_running ? (
                <span className={status.paused ? "text-amber-400" : "text-emerald-400"}>
                  {status.paused ? t.enginePaused : t.engineActive}
                </span>
              ) : (
                <span className="text-rose-400">{t.engineInactive}</span>
              )}
            </div>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <div className="inline-flex overflow-hidden rounded-md border border-zinc-700 bg-zinc-950 text-[11px] font-semibold">
            {(["tr", "en"] as const).map((code) => (
              <button
                key={code}
                type="button"
                onClick={() => void handleLanguageSwitch(code)}
                className={`px-2 py-1 uppercase transition ${
                  lang === code ? "bg-sky-500 text-zinc-950" : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                {code}
              </button>
            ))}
          </div>

          <button
            type="button"
            onClick={handleTogglePause}
            disabled={!status}
            className={`rounded-md px-3 py-1.5 text-xs font-medium transition ${
              status?.paused
                ? "bg-emerald-600 text-white hover:bg-emerald-500"
                : "bg-zinc-800 text-zinc-100 hover:bg-zinc-700"
            }`}
          >
            {status?.paused ? t.btnResume : t.btnPause}
          </button>
          <button
            type="button"
            onClick={handleToggleRingPreview}
            className={`rounded-md px-3 py-1.5 text-xs font-medium transition ${
              ringPreviewOpen
                ? "bg-sky-500 text-zinc-950 hover:bg-sky-400"
                : "bg-zinc-800 text-zinc-100 hover:bg-zinc-700"
            }`}
          >
            {ringPreviewOpen ? t.btnHideRing : t.btnPreviewRing}
          </button>
          <button
            type="button"
            onClick={handleReload}
            disabled={reloading}
            className="rounded-md border border-zinc-700 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-zinc-800 disabled:opacity-50"
          >
            {reloading ? t.btnReloading : t.btnReload}
          </button>
        </div>
      </header>

      {/* Navigation Tabs */}
      <nav className="flex items-center gap-1 border-b border-zinc-800/80 bg-zinc-950 px-5 pt-2">
        {(
          [
            ["profiles", t.tabProfiles],
            ["ring", t.tabRing],
            ["haptics", t.tabHaptics],
            ["system", t.tabSystem],
          ] as const
        ).map(([id, label]) => (
          <button
            key={id}
            type="button"
            onClick={() => setTab(id)}
            className={`border-b-2 px-3 py-2 text-xs font-medium transition ${
              tab === id
                ? "border-sky-400 text-sky-400"
                : "border-transparent text-zinc-400 hover:text-zinc-200"
            }`}
          >
            {label}
          </button>
        ))}
      </nav>

      {/* Scrollable Body */}
      <div className="flex-1 overflow-y-auto px-5 py-4">
        {status?.engine_error && (
          <div className="mb-4 rounded-md border border-amber-800/70 bg-amber-950/40 px-3 py-2 text-xs text-amber-200">
            <strong>{t.noticeInputEngine}:</strong> {status.engine_error}
          </div>
        )}

        {feedback && (
          <div
            className={`mb-4 rounded-md border px-3 py-2 text-xs ${
              feedback.kind === "error"
                ? "border-red-900 bg-red-950/50 text-red-200"
                : "border-emerald-900 bg-emerald-950/50 text-emerald-200"
            }`}
          >
            {feedback.text}
          </div>
        )}

        {/* TAB 1: Profiles & Remapping */}
        {tab === "profiles" && draft && activeDraftProfile && (
          <div className="space-y-4">
            <div className="flex flex-wrap items-center gap-2">
              {draft.profiles.map((p, idx) => (
                <button
                  key={p.name}
                  type="button"
                  onClick={() => setSelectedProfileIdx(idx)}
                  className={`rounded-md border px-3 py-1.5 text-xs font-medium transition ${
                    idx === selectedProfileIdx
                      ? "border-sky-500/60 bg-sky-500/15 text-sky-300"
                      : "border-zinc-800 bg-zinc-900 text-zinc-300 hover:border-zinc-700"
                  }`}
                >
                  {p.name}
                  {status?.active_profile === p.name && (
                    <span className="ml-1.5 inline-block h-1.5 w-1.5 rounded-full bg-emerald-400" />
                  )}
                </button>
              ))}
            </div>

            <div className="rounded-lg border border-zinc-800 bg-zinc-900/60 p-4">
              <label className="block text-[11px] font-medium text-zinc-400">
                {t.processMatchLabel}
              </label>
              <input
                type="text"
                value={activeDraftProfile.process_match.join(", ")}
                onChange={(e) => {
                  const parts = e.target.value
                    .split(",")
                    .map((s) => s.trim())
                    .filter(Boolean);
                  updateProfile(selectedProfileIdx, (p) => ({
                    ...p,
                    process_match: parts.length > 0 ? parts : ["*"],
                  }));
                }}
                className="mt-1.5 w-full rounded border border-zinc-700 bg-zinc-950 px-2.5 py-1.5 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
              />
            </div>

            {/* Horizontal Wheel Card */}
            <section className="rounded-lg border border-zinc-800 bg-zinc-900/60 p-4">
              <div className="mb-3 flex items-center justify-between">
                <h2 className="text-xs font-semibold uppercase tracking-wider text-zinc-300">
                  {t.hwheelTitle}
                </h2>
                <label className="flex items-center gap-2 text-xs text-zinc-300">
                  <input
                    type="checkbox"
                    checked={activeDraftProfile.horizontal_wheel?.invert ?? false}
                    onChange={(e) =>
                      updateWheel(selectedProfileIdx, {
                        invert: e.target.checked,
                      })
                    }
                    className="accent-sky-400"
                  />
                  {t.hwheelInvert}
                </label>
              </div>
              <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
                <div>
                  <label className="text-[11px] text-zinc-400">{t.hwheelLeft}</label>
                  <input
                    type="text"
                    placeholder="VolumeDown"
                    value={activeDraftProfile.horizontal_wheel?.left ?? ""}
                    onChange={(e) =>
                      updateWheel(selectedProfileIdx, {
                        left: emptyToNull(e.target.value),
                      })
                    }
                    className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1.5 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="text-[11px] text-zinc-400">{t.hwheelRight}</label>
                  <input
                    type="text"
                    placeholder="VolumeUp"
                    value={activeDraftProfile.horizontal_wheel?.right ?? ""}
                    onChange={(e) =>
                      updateWheel(selectedProfileIdx, {
                        right: emptyToNull(e.target.value),
                      })
                    }
                    className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1.5 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="text-[11px] text-zinc-400">{t.hwheelThreshold}</label>
                  <input
                    type="number"
                    min={1}
                    max={20}
                    value={activeDraftProfile.horizontal_wheel?.threshold ?? 1}
                    onChange={(e) =>
                      updateWheel(selectedProfileIdx, {
                        threshold: Math.max(1, Number(e.target.value) || 1),
                      })
                    }
                    className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1.5 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="text-[11px] text-zinc-400">{t.hwheelMultiplier}</label>
                  <input
                    type="number"
                    min={0.1}
                    max={10}
                    step={0.1}
                    value={activeDraftProfile.horizontal_wheel?.multiplier ?? 1}
                    onChange={(e) =>
                      updateWheel(selectedProfileIdx, {
                        multiplier: Number(e.target.value) || 1,
                      })
                    }
                    className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1.5 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                  />
                </div>
              </div>
            </section>

            {/* Side Buttons, Gestures, Shift Layer & Middle Click */}
            <section className="grid gap-4 md:grid-cols-2">
              <div className="rounded-lg border border-zinc-800 bg-zinc-900/60 p-4">
                <h2 className="mb-3 text-xs font-semibold uppercase tracking-wider text-zinc-300">
                  {t.sideBackTitle}
                </h2>
                <div className="space-y-2.5">
                  <div>
                    <label className="text-[11px] text-zinc-400">{t.tapAction}</label>
                    <input
                      type="text"
                      placeholder="BrowserBack"
                      value={activeDraftProfile.buttons?.side_back?.tap ?? ""}
                      onChange={(e) =>
                        updateButtonField(selectedProfileIdx, "side_back", "tap", e.target.value)
                      }
                      className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1.5 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                    />
                  </div>
                  <div className="grid grid-cols-2 gap-2 pt-1">
                    {(["up", "down", "left", "right"] as const).map((dir) => (
                      <div key={dir}>
                        <label className="text-[11px] text-zinc-400">{gestureLabels[dir]}</label>
                        <input
                          type="text"
                          value={activeDraftProfile.buttons?.side_back?.hold_gesture?.[dir] ?? ""}
                          onChange={(e) =>
                            updateGesture(selectedProfileIdx, "side_back", dir, e.target.value)
                          }
                          className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                        />
                      </div>
                    ))}
                  </div>
                </div>
              </div>

              <div className="rounded-lg border border-zinc-800 bg-zinc-900/60 p-4">
                <h2 className="mb-3 text-xs font-semibold uppercase tracking-wider text-zinc-300">
                  {t.sideForwardTitle}
                </h2>
                <div className="space-y-2.5">
                  <div>
                    <label className="text-[11px] text-zinc-400">{t.tapActionOptional}</label>
                    <input
                      type="text"
                      placeholder="BrowserForward"
                      value={activeDraftProfile.buttons?.side_forward?.tap ?? ""}
                      onChange={(e) =>
                        updateButtonField(selectedProfileIdx, "side_forward", "tap", e.target.value)
                      }
                      className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1.5 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                    />
                  </div>
                  <div className="grid grid-cols-2 gap-2">
                    <div>
                      <label className="text-[11px] text-zinc-400">{t.shiftWheelUp}</label>
                      <input
                        type="text"
                        placeholder="Ctrl+Equal"
                        value={
                          activeDraftProfile.buttons?.side_forward?.shift_layer?.wheel_up ?? ""
                        }
                        onChange={(e) =>
                          updateShiftLayer(
                            selectedProfileIdx,
                            "side_forward",
                            "wheel_up",
                            e.target.value,
                          )
                        }
                        className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                      />
                    </div>
                    <div>
                      <label className="text-[11px] text-zinc-400">{t.shiftWheelDown}</label>
                      <input
                        type="text"
                        placeholder="Ctrl+Minus"
                        value={
                          activeDraftProfile.buttons?.side_forward?.shift_layer?.wheel_down ?? ""
                        }
                        onChange={(e) =>
                          updateShiftLayer(
                            selectedProfileIdx,
                            "side_forward",
                            "wheel_down",
                            e.target.value,
                          )
                        }
                        className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                      />
                    </div>
                    <div>
                      <label className="text-[11px] text-zinc-400">{t.shiftHWheelLeft}</label>
                      <input
                        type="text"
                        placeholder="MediaPrev"
                        value={
                          activeDraftProfile.buttons?.side_forward?.shift_layer?.hwheel_left ?? ""
                        }
                        onChange={(e) =>
                          updateShiftLayer(
                            selectedProfileIdx,
                            "side_forward",
                            "hwheel_left",
                            e.target.value,
                          )
                        }
                        className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                      />
                    </div>
                    <div>
                      <label className="text-[11px] text-zinc-400">{t.shiftHWheelRight}</label>
                      <input
                        type="text"
                        placeholder="MediaNext"
                        value={
                          activeDraftProfile.buttons?.side_forward?.shift_layer?.hwheel_right ?? ""
                        }
                        onChange={(e) =>
                          updateShiftLayer(
                            selectedProfileIdx,
                            "side_forward",
                            "hwheel_right",
                            e.target.value,
                          )
                        }
                        className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                      />
                    </div>
                    <div className="col-span-2">
                      <label className="text-[11px] text-zinc-400">{t.shiftMiddleClick}</label>
                      <input
                        type="text"
                        placeholder="Ctrl+0"
                        value={
                          activeDraftProfile.buttons?.side_forward?.shift_layer?.middle_click ?? ""
                        }
                        onChange={(e) =>
                          updateShiftLayer(
                            selectedProfileIdx,
                            "side_forward",
                            "middle_click",
                            e.target.value,
                          )
                        }
                        className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                      />
                    </div>
                  </div>
                  <p className="text-[11px] text-zinc-500">{t.shiftLayerHint}</p>
                </div>
              </div>

              <div className="rounded-lg border border-zinc-800 bg-zinc-900/60 p-4 md:col-span-2">
                <h2 className="mb-3 text-xs font-semibold uppercase tracking-wider text-zinc-300">
                  {t.middleButtonTitle}
                </h2>
                <div className="grid gap-3 sm:grid-cols-3">
                  <div>
                    <label className="text-[11px] text-zinc-400">{t.tapAction}</label>
                    <input
                      type="text"
                      placeholder="TriggerActionsRing"
                      value={activeDraftProfile.buttons?.middle?.tap ?? ""}
                      onChange={(e) =>
                        updateButtonField(selectedProfileIdx, "middle", "tap", e.target.value)
                      }
                      className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1.5 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                    />
                  </div>
                  <div>
                    <label className="text-[11px] text-zinc-400">{t.holdAction}</label>
                    <input
                      type="text"
                      placeholder=""
                      value={activeDraftProfile.buttons?.middle?.hold ?? ""}
                      onChange={(e) =>
                        updateButtonField(selectedProfileIdx, "middle", "hold", e.target.value)
                      }
                      className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1.5 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                    />
                  </div>
                  <div>
                    <label className="text-[11px] text-zinc-400">
                      {t.holdTimeoutOverrideLabel}
                    </label>
                    <input
                      type="number"
                      min={50}
                      max={5000}
                      step={50}
                      placeholder="2000"
                      value={activeDraftProfile.buttons?.middle?.hold_timeout_ms ?? ""}
                      onChange={(e) =>
                        updateButtonTimeout(selectedProfileIdx, "middle", e.target.value)
                      }
                      className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2 py-1.5 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                    />
                  </div>
                </div>
                <p className="mt-2 text-[11px] text-zinc-500">{t.middleButtonHint}</p>
              </div>
            </section>
          </div>
        )}

        {/* TAB 2: Actions Ring Editor + Interactive SVG Preview */}
        {tab === "ring" && draft && (
          <div className="grid gap-5 md:grid-cols-[270px_1fr]">
            <div className="flex flex-col items-center justify-center rounded-lg border border-zinc-800 bg-zinc-900/50 p-4">
              <ActionsRingSvg
                items={draft.actions_ring}
                activeIndex={inlinePreviewHover.index}
                pointerVec={{
                  dx: inlinePreviewHover.dx,
                  dy: inlinePreviewHover.dy,
                }}
                deadzonePx={draft.ring_deadzone_px}
                cancelLabel={t.ringCancel}
                size={236}
                interactive
                onPointerHover={(index, dx, dy) => setInlinePreviewHover({ index, dx, dy })}
              />
              <p className="mt-2 text-center text-[11px] text-zinc-400">
                {t.ringHoverHint(draft.ring_deadzone_px)}
              </p>
            </div>

            <div className="space-y-3 rounded-lg border border-zinc-800 bg-zinc-900/60 p-4">
              <div className="flex items-center justify-between">
                <h2 className="text-xs font-semibold uppercase tracking-wider text-zinc-300">
                  {t.ringSlicesTitle(draft.actions_ring.length)}
                </h2>
                <button
                  type="button"
                  onClick={addRingSlice}
                  disabled={draft.actions_ring.length >= 8}
                  className="rounded bg-sky-500/20 px-2.5 py-1 text-xs font-medium text-sky-300 hover:bg-sky-500/30 disabled:opacity-40"
                >
                  {t.addSlice}
                </button>
              </div>

              <div className="space-y-2">
                {draft.actions_ring.map((item, idx) => (
                  <div
                    key={idx}
                    className="grid grid-cols-[1fr_110px_1fr_auto] items-center gap-2 rounded border border-zinc-800 bg-zinc-950/70 p-2"
                  >
                    <input
                      type="text"
                      value={item.label}
                      placeholder={t.labelPlaceholder}
                      onChange={(e) => updateRingItem(idx, { label: e.target.value })}
                      className="rounded border border-zinc-700 bg-zinc-900 px-2 py-1 text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                    />
                    <select
                      value={item.icon}
                      onChange={(e) => updateRingItem(idx, { icon: e.target.value })}
                      className="rounded border border-zinc-700 bg-zinc-900 px-2 py-1 text-xs text-zinc-200 focus:border-sky-500 focus:outline-none"
                    >
                      {ICON_OPTIONS.map((icon) => (
                        <option key={icon} value={icon}>
                          {icon}
                        </option>
                      ))}
                    </select>
                    <input
                      type="text"
                      value={item.action}
                      placeholder="Ctrl+C"
                      onChange={(e) => updateRingItem(idx, { action: e.target.value })}
                      className="rounded border border-zinc-700 bg-zinc-900 px-2 py-1 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                    />
                    <button
                      type="button"
                      onClick={() => removeRingSlice(idx)}
                      disabled={draft.actions_ring.length <= 4}
                      title={t.removeSliceTitle}
                      className="rounded px-2 py-1 text-xs text-zinc-400 hover:bg-zinc-800 hover:text-rose-400 disabled:opacity-30"
                    >
                      ×
                    </button>
                  </div>
                ))}
              </div>
            </div>
          </div>
        )}

        {/* TAB 3: Audio Haptics & SmartShift */}
        {tab === "haptics" && draft && (
          <div className="space-y-4">
            <section className="space-y-4 rounded-lg border border-zinc-800 bg-zinc-900/60 p-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 className="text-xs font-semibold uppercase tracking-wider text-zinc-300">
                  {t.hapticsSectionTitle}
                </h2>
                <div className="flex items-center gap-3">
                  <button
                    type="button"
                    onClick={() => void handleTestSound()}
                    className="rounded-md border border-sky-500/40 bg-sky-500/15 px-2.5 py-1 text-xs font-medium text-sky-300 hover:bg-sky-500/25"
                  >
                    {t.btnTestSound}
                  </button>
                  <label className="flex items-center gap-2 text-xs text-zinc-200">
                    <input
                      type="checkbox"
                      checked={draft.haptics.enabled}
                      onChange={(e) => updateHaptics({ enabled: e.target.checked })}
                      className="accent-sky-400"
                    />
                    {t.hapticsEnabled}
                  </label>
                </div>
              </div>

              <div className="grid gap-4 sm:grid-cols-2">
                <div>
                  <label className="text-[11px] text-zinc-400">{t.hapticsThemeLabel}</label>
                  <div className="mt-1.5 inline-flex overflow-hidden rounded-md border border-zinc-700 bg-zinc-950 text-xs font-medium">
                    {themeOptions.map(([themeId, label]) => (
                      <button
                        key={themeId}
                        type="button"
                        onClick={() => updateHaptics({ theme: themeId })}
                        className={`px-3 py-1.5 transition ${
                          draft.haptics.theme === themeId
                            ? "bg-sky-500 text-zinc-950"
                            : "text-zinc-300 hover:bg-zinc-900"
                        }`}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>

                <div>
                  <label className="text-[11px] text-zinc-400">
                    {t.hapticsVolumeLabel(Math.round(draft.haptics.volume * 100))}
                  </label>
                  <input
                    type="range"
                    min={0}
                    max={100}
                    value={Math.round(draft.haptics.volume * 100)}
                    onChange={(e) =>
                      updateHaptics({
                        volume: Number(e.target.value) / 100,
                      })
                    }
                    className="mt-2.5 w-full accent-sky-400"
                  />
                </div>
              </div>

              <div className="grid gap-2.5 pt-1 text-xs text-zinc-300 sm:grid-cols-2">
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={draft.haptics.vertical_wheel_ticks}
                    onChange={(e) => updateHaptics({ vertical_wheel_ticks: e.target.checked })}
                    className="accent-sky-400"
                  />
                  {t.hapticsVerticalTicks}
                </label>
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={draft.haptics.horizontal_wheel_ticks}
                    onChange={(e) =>
                      updateHaptics({
                        horizontal_wheel_ticks: e.target.checked,
                      })
                    }
                    className="accent-sky-400"
                  />
                  {t.hapticsHorizontalTicks}
                </label>
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={draft.haptics.ring_and_gesture_cues}
                    onChange={(e) => updateHaptics({ ring_and_gesture_cues: e.target.checked })}
                    className="accent-sky-400"
                  />
                  {t.hapticsRingGestureCues}
                </label>
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={draft.haptics.visual_osd}
                    onChange={(e) => updateHaptics({ visual_osd: e.target.checked })}
                    className="accent-sky-400"
                  />
                  {t.hapticsVisualOsd}
                </label>
              </div>
              <p className="text-[11px] text-zinc-500">{t.hapticsIdleNote}</p>
            </section>

            <section className="space-y-4 rounded-lg border border-zinc-800 bg-zinc-900/60 p-4">
              <div className="flex items-center justify-between">
                <h2 className="text-xs font-semibold uppercase tracking-wider text-zinc-300">
                  {t.smartShiftSectionTitle}
                </h2>
                <label className="flex items-center gap-2 text-xs text-zinc-200">
                  <input
                    type="checkbox"
                    checked={draft.smart_shift.enabled}
                    onChange={(e) => updateSmartShift({ enabled: e.target.checked })}
                    className="accent-sky-400"
                  />
                  {t.smartShiftEnabled}
                </label>
              </div>

              <div className="grid gap-4 sm:grid-cols-2">
                <div>
                  <label className="text-[11px] text-zinc-400">
                    {t.smartShiftVelocityLabel(draft.smart_shift.velocity_threshold_hz)}
                  </label>
                  <input
                    type="range"
                    min={4}
                    max={25}
                    step={0.5}
                    value={draft.smart_shift.velocity_threshold_hz}
                    onChange={(e) =>
                      updateSmartShift({
                        velocity_threshold_hz: Number(e.target.value),
                      })
                    }
                    className="mt-2 w-full accent-sky-400"
                  />
                </div>
                <div>
                  <label className="text-[11px] text-zinc-400">
                    {t.smartShiftMaxMultLabel(draft.smart_shift.max_multiplier)}
                  </label>
                  <input
                    type="range"
                    min={1}
                    max={8}
                    step={1}
                    value={draft.smart_shift.max_multiplier}
                    onChange={(e) =>
                      updateSmartShift({
                        max_multiplier: Number(e.target.value),
                      })
                    }
                    className="mt-2 w-full accent-sky-400"
                  />
                </div>
              </div>

              <label className="flex items-center gap-2 text-xs text-zinc-300">
                <input
                  type="checkbox"
                  checked={draft.smart_shift.inertia_enabled}
                  onChange={(e) => updateSmartShift({ inertia_enabled: e.target.checked })}
                  className="accent-sky-400"
                />
                {t.smartShiftInertia}
              </label>
              <p className="text-[11px] text-zinc-500">{t.smartShiftHint}</p>
            </section>
          </div>
        )}

        {/* TAB 4: Device & System */}
        {tab === "system" && draft && status && (
          <div className="space-y-4">
            <section className="grid gap-4 rounded-lg border border-zinc-800 bg-zinc-900/60 p-4 sm:grid-cols-2">
              <div className="sm:col-span-2">
                <label className="text-[11px] text-zinc-400">{t.languageLabel}</label>
                <div className="mt-1.5 flex items-center gap-3">
                  <div className="inline-flex overflow-hidden rounded-md border border-zinc-700 bg-zinc-950 text-xs font-medium">
                    <button
                      type="button"
                      onClick={() => void handleLanguageSwitch("tr")}
                      className={`px-3 py-1.5 transition ${
                        lang === "tr"
                          ? "bg-sky-500 text-zinc-950"
                          : "text-zinc-300 hover:bg-zinc-900"
                      }`}
                    >
                      Türkçe (TR)
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleLanguageSwitch("en")}
                      className={`px-3 py-1.5 transition ${
                        lang === "en"
                          ? "bg-sky-500 text-zinc-950"
                          : "text-zinc-300 hover:bg-zinc-900"
                      }`}
                    >
                      English (EN)
                    </button>
                  </div>
                  <span className="text-[11px] text-zinc-400">{t.languageHint}</span>
                </div>
              </div>

              <div className="sm:col-span-2 rounded-md border border-zinc-800 bg-zinc-950/60 p-3">
                <label className="flex cursor-pointer items-center justify-between gap-3">
                  <div>
                    <div className="text-xs font-medium text-zinc-100">{t.autostartLabel}</div>
                    <p className="mt-0.5 text-[11px] text-zinc-400">{t.autostartHint}</p>
                  </div>
                  <input
                    type="checkbox"
                    checked={status.autostart_enabled}
                    onChange={(e) => void handleAutostartToggle(e.target.checked)}
                    className="h-4 w-4 shrink-0 accent-sky-400"
                  />
                </label>
              </div>

              {status.gnome_integration && (
                <div className="sm:col-span-2 rounded-md border border-zinc-800 bg-zinc-950/60 p-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div>
                      <div className="flex items-center gap-2">
                        <span className="text-xs font-medium text-zinc-100">{t.gnomeExtTitle}</span>
                        <span
                          className={`rounded-full px-2 py-0.5 text-[10px] font-medium ${
                            status.gnome_integration.active
                              ? "bg-emerald-500/15 text-emerald-300"
                              : status.gnome_integration.installed
                                ? "bg-amber-500/15 text-amber-300"
                                : "bg-zinc-800 text-zinc-400"
                          }`}
                        >
                          {status.gnome_integration.active
                            ? t.gnomeExtActive
                            : status.gnome_integration.installed
                              ? t.gnomeExtRelogin
                              : t.gnomeExtNotInstalled}
                        </span>
                      </div>
                      <p className="mt-0.5 text-[11px] text-zinc-400">{t.gnomeExtHint}</p>
                    </div>
                    {!status.gnome_integration.active && (
                      <button
                        type="button"
                        onClick={() => void handleInstallGnomeExtension()}
                        className="shrink-0 rounded-md bg-sky-500 px-3 py-1.5 text-xs font-semibold text-zinc-950 transition hover:bg-sky-400"
                      >
                        {t.gnomeExtInstallBtn}
                      </button>
                    )}
                  </div>
                </div>
              )}

              <div className="sm:col-span-2">
                <label className="text-[11px] text-zinc-400">{t.deviceFilterLabel}</label>
                <input
                  type="text"
                  value={draft.device_filter}
                  onChange={(e) => setDraft({ ...draft, device_filter: e.target.value })}
                  className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2.5 py-1.5 font-mono text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
                />
              </div>

              <div>
                <label className="text-[11px] text-zinc-400">
                  {t.gestureThresholdLabel(draft.gesture_threshold_px)}
                </label>
                <input
                  type="range"
                  min={15}
                  max={160}
                  value={draft.gesture_threshold_px}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      gesture_threshold_px: Number(e.target.value),
                    })
                  }
                  className="mt-2 w-full accent-sky-400"
                />
              </div>

              <div>
                <label className="text-[11px] text-zinc-400">
                  {t.holdTimeoutLabel(draft.hold_timeout_ms)}
                </label>
                <input
                  type="range"
                  min={80}
                  max={3000}
                  step={50}
                  value={draft.hold_timeout_ms}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      hold_timeout_ms: Number(e.target.value),
                    })
                  }
                  className="mt-2 w-full accent-sky-400"
                />
              </div>

              <div>
                <label className="text-[11px] text-zinc-400">
                  {t.ringDeadzoneLabel(draft.ring_deadzone_px)}
                </label>
                <input
                  type="range"
                  min={12}
                  max={80}
                  value={draft.ring_deadzone_px}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      ring_deadzone_px: Number(e.target.value),
                    })
                  }
                  className="mt-2 w-full accent-sky-400"
                />
              </div>
            </section>

            <section className="grid grid-cols-2 gap-3 rounded-lg border border-zinc-800 bg-zinc-900/60 p-4 text-xs">
              <div>
                <span className="text-zinc-400">{t.environmentLabel}</span>
                <p className="mt-0.5 font-mono text-zinc-100">
                  {status.distro ?? status.os}
                  {status.desktop_env ? ` · ${status.desktop_env}` : ""}
                  {status.session_type ? ` (${status.session_type})` : ""}
                </p>
              </div>
              <div>
                <span className="text-zinc-400">{t.trayCursorLabel}</span>
                <p className="mt-0.5 font-mono text-zinc-100">
                  {status.tray_available ? t.trayActive : t.trayUnavailable} ·{" "}
                  {status.supports_global_cursor ? t.cursorGlobal : t.cursorCenteredWayland}
                </p>
              </div>
              <div className="col-span-2">
                <span className="text-zinc-400">{t.configPathLabel}</span>
                <p className="mt-0.5 break-all font-mono text-zinc-200">{status.config_path}</p>
              </div>
            </section>
          </div>
        )}
      </div>

      {/* Dirty Save Footer */}
      {isDirty && status && (
        <footer className="flex items-center justify-between border-t border-zinc-800 bg-zinc-900/90 px-5 py-2.5 text-xs">
          <span className="text-zinc-300">{t.unsavedChanges}</span>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => {
                setDraft(cloneConfig(status.config));
                setFeedback(null);
              }}
              className="rounded px-3 py-1 text-zinc-300 hover:bg-zinc-800"
            >
              {t.btnDiscard}
            </button>
            <button
              type="button"
              onClick={handleSave}
              disabled={saving}
              className="rounded bg-sky-500 px-3.5 py-1 font-medium text-zinc-950 hover:bg-sky-400 disabled:opacity-50"
            >
              {saving ? t.btnSaving : t.btnSaveApply}
            </button>
          </div>
        </footer>
      )}
    </main>
  );
}
