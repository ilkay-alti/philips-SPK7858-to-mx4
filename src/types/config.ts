export type Language = "en" | "tr";

export type HapticTheme = "taptic" | "mechanical" | "digital";

export type MouseButton = "left" | "right" | "middle" | "side_back" | "side_forward" | "extra";

export interface HapticsConfig {
  enabled: boolean;
  theme: HapticTheme;
  volume: number;
  vertical_wheel_ticks: boolean;
  horizontal_wheel_ticks: boolean;
  ring_and_gesture_cues: boolean;
  visual_osd: boolean;
}

export interface SmartShiftConfig {
  enabled: boolean;
  velocity_threshold_hz: number;
  max_multiplier: number;
  inertia_enabled: boolean;
}

export interface HorizontalWheelConfig {
  invert: boolean;
  threshold: number;
  multiplier: number;
  left?: string | null;
  right?: string | null;
}

export interface GestureBindings {
  up?: string | null;
  down?: string | null;
  left?: string | null;
  right?: string | null;
}

export interface ShiftLayerBindings {
  wheel_up?: string | null;
  wheel_down?: string | null;
  hwheel_left?: string | null;
  hwheel_right?: string | null;
  left_click?: string | null;
  right_click?: string | null;
  middle_click?: string | null;
}

export interface ButtonBinding {
  tap?: string | null;
  hold?: string | null;
  hold_gesture?: GestureBindings | null;
  shift_layer?: ShiftLayerBindings | null;
  hold_timeout_ms?: number | null;
}

export interface ProfileConfig {
  name: string;
  process_match: string[];
  horizontal_wheel?: HorizontalWheelConfig | null;
  buttons?: Partial<Record<MouseButton, ButtonBinding>>;
}

export interface RingItem {
  label: string;
  icon: string;
  action: string;
}

export interface AppConfig {
  language: Language;
  autostart: boolean;
  device_filter: string;
  gesture_threshold_px: number;
  hold_timeout_ms: number;
  ring_deadzone_px: number;
  haptics: HapticsConfig;
  smart_shift: SmartShiftConfig;
  profiles: ProfileConfig[];
  actions_ring: RingItem[];
}

export interface GnomeIntegrationStatus {
  installed: boolean;
  enabled: boolean;
  active: boolean;
  extension_dir: string;
}

export interface ConfigStatus {
  config_path: string;
  os: string;
  distro: string | null;
  session_type: string | null;
  desktop_env: string | null;
  supports_global_cursor: boolean;
  active_profile: string;
  paused: boolean;
  engine_running: boolean;
  engine_error: string | null;
  tray_available: boolean;
  autostart_enabled: boolean;
  gnome_integration: GnomeIntegrationStatus | null;
  config: AppConfig;
}

export type RingEventPayload =
  | {
      type: "hold_progress";
      x: number | null;
      y: number | null;
      total_ms: number;
      elapsed_ms: number;
      language: Language;
    }
  | {
      type: "show";
      x: number | null;
      y: number | null;
      deadzone_px: number;
      preview: boolean;
      pointer_driven?: boolean;
      fullscreen_anchor?: boolean;
      language: Language;
      items: RingItem[];
    }
  | {
      type: "highlight";
      index: number | null;
      dx: number;
      dy: number;
    }
  | {
      type: "osd";
      icon: string;
      title: string;
      subtitle: string | null;
    }
  | {
      type: "hide";
    };
