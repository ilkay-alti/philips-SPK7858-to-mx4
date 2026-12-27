use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{at, bounded, never, select, Receiver, Sender};

use crate::core::actions::Action;
use crate::core::audio::{HapticAudioPlayer, HapticCue};
use crate::core::config::{AppConfig, ButtonBinding, RingItem, ShiftLayerBindings};
use crate::core::gesture::{GestureDirection, GestureTracker};
use crate::core::profile::{ActiveWindowInfo, ProfileMatcher, ResolvedProfile};
use crate::platform::{
    CursorPos, InputInjector, InputInterceptor, InterceptDecision, MouseButton, PlatformError,
    RawInputEvent, WindowWatcher,
};

pub const ENGINE_CHANNEL_CAPACITY: usize = 512;
const HOLD_PROGRESS_GRACE_MS: u64 = 180;
const HOLD_PROGRESS_MIN_DURATION_MS: u64 = 350;
const OSD_DURATION_MS: u64 = 450;
const SMARTSHIFT_RESET_MS: u64 = 320;
const INERTIA_INITIAL_STEPS: u8 = 5;
const INERTIA_INITIAL_INTERVAL_MS: u64 = 42;

#[derive(Debug, Clone)]
pub enum EngineEvent {
    Input(RawInputEvent),
    WindowChanged(ActiveWindowInfo),
    ConfigReloaded(AppConfig),
    SetPaused(bool),
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineMode {
    Idle,
    PendingHold { button: MouseButton },
    GestureActive { button: MouseButton },
    RingActive { button: MouseButton },
    ShiftActive { button: MouseButton },
    HoldFired { button: MouseButton },
}

#[derive(Debug, Clone, PartialEq)]
pub enum RingUiCommand {
    HoldProgress {
        x: Option<i32>,
        y: Option<i32>,
        total_ms: u64,
        elapsed_ms: u64,
    },
    Show {
        x: Option<i32>,
        y: Option<i32>,
        toggle_mode: bool,
        items: Vec<RingItem>,
    },
    Highlight {
        index: Option<usize>,
        dx: f64,
        dy: f64,
    },
    Osd {
        icon: String,
        title: String,
        subtitle: Option<String>,
    },
    Hide,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WorkerCommand {
    Execute(Action),
    InjectWheel { delta_x: i32, delta_y: i32 },
    Haptic(HapticCue),
    Ring(RingUiCommand),
    ProfileChanged(String),
    TimerArmed,
}

pub struct EngineChannels {
    pub event_tx: Sender<EngineEvent>,
    pub event_rx: Receiver<EngineEvent>,
    pub worker_tx: Sender<WorkerCommand>,
    pub worker_rx: Receiver<WorkerCommand>,
}

impl EngineChannels {
    pub fn new() -> Self {
        let (event_tx, event_rx) = bounded(ENGINE_CHANNEL_CAPACITY);
        let (worker_tx, worker_rx) = bounded(ENGINE_CHANNEL_CAPACITY);
        Self {
            event_tx,
            event_rx,
            worker_tx,
            worker_rx,
        }
    }
}

impl Default for EngineChannels {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone)]
struct InertiaState {
    dir: i32,
    remaining_steps: u8,
    interval_ms: u64,
    next_step_at: Instant,
}

#[derive(Debug, Clone, Default)]
struct SmartShiftState {
    last_tick_at: Option<Instant>,
    last_dir: i32,
    smoothed_hz: f32,
    free_spin_active: bool,
    inertia: Option<InertiaState>,
}

impl SmartShiftState {
    fn reset_all(&mut self) {
        self.last_tick_at = None;
        self.last_dir = 0;
        self.smoothed_hz = 0.0;
        self.free_spin_active = false;
        self.inertia = None;
    }

    fn brake(&mut self) {
        self.last_tick_at = None;
        self.inertia = None;
        self.free_spin_active = false;
        self.smoothed_hz = 0.0;
    }
}

#[derive(Debug, Clone)]
enum InteractionState {
    Idle,
    PendingHold {
        button: MouseButton,
        binding: ButtonBinding,
        pressed_at: Instant,
        origin_cursor: Option<CursorPos>,
        tracker: GestureTracker,
        progress_shown: bool,
    },
    GestureActive {
        button: MouseButton,
        binding: ButtonBinding,
        tracker: GestureTracker,
    },
    RingActive {
        button: MouseButton,
        toggle_mode: bool,
        ignore_initial_release: bool,
        pointer_override: bool,
        tracker: GestureTracker,
        active_slice: Option<usize>,
        last_emitted_vec: (f64, f64),
        items: Vec<RingItem>,
    },
    ShiftActive {
        button: MouseButton,
        binding: ButtonBinding,
        used_chord: bool,
        swallowed_buttons: Vec<MouseButton>,
    },
    HoldFired {
        button: MouseButton,
    },
}

/// Pure, deterministic, zero-I/O state machine safe to call synchronously from low-level OS hooks.
pub struct CoreEngine {
    config: AppConfig,
    matcher: ProfileMatcher,
    active_window: Option<ActiveWindowInfo>,
    active_profile: ResolvedProfile,
    paused: bool,
    state: InteractionState,
    hwheel_acc: f32,
    last_cursor: Option<CursorPos>,
    smart_shift: SmartShiftState,
    osd_hide_at: Option<Instant>,
}

impl CoreEngine {
    pub fn new(config: AppConfig) -> Self {
        let matcher = ProfileMatcher;
        let active_profile = matcher.resolve(&config, None);
        Self {
            config,
            matcher,
            active_window: None,
            active_profile,
            paused: false,
            state: InteractionState::Idle,
            hwheel_acc: 0.0,
            last_cursor: None,
            smart_shift: SmartShiftState::default(),
            osd_hide_at: None,
        }
    }

    pub fn active_profile_name(&self) -> &str {
        &self.active_profile.name
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    pub fn mode(&self) -> EngineMode {
        match &self.state {
            InteractionState::Idle => EngineMode::Idle,
            InteractionState::PendingHold { button, .. } => {
                EngineMode::PendingHold { button: *button }
            }
            InteractionState::GestureActive { button, .. } => {
                EngineMode::GestureActive { button: *button }
            }
            InteractionState::RingActive { button, .. } => {
                EngineMode::RingActive { button: *button }
            }
            InteractionState::ShiftActive { button, .. } => {
                EngineMode::ShiftActive { button: *button }
            }
            InteractionState::HoldFired { button } => EngineMode::HoldFired { button: *button },
        }
    }

    pub fn set_ring_hover_slice(&mut self, index: Option<usize>) -> Vec<WorkerCommand> {
        let haptics_enabled =
            self.config.haptics.enabled && self.config.haptics.ring_and_gesture_cues;
        if let InteractionState::RingActive {
            active_slice,
            pointer_override,
            items,
            ..
        } = &mut self.state
        {
            let bounded = index.filter(|&i| i < items.len());
            *pointer_override = true;
            let changed = *active_slice != bounded;
            *active_slice = bounded;
            if changed && bounded.is_some() && haptics_enabled {
                return vec![WorkerCommand::Haptic(HapticCue::RingSliceHover)];
            }
        }
        Vec::new()
    }

    pub fn set_paused(&mut self, paused: bool) -> Vec<WorkerCommand> {
        self.paused = paused;
        if paused {
            self.hwheel_acc = 0.0;
            self.smart_shift.reset_all();
            return self.cancel_active_interaction();
        }
        Vec::new()
    }

    pub fn update_config(&mut self, config: AppConfig) -> Vec<WorkerCommand> {
        let mut cmds = self.cancel_active_interaction();
        let prev_name = self.active_profile.name.clone();
        self.config = config;
        self.active_profile = self
            .matcher
            .resolve(&self.config, self.active_window.as_ref());
        self.hwheel_acc = 0.0;
        self.smart_shift.reset_all();
        if self.active_profile.name != prev_name {
            cmds.push(WorkerCommand::ProfileChanged(
                self.active_profile.name.clone(),
            ));
        }
        cmds
    }

    pub fn update_active_window(&mut self, window: Option<ActiveWindowInfo>) -> Option<String> {
        self.active_window = window;
        let resolved = self
            .matcher
            .resolve(&self.config, self.active_window.as_ref());
        if resolved.name != self.active_profile.name {
            let new_name = resolved.name.clone();
            self.active_profile = resolved;
            self.hwheel_acc = 0.0;
            Some(new_name)
        } else {
            self.active_profile = resolved;
            None
        }
    }

    pub fn handle_input(
        &mut self,
        event: RawInputEvent,
        now: Instant,
    ) -> (InterceptDecision, Vec<WorkerCommand>) {
        if let RawInputEvent::Move {
            cursor: Some(pos), ..
        } = event
        {
            self.last_cursor = Some(pos);
        }

        if self.paused {
            return (InterceptDecision::PassThrough, Vec::new());
        }

        match event {
            RawInputEvent::Button { button, pressed } => self.handle_button(button, pressed, now),
            RawInputEvent::Wheel { delta_x, delta_y } => self.handle_wheel(delta_x, delta_y, now),
            RawInputEvent::Move { dx, dy, .. } => self.handle_move(dx, dy),
        }
    }

    /// Returns the earliest one-shot deadline across pending holds, SmartShift inertia, and OSD hide.
    /// Returns `None` when completely idle so the worker sleeps with 0 Hz wakeups.
    pub fn next_timer_deadline(&self) -> Option<Instant> {
        if self.paused {
            return None;
        }

        let mut earliest: Option<Instant> = None;
        let mut push = |dl: Instant| {
            earliest = Some(match earliest {
                Some(cur) => cur.min(dl),
                None => dl,
            });
        };

        if let InteractionState::PendingHold {
            pressed_at,
            binding,
            progress_shown,
            ..
        } = &self.state
        {
            if binding.hold.is_some() {
                let effective_ms = binding
                    .hold_timeout_ms
                    .unwrap_or(self.config.hold_timeout_ms);
                let show_progress = matches!(binding.hold, Some(Action::TriggerActionsRing))
                    && effective_ms >= HOLD_PROGRESS_MIN_DURATION_MS
                    && !*progress_shown;
                if show_progress {
                    push(*pressed_at + Duration::from_millis(HOLD_PROGRESS_GRACE_MS));
                } else {
                    push(*pressed_at + Duration::from_millis(effective_ms));
                }
            }
        }

        if let Some(inertia) = &self.smart_shift.inertia {
            push(inertia.next_step_at);
        }

        if let Some(hide_at) = self.osd_hide_at {
            push(hide_at);
        }

        earliest
    }

    pub fn poll_timers(&mut self, now: Instant) -> Vec<WorkerCommand> {
        if self.paused {
            return Vec::new();
        }

        let mut cmds = Vec::new();

        // 1. SmartShift smooth inertia decay steps.
        if let Some(inertia) = self.smart_shift.inertia.as_mut() {
            if now >= inertia.next_step_at {
                let dir = inertia.dir;
                cmds.push(WorkerCommand::InjectWheel {
                    delta_x: 0,
                    delta_y: dir,
                });
                inertia.remaining_steps = inertia.remaining_steps.saturating_sub(1);
                if inertia.remaining_steps == 0 {
                    self.smart_shift.inertia = None;
                    self.smart_shift.free_spin_active = false;
                } else {
                    inertia.interval_ms = ((inertia.interval_ms as f32) * 1.35).round() as u64;
                    inertia.next_step_at = now + Duration::from_millis(inertia.interval_ms);
                }
            }
        }

        // 2. PendingHold grace progress indicator -> hold threshold expiration.
        enum HoldTimerAction {
            None,
            ShowProgress {
                origin_cursor: Option<CursorPos>,
                total_ms: u64,
                elapsed_ms: u64,
            },
            FireHold,
        }

        let hold_action = match &mut self.state {
            InteractionState::PendingHold {
                pressed_at,
                binding,
                origin_cursor,
                progress_shown,
                ..
            } if binding.hold.is_some() => {
                let effective_ms = binding
                    .hold_timeout_ms
                    .unwrap_or(self.config.hold_timeout_ms);
                let elapsed = now.duration_since(*pressed_at);
                if elapsed >= Duration::from_millis(effective_ms) {
                    HoldTimerAction::FireHold
                } else if matches!(binding.hold, Some(Action::TriggerActionsRing))
                    && effective_ms >= HOLD_PROGRESS_MIN_DURATION_MS
                    && !*progress_shown
                    && elapsed >= Duration::from_millis(HOLD_PROGRESS_GRACE_MS)
                {
                    *progress_shown = true;
                    HoldTimerAction::ShowProgress {
                        origin_cursor: self.last_cursor.or(*origin_cursor),
                        total_ms: effective_ms,
                        elapsed_ms: elapsed.as_millis() as u64,
                    }
                } else {
                    HoldTimerAction::None
                }
            }
            _ => HoldTimerAction::None,
        };

        match hold_action {
            HoldTimerAction::ShowProgress {
                origin_cursor,
                total_ms,
                elapsed_ms,
            } => {
                self.osd_hide_at = None;
                cmds.push(WorkerCommand::Ring(RingUiCommand::HoldProgress {
                    x: origin_cursor.map(|c| c.x),
                    y: origin_cursor.map(|c| c.y),
                    total_ms,
                    elapsed_ms,
                }));
            }
            HoldTimerAction::FireHold => {
                let prev = std::mem::replace(&mut self.state, InteractionState::Idle);
                if let InteractionState::PendingHold {
                    button,
                    binding,
                    origin_cursor,
                    tracker,
                    ..
                } = prev
                {
                    match binding.hold {
                        Some(Action::TriggerActionsRing) => {
                            let anchor = self.last_cursor.or(origin_cursor);
                            cmds.extend(
                                self.enter_ring_active(button, anchor, tracker, false, false),
                            );
                        }
                        Some(action) if action != Action::None => {
                            self.state = InteractionState::HoldFired { button };
                            cmds.push(WorkerCommand::Execute(action));
                        }
                        _ => {}
                    }
                }
            }
            HoldTimerAction::None => {}
        }

        // 3. Auto-hide transient OSD pill after 450 ms (never hides an active Ring/Progress).
        if let Some(hide_at) = self.osd_hide_at {
            if now >= hide_at {
                self.osd_hide_at = None;
                let overlay_busy = matches!(
                    self.state,
                    InteractionState::RingActive { .. }
                        | InteractionState::PendingHold {
                            progress_shown: true,
                            ..
                        }
                );
                if !overlay_busy {
                    cmds.push(WorkerCommand::Ring(RingUiCommand::Hide));
                }
            }
        }

        cmds
    }

    fn cancel_active_interaction(&mut self) -> Vec<WorkerCommand> {
        let had_osd = self.osd_hide_at.take().is_some();
        let prev = std::mem::replace(&mut self.state, InteractionState::Idle);
        match prev {
            InteractionState::RingActive { .. }
            | InteractionState::PendingHold {
                progress_shown: true,
                ..
            } => vec![WorkerCommand::Ring(RingUiCommand::Hide)],
            _ if had_osd => vec![WorkerCommand::Ring(RingUiCommand::Hide)],
            _ => Vec::new(),
        }
    }

    fn push_osd(
        &mut self,
        cmds: &mut Vec<WorkerCommand>,
        now: Instant,
        icon: &str,
        title: String,
        subtitle: Option<String>,
    ) {
        if !self.config.haptics.visual_osd {
            return;
        }
        let overlay_busy = matches!(
            self.state,
            InteractionState::RingActive { .. }
                | InteractionState::PendingHold {
                    progress_shown: true,
                    ..
                }
        );
        if overlay_busy {
            return;
        }
        self.osd_hide_at = Some(now + Duration::from_millis(OSD_DURATION_MS));
        cmds.push(WorkerCommand::Ring(RingUiCommand::Osd {
            icon: icon.to_string(),
            title,
            subtitle,
        }));
        cmds.push(WorkerCommand::TimerArmed);
    }

    fn push_ring_or_gesture_haptic(&self, cmds: &mut Vec<WorkerCommand>, cue: HapticCue) {
        if self.config.haptics.enabled && self.config.haptics.ring_and_gesture_cues {
            cmds.push(WorkerCommand::Haptic(cue));
        }
    }

    fn enter_ring_active(
        &mut self,
        button: MouseButton,
        origin_cursor: Option<CursorPos>,
        tracker: GestureTracker,
        toggle_mode: bool,
        ignore_initial_release: bool,
    ) -> Vec<WorkerCommand> {
        self.osd_hide_at = None;
        let items = self.config.actions_ring.clone();
        if items.is_empty() {
            self.state = InteractionState::HoldFired { button };
            return Vec::new();
        }

        let active_slice = tracker.resolve_ring_slice(self.config.ring_deadzone_px, items.len());
        let (dx, dy) = tracker.vector();
        let show_cmd = WorkerCommand::Ring(RingUiCommand::Show {
            x: origin_cursor.map(|c| c.x),
            y: origin_cursor.map(|c| c.y),
            toggle_mode,
            items: items.clone(),
        });

        self.state = InteractionState::RingActive {
            button,
            toggle_mode,
            ignore_initial_release,
            pointer_override: false,
            tracker,
            active_slice,
            last_emitted_vec: (dx, dy),
            items,
        };

        let mut cmds = vec![show_cmd];
        self.push_ring_or_gesture_haptic(&mut cmds, HapticCue::RingOpen);
        if active_slice.is_some() {
            cmds.push(WorkerCommand::Ring(RingUiCommand::Highlight {
                index: active_slice,
                dx,
                dy,
            }));
        }
        cmds
    }

    fn handle_button(
        &mut self,
        button: MouseButton,
        pressed: bool,
        now: Instant,
    ) -> (InterceptDecision, Vec<WorkerCommand>) {
        // Any physical button press immediately brakes active SmartShift inertia.
        if pressed && self.smart_shift.inertia.is_some() {
            self.smart_shift.brake();
        }

        // Handle chorded button presses/releases while Shift Layer is active.
        if let InteractionState::ShiftActive {
            button: shift_btn,
            binding,
            used_chord,
            swallowed_buttons,
        } = &mut self.state
        {
            if button != *shift_btn {
                if !pressed {
                    if let Some(pos) = swallowed_buttons.iter().position(|&b| b == button) {
                        swallowed_buttons.swap_remove(pos);
                        return (InterceptDecision::Swallow, Vec::new());
                    }
                    return (InterceptDecision::PassThrough, Vec::new());
                }

                if let Some(layer) = binding.shift_layer.as_ref() {
                    if let Some(action) = resolve_shift_button_action(layer, button) {
                        *used_chord = true;
                        swallowed_buttons.push(button);
                        let mut cmds = vec![WorkerCommand::Execute(action.clone())];
                        self.push_ring_or_gesture_haptic(&mut cmds, HapticCue::ShiftAction);
                        self.push_osd(
                            &mut cmds,
                            now,
                            "bolt",
                            action.to_string(),
                            Some("Shift".to_string()),
                        );
                        return (InterceptDecision::Swallow, cmds);
                    }
                }
                return (InterceptDecision::PassThrough, Vec::new());
            }
        }

        if !pressed {
            return self.handle_button_release(button, now);
        }

        // Click-to-open (toggle) Actions Ring interaction:
        // Left-click or re-clicking the trigger button confirms the highlighted slice
        // (or cancels in deadzone); Right-click always cancels cleanly.
        if let InteractionState::RingActive {
            button: ring_btn,
            toggle_mode: true,
            ..
        } = &self.state
        {
            let is_confirm = button == MouseButton::Left || button == *ring_btn;
            let is_cancel = button == MouseButton::Right;
            if is_confirm || is_cancel {
                let prev =
                    std::mem::replace(&mut self.state, InteractionState::HoldFired { button });
                let mut cmds = vec![WorkerCommand::Ring(RingUiCommand::Hide)];
                if is_confirm {
                    if let InteractionState::RingActive {
                        active_slice: Some(idx),
                        items,
                        ..
                    } = prev
                    {
                        if let Some(item) = items.get(idx) {
                            if item.action != Action::None {
                                cmds.push(WorkerCommand::Execute(item.action.clone()));
                                self.push_ring_or_gesture_haptic(
                                    &mut cmds,
                                    HapticCue::GestureConfirm,
                                );
                            }
                        }
                    }
                }
                return (InterceptDecision::Swallow, cmds);
            }
            return (InterceptDecision::PassThrough, Vec::new());
        }

        // If another interaction is already running, pass unrelated buttons through.
        if !matches!(self.state, InteractionState::Idle) {
            return (InterceptDecision::PassThrough, Vec::new());
        }

        let Some(binding) = self.active_profile.buttons.get(&button).cloned() else {
            return (InterceptDecision::PassThrough, Vec::new());
        };

        let has_hold = binding.hold.is_some();
        let has_gesture = binding.hold_gesture.is_some();
        let has_shift = binding.shift_layer.is_some();
        let tap_action = binding.tap.clone().filter(|a| *a != Action::None);

        // Explicit no-op override: pass through normally.
        if !has_hold && !has_gesture && !has_shift && tap_action.is_none() {
            return (InterceptDecision::PassThrough, Vec::new());
        }

        // Shift Layer modifier button.
        if has_shift {
            self.state = InteractionState::ShiftActive {
                button,
                binding,
                used_chord: false,
                swallowed_buttons: Vec::new(),
            };
            return (InterceptDecision::Swallow, Vec::new());
        }

        // Pure tap-only binding: execute immediately with zero hold latency.
        if !has_hold && !has_gesture {
            if matches!(tap_action, Some(Action::TriggerActionsRing)) {
                let cmds = self.enter_ring_active(
                    button,
                    self.last_cursor,
                    GestureTracker::default(),
                    true,
                    true,
                );
                return (InterceptDecision::Swallow, cmds);
            }
            self.state = InteractionState::HoldFired { button };
            return (
                InterceptDecision::Swallow,
                tap_action.into_iter().map(WorkerCommand::Execute).collect(),
            );
        }

        // Direct Actions Ring when neither `tap` nor an explicit per-button hold timeout is configured.
        if matches!(binding.hold, Some(Action::TriggerActionsRing))
            && tap_action.is_none()
            && binding.hold_timeout_ms.is_none()
        {
            let cmds = self.enter_ring_active(
                button,
                self.last_cursor,
                GestureTracker::default(),
                false,
                false,
            );
            return (InterceptDecision::Swallow, cmds);
        }

        let arm_timer = binding.hold.is_some();
        self.state = InteractionState::PendingHold {
            button,
            binding,
            pressed_at: now,
            origin_cursor: self.last_cursor,
            tracker: GestureTracker::default(),
            progress_shown: false,
        };
        let cmds = if arm_timer {
            vec![WorkerCommand::TimerArmed]
        } else {
            Vec::new()
        };
        (InterceptDecision::Swallow, cmds)
    }

    fn handle_button_release(
        &mut self,
        button: MouseButton,
        now: Instant,
    ) -> (InterceptDecision, Vec<WorkerCommand>) {
        // In click-to-open (toggle) Actions Ring mode, swallow the initial release of the
        // trigger button and keep the Ring open until the user clicks a slice or cancels.
        if let InteractionState::RingActive {
            button: ring_btn,
            toggle_mode: true,
            ignore_initial_release,
            ..
        } = &mut self.state
        {
            if *ring_btn == button && *ignore_initial_release {
                *ignore_initial_release = false;
                return (InterceptDecision::Swallow, Vec::new());
            }
            return (InterceptDecision::PassThrough, Vec::new());
        }

        let matches_active = match &self.state {
            InteractionState::PendingHold { button: b, .. }
            | InteractionState::GestureActive { button: b, .. }
            | InteractionState::RingActive { button: b, .. }
            | InteractionState::ShiftActive { button: b, .. }
            | InteractionState::HoldFired { button: b } => *b == button,
            InteractionState::Idle => false,
        };

        if !matches_active {
            return (InterceptDecision::PassThrough, Vec::new());
        }

        let prev = std::mem::replace(&mut self.state, InteractionState::Idle);
        match prev {
            InteractionState::PendingHold {
                binding,
                tracker,
                progress_shown,
                ..
            } => {
                let mut cmds = Vec::new();
                if progress_shown {
                    cmds.push(WorkerCommand::Ring(RingUiCommand::Hide));
                }
                if let Some(dir) = tracker.resolve_direction(self.config.gesture_threshold_px) {
                    if let Some(action) = resolve_gesture_action(&binding, dir) {
                        cmds.push(WorkerCommand::Execute(action.clone()));
                        self.push_ring_or_gesture_haptic(&mut cmds, HapticCue::GestureConfirm);
                        self.push_osd(
                            &mut cmds,
                            now,
                            gesture_icon(dir),
                            action.to_string(),
                            Some(gesture_label(dir).to_string()),
                        );
                        return (InterceptDecision::Swallow, cmds);
                    }
                }
                if let Some(tap) = binding.tap.filter(|a| *a != Action::None) {
                    if tap == Action::TriggerActionsRing {
                        cmds.extend(self.enter_ring_active(
                            button,
                            self.last_cursor,
                            GestureTracker::default(),
                            true,
                            false,
                        ));
                    } else {
                        cmds.push(WorkerCommand::Execute(tap));
                    }
                }
                (InterceptDecision::Swallow, cmds)
            }
            InteractionState::GestureActive {
                binding, tracker, ..
            } => {
                let mut cmds = Vec::new();
                if let Some(dir) = tracker.resolve_direction(self.config.gesture_threshold_px) {
                    if let Some(action) = resolve_gesture_action(&binding, dir) {
                        cmds.push(WorkerCommand::Execute(action.clone()));
                        self.push_ring_or_gesture_haptic(&mut cmds, HapticCue::GestureConfirm);
                        self.push_osd(
                            &mut cmds,
                            now,
                            gesture_icon(dir),
                            action.to_string(),
                            Some(gesture_label(dir).to_string()),
                        );
                    }
                }
                (InterceptDecision::Swallow, cmds)
            }
            InteractionState::RingActive {
                active_slice,
                items,
                ..
            } => {
                let mut cmds = vec![WorkerCommand::Ring(RingUiCommand::Hide)];
                if let Some(idx) = active_slice {
                    if let Some(item) = items.get(idx) {
                        if item.action != Action::None {
                            cmds.push(WorkerCommand::Execute(item.action.clone()));
                            self.push_ring_or_gesture_haptic(&mut cmds, HapticCue::GestureConfirm);
                        }
                    }
                }
                (InterceptDecision::Swallow, cmds)
            }
            InteractionState::ShiftActive {
                binding,
                used_chord,
                ..
            } => {
                if !used_chord {
                    if let Some(tap) = binding.tap.filter(|a| *a != Action::None) {
                        if tap == Action::TriggerActionsRing {
                            let cmds = self.enter_ring_active(
                                button,
                                self.last_cursor,
                                GestureTracker::default(),
                                true,
                                false,
                            );
                            return (InterceptDecision::Swallow, cmds);
                        }
                        return (
                            InterceptDecision::Swallow,
                            vec![WorkerCommand::Execute(tap)],
                        );
                    }
                }
                (InterceptDecision::Swallow, Vec::new())
            }
            InteractionState::HoldFired { .. } | InteractionState::Idle => {
                (InterceptDecision::Swallow, Vec::new())
            }
        }
    }

    fn handle_move(&mut self, dx: i32, dy: i32) -> (InterceptDecision, Vec<WorkerCommand>) {
        let threshold_px = self.config.gesture_threshold_px;
        let deadzone_px = self.config.ring_deadzone_px;
        let haptics_enabled =
            self.config.haptics.enabled && self.config.haptics.ring_and_gesture_cues;

        match &mut self.state {
            InteractionState::Idle
            | InteractionState::HoldFired { .. }
            | InteractionState::ShiftActive { .. } => (InterceptDecision::PassThrough, Vec::new()),
            InteractionState::PendingHold {
                button,
                binding,
                tracker,
                ..
            } => {
                if binding.hold_gesture.is_none() {
                    return (InterceptDecision::PassThrough, Vec::new());
                }

                tracker.push_delta(dx, dy);
                if tracker.resolve_direction(threshold_px).is_some() {
                    let b = *button;
                    let bind = binding.clone();
                    let trk = tracker.clone();
                    self.state = InteractionState::GestureActive {
                        button: b,
                        binding: bind,
                        tracker: trk,
                    };
                }
                (InterceptDecision::Swallow, Vec::new())
            }
            InteractionState::GestureActive { tracker, .. } => {
                tracker.push_delta(dx, dy);
                (InterceptDecision::Swallow, Vec::new())
            }
            InteractionState::RingActive {
                toggle_mode,
                pointer_override,
                tracker,
                active_slice,
                last_emitted_vec,
                items,
                ..
            } => {
                // In single-click toggle mode, pass mouse motion straight through so the OS
                // cursor moves at the mouse's exact native hardware DPI & sensitivity.
                let decision = if *toggle_mode {
                    InterceptDecision::PassThrough
                } else {
                    InterceptDecision::Swallow
                };
                if *pointer_override {
                    return (decision, Vec::new());
                }

                tracker.push_delta(dx, dy);
                let next_slice = tracker.resolve_ring_slice(deadzone_px, items.len());
                let (vx, vy) = tracker.vector();
                let moved = (vx - last_emitted_vec.0).hypot(vy - last_emitted_vec.1);
                let mut cmds = Vec::new();
                let slice_changed = next_slice != *active_slice;
                if slice_changed || moved >= 8.0 {
                    *active_slice = next_slice;
                    *last_emitted_vec = (vx, vy);
                    cmds.push(WorkerCommand::Ring(RingUiCommand::Highlight {
                        index: next_slice,
                        dx: vx,
                        dy: vy,
                    }));
                    if slice_changed && next_slice.is_some() && haptics_enabled {
                        cmds.push(WorkerCommand::Haptic(HapticCue::RingSliceHover));
                    }
                }
                (decision, cmds)
            }
        }
    }

    fn handle_wheel(
        &mut self,
        delta_x: i32,
        delta_y: i32,
        now: Instant,
    ) -> (InterceptDecision, Vec<WorkerCommand>) {
        // 1. Shift Layer intercepts vertical & horizontal scroll chords first.
        if let InteractionState::ShiftActive {
            binding,
            used_chord,
            ..
        } = &mut self.state
        {
            if let Some(layer) = binding.shift_layer.as_ref() {
                let maybe_action = if delta_y > 0 {
                    layer.wheel_up.as_ref()
                } else if delta_y < 0 {
                    layer.wheel_down.as_ref()
                } else if delta_x < 0 {
                    layer.hwheel_left.as_ref()
                } else if delta_x > 0 {
                    layer.hwheel_right.as_ref()
                } else {
                    None
                };

                if let Some(action) = maybe_action.filter(|a| **a != Action::None).cloned() {
                    *used_chord = true;
                    let mut cmds = vec![WorkerCommand::Execute(action.clone())];
                    self.push_ring_or_gesture_haptic(&mut cmds, HapticCue::ShiftAction);
                    self.push_osd(
                        &mut cmds,
                        now,
                        "bolt",
                        action.to_string(),
                        Some("Shift".to_string()),
                    );
                    return (InterceptDecision::Swallow, cmds);
                }
            }
        }

        // 2. Vertical wheel: SmartShift velocity acceleration + MagSpeed audio ticks (always PassThrough).
        if delta_y != 0 && delta_x == 0 {
            return self.handle_vertical_wheel(delta_y, now);
        }

        if delta_x == 0 {
            return (InterceptDecision::PassThrough, Vec::new());
        }

        // 3. Horizontal wheel (`HWHEEL`) remapping.
        let Some(wheel_cfg) = self.active_profile.horizontal_wheel.as_ref() else {
            return (InterceptDecision::PassThrough, Vec::new());
        };

        let left = wheel_cfg.left.as_ref().filter(|a| **a != Action::None);
        let right = wheel_cfg.right.as_ref().filter(|a| **a != Action::None);
        if left.is_none() && right.is_none() {
            return (InterceptDecision::PassThrough, Vec::new());
        }

        let signed = if wheel_cfg.invert { -delta_x } else { delta_x };
        let scaled = (signed as f32) * wheel_cfg.multiplier;
        if (self.hwheel_acc > 0.0 && scaled < 0.0) || (self.hwheel_acc < 0.0 && scaled > 0.0) {
            self.hwheel_acc = 0.0;
        }
        self.hwheel_acc += scaled;

        let threshold = wheel_cfg.threshold.max(1) as f32;
        let mut cmds = Vec::new();
        let mut fired = false;

        while self.hwheel_acc >= threshold {
            self.hwheel_acc -= threshold;
            if let Some(action) = right {
                cmds.push(WorkerCommand::Execute(action.clone()));
                fired = true;
            }
        }
        while self.hwheel_acc <= -threshold {
            self.hwheel_acc += threshold;
            if let Some(action) = left {
                cmds.push(WorkerCommand::Execute(action.clone()));
                fired = true;
            }
        }

        if fired && self.config.haptics.enabled && self.config.haptics.horizontal_wheel_ticks {
            cmds.push(WorkerCommand::Haptic(HapticCue::HWheelTick));
        }

        (InterceptDecision::Swallow, cmds)
    }

    fn handle_vertical_wheel(
        &mut self,
        delta_y: i32,
        now: Instant,
    ) -> (InterceptDecision, Vec<WorkerCommand>) {
        let dir = delta_y.signum();
        let mut cmds = Vec::new();

        // Opposite direction immediately brakes inertia and resets velocity.
        if self.smart_shift.last_dir != 0 && self.smart_shift.last_dir != dir {
            self.smart_shift.brake();
        }

        let inst_hz = match self.smart_shift.last_tick_at {
            Some(prev) => {
                let dt = now.duration_since(prev);
                if dt > Duration::from_millis(SMARTSHIFT_RESET_MS) {
                    self.smart_shift.free_spin_active = false;
                    self.smart_shift.smoothed_hz = 0.0;
                    1.0
                } else {
                    let secs = dt.as_secs_f32().max(0.004);
                    (delta_y.abs() as f32) / secs
                }
            }
            None => 1.0,
        };

        self.smart_shift.last_tick_at = Some(now);
        self.smart_shift.last_dir = dir;
        self.smart_shift.smoothed_hz = if self.smart_shift.smoothed_hz <= 0.01 {
            inst_hz
        } else {
            self.smart_shift.smoothed_hz * 0.45 + inst_hz * 0.55
        };

        let ss_cfg = self.config.smart_shift.clone();
        let threshold_hz = ss_cfg.velocity_threshold_hz.max(3.0);
        let speed_ratio = (self.smart_shift.smoothed_hz / (threshold_hz * 1.4)).clamp(0.0, 1.0);

        if ss_cfg.enabled && self.smart_shift.smoothed_hz >= threshold_hz {
            let just_engaged = !self.smart_shift.free_spin_active;
            self.smart_shift.free_spin_active = true;

            if just_engaged
                && self.config.haptics.enabled
                && self.config.haptics.vertical_wheel_ticks
            {
                cmds.push(WorkerCommand::Haptic(HapticCue::FreeSpinEngage));
            }

            let max_extra = ss_cfg.max_multiplier.saturating_sub(1) as i32;
            if max_extra > 0 {
                let ratio_steps = (self.smart_shift.smoothed_hz / threshold_hz).floor() as i32;
                let extra = ratio_steps.clamp(1, max_extra);
                cmds.push(WorkerCommand::InjectWheel {
                    delta_x: 0,
                    delta_y: dir * extra,
                });
            }

            if ss_cfg.inertia_enabled {
                self.smart_shift.inertia = Some(InertiaState {
                    dir,
                    remaining_steps: INERTIA_INITIAL_STEPS,
                    interval_ms: INERTIA_INITIAL_INTERVAL_MS,
                    next_step_at: now + Duration::from_millis(INERTIA_INITIAL_INTERVAL_MS),
                });
                cmds.push(WorkerCommand::TimerArmed);
            }
        } else {
            self.smart_shift.free_spin_active = false;
            if self.config.haptics.enabled && self.config.haptics.vertical_wheel_ticks {
                cmds.push(WorkerCommand::Haptic(HapticCue::WheelTick { speed_ratio }));
            }
        }

        (InterceptDecision::PassThrough, cmds)
    }
}

fn resolve_gesture_action(binding: &ButtonBinding, dir: GestureDirection) -> Option<Action> {
    let gestures = binding.hold_gesture.as_ref()?;
    let action = match dir {
        GestureDirection::Up => gestures.up.as_ref(),
        GestureDirection::Down => gestures.down.as_ref(),
        GestureDirection::Left => gestures.left.as_ref(),
        GestureDirection::Right => gestures.right.as_ref(),
    };
    action.filter(|a| **a != Action::None).cloned()
}

fn resolve_shift_button_action(layer: &ShiftLayerBindings, button: MouseButton) -> Option<Action> {
    let action = match button {
        MouseButton::Left => layer.left_click.as_ref(),
        MouseButton::Right => layer.right_click.as_ref(),
        MouseButton::Middle => layer.middle_click.as_ref(),
        _ => None,
    };
    action.filter(|a| **a != Action::None).cloned()
}

fn gesture_icon(dir: GestureDirection) -> &'static str {
    match dir {
        GestureDirection::Up | GestureDirection::Down => "window",
        GestureDirection::Left | GestureDirection::Right => "workspace",
    }
}

fn gesture_label(dir: GestureDirection) -> &'static str {
    match dir {
        GestureDirection::Up => "Gesture ↑",
        GestureDirection::Down => "Gesture ↓",
        GestureDirection::Left => "Gesture ←",
        GestureDirection::Right => "Gesture →",
    }
}

pub enum RuntimeControl {
    ReloadConfig(AppConfig),
    SetPaused(bool),
    SetRingHoverSlice(Option<usize>),
    PointerNudge,
    Shutdown,
}

pub trait EngineObserver: Send + Sync + 'static {
    fn on_ring_command(&self, cmd: RingUiCommand);
    fn on_profile_changed(&self, profile_name: &str);
    fn on_device_connected(&self, _connected: bool) {}
    fn on_action_executed(&self, _action: &Action) {}
}

pub struct NoopObserver;

impl EngineObserver for NoopObserver {
    fn on_ring_command(&self, _cmd: RingUiCommand) {}
    fn on_profile_changed(&self, _profile_name: &str) {}
}

/// Manages the non-blocking hook -> `CoreEngine` -> `crossbeam-channel` -> worker/injector/audio pipeline.
pub struct EngineRuntime {
    interceptor: Box<dyn InputInterceptor>,
    watcher: Box<dyn WindowWatcher>,
    control_tx: Sender<RuntimeControl>,
    worker: Option<JoinHandle<()>>,
}

impl EngineRuntime {
    pub fn start(
        config: AppConfig,
        mut interceptor: Box<dyn InputInterceptor>,
        injector: Box<dyn InputInjector>,
        mut watcher: Box<dyn WindowWatcher>,
        observer: Arc<dyn EngineObserver>,
    ) -> Result<Self, PlatformError> {
        let device_filter = config.device_filter.clone();
        let initial_haptics = config.haptics.clone();
        let engine = Arc::new(Mutex::new(CoreEngine::new(config)));
        let (worker_tx, worker_rx) = bounded::<WorkerCommand>(ENGINE_CHANNEL_CAPACITY);
        let (window_tx, window_rx) = bounded::<ActiveWindowInfo>(64);
        let (control_tx, control_rx) = bounded::<RuntimeControl>(32);

        // Start active window watcher (best-effort; falls back cleanly to Default profile if unsupported).
        if let Err(err) = watcher.start(window_tx) {
            tracing::warn!(%err, "active window watcher unavailable; using Default profile");
        }

        // Hook callback: strictly synchronous, zero I/O, short lock (< 1 µs), lock-free channel push.
        let engine_for_hook = Arc::clone(&engine);
        let worker_tx_for_hook = worker_tx.clone();
        let callback = Arc::new(move |ev: RawInputEvent| {
            let (decision, cmds) = match engine_for_hook.lock() {
                Ok(mut guard) => guard.handle_input(ev, Instant::now()),
                Err(_) => return InterceptDecision::PassThrough,
            };
            for cmd in cmds {
                if worker_tx_for_hook.try_send(cmd).is_err() {
                    tracing::warn!("engine worker channel full; dropped command");
                }
            }
            decision
        });

        let observer_conn = Arc::clone(&observer);
        interceptor.set_connection_callback(Arc::new(move |connected| {
            observer_conn.on_device_connected(connected);
        }));

        interceptor.start(&device_filter, callback)?;

        let engine_for_worker = Arc::clone(&engine);
        let worker_handle = thread::Builder::new()
            .name("openmouse-worker".to_string())
            .spawn(move || {
                let mut window_rx = window_rx;
                let audio = HapticAudioPlayer::start();
                let mut haptics_cfg = initial_haptics;

                let dispatch =
                    |cmd: WorkerCommand, haptics: &crate::core::config::HapticsConfig| match cmd {
                        WorkerCommand::Execute(action) => {
                            if let Err(err) = injector.execute(&action) {
                                tracing::error!(%err, %action, "failed to inject action");
                            } else {
                                observer.on_action_executed(&action);
                            }
                        }
                        WorkerCommand::InjectWheel { delta_x, delta_y } => {
                            if let Err(err) = injector.inject_wheel(delta_x, delta_y) {
                                tracing::error!(%err, delta_x, delta_y, "failed to inject wheel");
                            }
                        }
                        WorkerCommand::Haptic(cue) => {
                            audio.play(cue, haptics);
                        }
                        WorkerCommand::Ring(ring_cmd) => observer.on_ring_command(ring_cmd),
                        WorkerCommand::ProfileChanged(name) => observer.on_profile_changed(&name),
                        WorkerCommand::TimerArmed => {}
                    };

                loop {
                    let timer_rx = match engine_for_worker
                        .lock()
                        .ok()
                        .and_then(|g| g.next_timer_deadline())
                    {
                        Some(deadline) => at(deadline),
                        None => never(),
                    };

                    select! {
                        recv(worker_rx) -> msg => {
                            match msg {
                                Ok(WorkerCommand::TimerArmed) => {
                                    // Re-evaluate `next_timer_deadline()` on next loop iteration.
                                }
                                Ok(cmd) => dispatch(cmd, &haptics_cfg),
                                Err(_) => break,
                            }
                        }
                        recv(window_rx) -> msg => {
                            match msg {
                                Ok(win) => {
                                    let changed = engine_for_worker
                                        .lock()
                                        .ok()
                                        .and_then(|mut g| g.update_active_window(Some(win)));
                                    if let Some(name) = changed {
                                        tracing::info!(profile = %name, "switched active profile");
                                        observer.on_profile_changed(&name);
                                    }
                                }
                                Err(_) => {
                                    window_rx = never();
                                }
                            }
                        }
                        recv(control_rx) -> msg => {
                            match msg {
                                Ok(RuntimeControl::ReloadConfig(cfg)) => {
                                    haptics_cfg = cfg.haptics.clone();
                                    let cmds = engine_for_worker
                                        .lock()
                                        .map(|mut g| g.update_config(cfg))
                                        .unwrap_or_default();
                                    for cmd in cmds {
                                        dispatch(cmd, &haptics_cfg);
                                    }
                                }
                                Ok(RuntimeControl::SetPaused(paused)) => {
                                    let cmds = engine_for_worker
                                        .lock()
                                        .map(|mut g| g.set_paused(paused))
                                        .unwrap_or_default();
                                    for cmd in cmds {
                                        dispatch(cmd, &haptics_cfg);
                                    }
                                }
                                Ok(RuntimeControl::SetRingHoverSlice(idx)) => {
                                    let cmds = engine_for_worker
                                        .lock()
                                        .map(|mut g| g.set_ring_hover_slice(idx))
                                        .unwrap_or_default();
                                    for cmd in cmds {
                                        dispatch(cmd, &haptics_cfg);
                                    }
                                }
                                Ok(RuntimeControl::PointerNudge) => {
                                    if let Err(err) = injector.inject_pointer_nudge() {
                                        tracing::debug!(%err, "pointer nudge skipped");
                                    }
                                }
                                Ok(RuntimeControl::Shutdown) | Err(_) => break,
                            }
                        }
                        recv(timer_rx) -> _ => {
                            let cmds = engine_for_worker
                                .lock()
                                .map(|mut g| g.poll_timers(Instant::now()))
                                .unwrap_or_default();
                            for cmd in cmds {
                                dispatch(cmd, &haptics_cfg);
                            }
                        }
                    }
                }
            })
            .map_err(PlatformError::Io)?;

        Ok(Self {
            interceptor,
            watcher,
            control_tx,
            worker: Some(worker_handle),
        })
    }

    pub fn reload_config(&self, config: AppConfig) {
        let _ = self.control_tx.send(RuntimeControl::ReloadConfig(config));
    }

    pub fn set_paused(&self, paused: bool) {
        let _ = self.control_tx.send(RuntimeControl::SetPaused(paused));
    }

    pub fn set_ring_hover_slice(&self, index: Option<usize>) {
        let _ = self
            .control_tx
            .try_send(RuntimeControl::SetRingHoverSlice(index));
    }

    pub fn nudge_pointer(&self) {
        let _ = self.control_tx.try_send(RuntimeControl::PointerNudge);
    }

    pub fn stop(&mut self) {
        let _ = self.interceptor.stop();
        let _ = self.watcher.stop();
        let _ = self.control_tx.send(RuntimeControl::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for EngineRuntime {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::actions::{
        KeyCode, KeyCombo, MediaAction, Modifier, MouseClickAction, SystemAction,
    };

    fn config_with_quiet_haptics() -> AppConfig {
        let mut cfg = AppConfig::default_spk7858();
        cfg.haptics.enabled = false;
        cfg.haptics.visual_osd = false;
        cfg
    }

    #[test]
    fn side_back_tap_vs_four_way_gestures() {
        let mut engine = CoreEngine::new(config_with_quiet_haptics());
        let t0 = Instant::now();

        // Short tap below threshold (< 40px) triggers BrowserBack.
        let (d1, c1) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::SideBack,
                pressed: true,
            },
            t0,
        );
        assert_eq!(d1, InterceptDecision::Swallow);
        assert!(c1.is_empty());

        let (dm, _) = engine.handle_input(
            RawInputEvent::Move {
                dx: 12,
                dy: -10,
                cursor: None,
            },
            t0 + Duration::from_millis(30),
        );
        assert_eq!(dm, InterceptDecision::Swallow);

        let (d2, c2) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::SideBack,
                pressed: false,
            },
            t0 + Duration::from_millis(60),
        );
        assert_eq!(d2, InterceptDecision::Swallow);
        assert_eq!(
            c2,
            vec![WorkerCommand::Execute(Action::System(
                SystemAction::BrowserBack
            ))]
        );

        // Hold + drag UP (>= 40px) triggers MaximizeWindow without firing tap.
        let t1 = t0 + Duration::from_millis(100);
        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::SideBack,
                pressed: true,
            },
            t1,
        );
        engine.handle_input(
            RawInputEvent::Move {
                dx: 5,
                dy: -45,
                cursor: None,
            },
            t1 + Duration::from_millis(20),
        );
        assert_eq!(
            engine.mode(),
            EngineMode::GestureActive {
                button: MouseButton::SideBack
            }
        );
        let (_, c_up) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::SideBack,
                pressed: false,
            },
            t1 + Duration::from_millis(40),
        );
        assert_eq!(
            c_up,
            vec![WorkerCommand::Execute(Action::System(
                SystemAction::MaximizeWindow
            ))]
        );

        // Hold + drag LEFT triggers PrevWorkspace.
        let t2 = t1 + Duration::from_millis(100);
        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::SideBack,
                pressed: true,
            },
            t2,
        );
        engine.handle_input(
            RawInputEvent::Move {
                dx: -42,
                dy: 0,
                cursor: None,
            },
            t2 + Duration::from_millis(10),
        );
        let (_, c_left) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::SideBack,
                pressed: false,
            },
            t2 + Duration::from_millis(20),
        );
        assert_eq!(
            c_left,
            vec![WorkerCommand::Execute(Action::System(
                SystemAction::PrevWorkspace
            ))]
        );
    }

    #[test]
    fn actions_ring_selects_slice_and_cancels_in_deadzone() {
        let mut cfg = config_with_quiet_haptics();
        cfg.profiles[0].buttons.insert(
            MouseButton::Extra,
            ButtonBinding {
                tap: None,
                hold: Some(Action::TriggerActionsRing),
                hold_gesture: None,
                shift_layer: None,
                hold_timeout_ms: None,
            },
        );
        let mut engine = CoreEngine::new(cfg);
        let t0 = Instant::now();

        // Direct hold-only ring button opens immediately.
        let (d_press, c_press) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Extra,
                pressed: true,
            },
            t0,
        );
        assert_eq!(d_press, InterceptDecision::Swallow);
        assert!(matches!(
            c_press.as_slice(),
            [WorkerCommand::Ring(RingUiCommand::Show { items, .. })] if items.len() == 4
        ));

        // Move right (+50, 0) -> highlights slice 1 ("Paste" -> Ctrl+V).
        let (d_move, c_move) = engine.handle_input(
            RawInputEvent::Move {
                dx: 50,
                dy: 0,
                cursor: None,
            },
            t0 + Duration::from_millis(15),
        );
        assert_eq!(d_move, InterceptDecision::Swallow);
        assert!(matches!(
            c_move.as_slice(),
            [WorkerCommand::Ring(RingUiCommand::Highlight {
                index: Some(1),
                ..
            })]
        ));

        // Release -> Hide + execute Ctrl+V.
        let (_, c_rel) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Extra,
                pressed: false,
            },
            t0 + Duration::from_millis(30),
        );
        assert_eq!(
            c_rel,
            vec![
                WorkerCommand::Ring(RingUiCommand::Hide),
                WorkerCommand::Execute(Action::KeyCombo(KeyCombo {
                    modifiers: vec![Modifier::Ctrl],
                    key: KeyCode::Char('V'),
                }))
            ]
        );

        // Open again and release inside deadzone -> Hide only, no action.
        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Extra,
                pressed: true,
            },
            t0 + Duration::from_millis(50),
        );
        engine.handle_input(
            RawInputEvent::Move {
                dx: 5,
                dy: 5,
                cursor: None,
            },
            t0 + Duration::from_millis(60),
        );
        let (_, c_cancel) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Extra,
                pressed: false,
            },
            t0 + Duration::from_millis(70),
        );
        assert_eq!(c_cancel, vec![WorkerCommand::Ring(RingUiCommand::Hide)]);
    }

    #[test]
    fn horizontal_wheel_handles_invert_threshold_multiplier_and_profile_switch() {
        let mut cfg = config_with_quiet_haptics();
        let hw = cfg.profiles[0].horizontal_wheel.as_mut().unwrap();
        hw.invert = true;
        hw.threshold = 2;
        hw.multiplier = 1.0;

        let mut engine = CoreEngine::new(cfg);
        let t0 = Instant::now();

        let (d1, c1) = engine.handle_input(
            RawInputEvent::Wheel {
                delta_x: 1,
                delta_y: 0,
            },
            t0,
        );
        assert_eq!(d1, InterceptDecision::Swallow);
        assert!(c1.is_empty());

        let (_, c2) = engine.handle_input(
            RawInputEvent::Wheel {
                delta_x: 1,
                delta_y: 0,
            },
            t0 + Duration::from_millis(10),
        );
        assert_eq!(
            c2,
            vec![WorkerCommand::Execute(Action::Media(
                MediaAction::VolumeDown
            ))]
        );

        let changed = engine.update_active_window(Some(ActiveWindowInfo {
            process_name: "firefox".to_string(),
            app_id: Some("org.mozilla.firefox".to_string()),
            title: None,
        }));
        assert_eq!(changed.as_deref(), Some("Browser"));

        let (_, c_tab) = engine.handle_input(
            RawInputEvent::Wheel {
                delta_x: 1,
                delta_y: 0,
            },
            t0 + Duration::from_millis(20),
        );
        assert_eq!(
            c_tab,
            vec![WorkerCommand::Execute(Action::KeyCombo(KeyCombo {
                modifiers: vec![Modifier::Ctrl],
                key: KeyCode::Tab,
            }))]
        );
    }

    #[test]
    fn pause_passes_events_through_and_hides_open_ring() {
        let mut cfg = config_with_quiet_haptics();
        cfg.profiles[0].buttons.insert(
            MouseButton::Extra,
            ButtonBinding {
                tap: None,
                hold: Some(Action::TriggerActionsRing),
                hold_gesture: None,
                shift_layer: None,
                hold_timeout_ms: None,
            },
        );
        let mut engine = CoreEngine::new(cfg);
        let t0 = Instant::now();

        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Extra,
                pressed: true,
            },
            t0,
        );
        let pause_cmds = engine.set_paused(true);
        assert_eq!(pause_cmds, vec![WorkerCommand::Ring(RingUiCommand::Hide)]);

        let (d, cmds) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::SideBack,
                pressed: true,
            },
            t0 + Duration::from_millis(10),
        );
        assert_eq!(d, InterceptDecision::PassThrough);
        assert!(cmds.is_empty());
    }

    fn config_with_middle_hold(timeout_ms: u64) -> AppConfig {
        let mut cfg = config_with_quiet_haptics();
        cfg.profiles[0].buttons.insert(
            MouseButton::Middle,
            ButtonBinding {
                tap: Some(Action::MouseClick(MouseClickAction::MiddleClick)),
                hold: Some(Action::TriggerActionsRing),
                hold_gesture: None,
                shift_layer: None,
                hold_timeout_ms: Some(timeout_ms),
            },
        );
        cfg
    }

    #[test]
    fn single_click_middle_opens_toggle_ring_and_selects_or_cancels() {
        let mut engine = CoreEngine::new(config_with_quiet_haptics());
        let t0 = Instant::now();

        // 1. Single click (press + release) Middle opens Ring immediately and keeps it open.
        let (d_down, c_down) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: true,
            },
            t0,
        );
        assert_eq!(d_down, InterceptDecision::Swallow);
        assert!(matches!(
            c_down.as_slice(),
            [WorkerCommand::Ring(RingUiCommand::Show { items, .. })] if items.len() == 4
        ));

        let (d_up, c_up) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: false,
            },
            t0 + Duration::from_millis(60),
        );
        assert_eq!(d_up, InterceptDecision::Swallow);
        assert!(c_up.is_empty());

        // Move right -> passes movement through at native mouse DPI and highlights slice 1 (Paste / Ctrl+V).
        let (d_mv, c_mv) = engine.handle_input(
            RawInputEvent::Move {
                dx: 60,
                dy: 0,
                cursor: None,
            },
            t0 + Duration::from_millis(100),
        );
        assert_eq!(d_mv, InterceptDecision::PassThrough);
        assert!(matches!(
            c_mv.as_slice(),
            [WorkerCommand::Ring(RingUiCommand::Highlight {
                index: Some(1),
                ..
            })]
        ));

        // Pointer-driven UI hover sync can override active slice directly (e.g. slice 2 = PrintScreen).
        assert!(engine.set_ring_hover_slice(Some(2)).is_empty());

        // Left click confirms pointer-selected slice, hides Ring, executes PrintScreen, and swallows Left release.
        let (d_confirm, c_confirm) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Left,
                pressed: true,
            },
            t0 + Duration::from_millis(140),
        );
        assert_eq!(d_confirm, InterceptDecision::Swallow);
        assert_eq!(
            c_confirm,
            vec![
                WorkerCommand::Ring(RingUiCommand::Hide),
                WorkerCommand::Execute(Action::KeyCombo(KeyCombo {
                    modifiers: vec![],
                    key: KeyCode::PrintScreen,
                })),
            ]
        );
        let (d_confirm_up, c_confirm_up) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Left,
                pressed: false,
            },
            t0 + Duration::from_millis(180),
        );
        assert_eq!(d_confirm_up, InterceptDecision::Swallow);
        assert!(c_confirm_up.is_empty());

        // 2. Open again -> Right-click cancels cleanly without executing a slice.
        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: true,
            },
            t0 + Duration::from_millis(250),
        );
        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: false,
            },
            t0 + Duration::from_millis(280),
        );
        engine.handle_input(
            RawInputEvent::Move {
                dx: 60,
                dy: 0,
                cursor: None,
            },
            t0 + Duration::from_millis(310),
        );
        let (d_cancel, c_cancel) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Right,
                pressed: true,
            },
            t0 + Duration::from_millis(340),
        );
        assert_eq!(d_cancel, InterceptDecision::Swallow);
        assert_eq!(c_cancel, vec![WorkerCommand::Ring(RingUiCommand::Hide)]);
        let (d_cancel_up, _) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Right,
                pressed: false,
            },
            t0 + Duration::from_millis(370),
        );
        assert_eq!(d_cancel_up, InterceptDecision::Swallow);

        // 3. Open again -> click in center deadzone cancels cleanly.
        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: true,
            },
            t0 + Duration::from_millis(450),
        );
        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: false,
            },
            t0 + Duration::from_millis(480),
        );
        let (_, c_deadzone) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: true,
            },
            t0 + Duration::from_millis(520),
        );
        assert_eq!(c_deadzone, vec![WorkerCommand::Ring(RingUiCommand::Hide)]);
    }

    #[test]
    fn middle_button_shows_progress_after_grace_and_opens_ring_at_2s() {
        let mut engine = CoreEngine::new(config_with_middle_hold(2000));
        let t0 = Instant::now();

        // Quick tap (< 180ms) -> MiddleClick with zero overlay flash.
        let (d_down, c_down) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: true,
            },
            t0,
        );
        assert_eq!(d_down, InterceptDecision::Swallow);
        assert_eq!(c_down, vec![WorkerCommand::TimerArmed]);
        assert!(engine
            .poll_timers(t0 + Duration::from_millis(100))
            .is_empty());

        let (_, c_tap) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: false,
            },
            t0 + Duration::from_millis(120),
        );
        assert_eq!(
            c_tap,
            vec![WorkerCommand::Execute(Action::MouseClick(
                MouseClickAction::MiddleClick
            ))]
        );
        assert!(engine.next_timer_deadline().is_none());

        // Hold >= 180ms shows HoldProgress, then >= 2000ms opens Actions Ring.
        let t1 = t0 + Duration::from_millis(500);
        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: true,
            },
            t1,
        );
        let c_prog = engine.poll_timers(t1 + Duration::from_millis(190));
        assert!(matches!(
            c_prog.as_slice(),
            [WorkerCommand::Ring(RingUiCommand::HoldProgress {
                total_ms: 2000,
                ..
            })]
        ));

        let c_open = engine.poll_timers(t1 + Duration::from_millis(2000));
        assert!(matches!(
            c_open.as_slice(),
            [WorkerCommand::Ring(RingUiCommand::Show { items, .. })] if items.len() == 4
        ));
    }

    #[test]
    fn shift_layer_chords_wheel_and_middle_click_while_preserving_tap() {
        let mut engine = CoreEngine::new(config_with_quiet_haptics());
        let t0 = Instant::now();

        // Plain tap on SideForward fires BrowserForward.
        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::SideForward,
                pressed: true,
            },
            t0,
        );
        let (_, c_tap) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::SideForward,
                pressed: false,
            },
            t0 + Duration::from_millis(50),
        );
        assert_eq!(
            c_tap,
            vec![WorkerCommand::Execute(Action::System(
                SystemAction::BrowserForward
            ))]
        );

        // Hold SideForward + scroll up -> Ctrl+Equal (Zoom In), release does NOT fire tap.
        let t1 = t0 + Duration::from_millis(100);
        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::SideForward,
                pressed: true,
            },
            t1,
        );
        let (d_zoom, c_zoom) = engine.handle_input(
            RawInputEvent::Wheel {
                delta_x: 0,
                delta_y: 1,
            },
            t1 + Duration::from_millis(20),
        );
        assert_eq!(d_zoom, InterceptDecision::Swallow);
        assert_eq!(
            c_zoom,
            vec![WorkerCommand::Execute(Action::KeyCombo(KeyCombo {
                modifiers: vec![Modifier::Ctrl],
                key: KeyCode::Equal,
            }))]
        );

        // Middle click while holding Shift -> Ctrl+0 (Reset Zoom).
        let (d_mid, c_mid) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: true,
            },
            t1 + Duration::from_millis(30),
        );
        assert_eq!(d_mid, InterceptDecision::Swallow);
        assert_eq!(
            c_mid,
            vec![WorkerCommand::Execute(Action::KeyCombo(KeyCombo {
                modifiers: vec![Modifier::Ctrl],
                key: KeyCode::Digit('0'),
            }))]
        );
        let (d_mid_up, _) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: false,
            },
            t1 + Duration::from_millis(40),
        );
        assert_eq!(d_mid_up, InterceptDecision::Swallow);

        let (_, c_rel) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::SideForward,
                pressed: false,
            },
            t1 + Duration::from_millis(60),
        );
        assert!(c_rel.is_empty());
    }

    #[test]
    fn smart_shift_accelerates_fast_scroll_decays_inertia_and_brakes_on_reverse() {
        let mut cfg = AppConfig::default_spk7858();
        cfg.haptics.visual_osd = false;
        let mut engine = CoreEngine::new(cfg);
        let t0 = Instant::now();

        // Slow scroll: PassThrough + single WheelTick haptic, no extra InjectWheel.
        let (d1, c1) = engine.handle_input(
            RawInputEvent::Wheel {
                delta_x: 0,
                delta_y: -1,
            },
            t0,
        );
        assert_eq!(d1, InterceptDecision::PassThrough);
        assert!(c1
            .iter()
            .any(|c| matches!(c, WorkerCommand::Haptic(HapticCue::WheelTick { .. }))));
        assert!(!c1
            .iter()
            .any(|c| matches!(c, WorkerCommand::InjectWheel { .. })));

        // Rapid flick ticks (25ms apart -> ~40 Hz >> 9 Hz threshold) -> engages Free-Spin + InjectWheel + Inertia.
        let (_, c2) = engine.handle_input(
            RawInputEvent::Wheel {
                delta_x: 0,
                delta_y: -1,
            },
            t0 + Duration::from_millis(25),
        );
        assert!(c2
            .iter()
            .any(|c| matches!(c, WorkerCommand::Haptic(HapticCue::FreeSpinEngage))));
        assert!(c2
            .iter()
            .any(|c| matches!(c, WorkerCommand::InjectWheel { delta_y, .. } if *delta_y < 0)));
        assert!(engine.next_timer_deadline().is_some());

        // Inertia step fires when deadline passes.
        let c_inertia = engine.poll_timers(t0 + Duration::from_millis(80));
        assert!(c_inertia
            .iter()
            .any(|c| matches!(c, WorkerCommand::InjectWheel { delta_y: -1, .. })));

        // Opposite scroll direction brakes inertia immediately.
        engine.handle_input(
            RawInputEvent::Wheel {
                delta_x: 0,
                delta_y: 1,
            },
            t0 + Duration::from_millis(90),
        );
        assert!(engine.next_timer_deadline().is_none());
    }

    #[test]
    fn runtime_disarms_disconnected_window_channel_and_fires_hold_timer() {
        use crate::platform::InputCallback;
        use std::sync::atomic::{AtomicBool, Ordering};

        struct StubInterceptor {
            cb: Arc<Mutex<Option<InputCallback>>>,
        }
        impl InputInterceptor for StubInterceptor {
            fn start(
                &mut self,
                _filter: &str,
                callback: InputCallback,
            ) -> Result<(), PlatformError> {
                *self.cb.lock().unwrap() = Some(callback);
                Ok(())
            }
            fn stop(&mut self) -> Result<(), PlatformError> {
                *self.cb.lock().unwrap() = None;
                Ok(())
            }
        }

        struct StubInjector;
        impl InputInjector for StubInjector {
            fn execute(&self, _action: &Action) -> Result<(), PlatformError> {
                Ok(())
            }
        }

        struct DroppingWatcher;
        impl WindowWatcher for DroppingWatcher {
            fn start(&mut self, _tx: Sender<ActiveWindowInfo>) -> Result<(), PlatformError> {
                Ok(())
            }
            fn current_window(&self) -> Result<Option<ActiveWindowInfo>, PlatformError> {
                Ok(None)
            }
            fn stop(&mut self) -> Result<(), PlatformError> {
                Ok(())
            }
        }

        struct FlagObserver(Arc<AtomicBool>);
        impl EngineObserver for FlagObserver {
            fn on_ring_command(&self, cmd: RingUiCommand) {
                if matches!(cmd, RingUiCommand::Show { .. }) {
                    self.0.store(true, Ordering::SeqCst);
                }
            }
            fn on_profile_changed(&self, _name: &str) {}
        }

        let cfg = config_with_middle_hold(60);

        let cb_slot = Arc::new(Mutex::new(None));
        let ring_shown = Arc::new(AtomicBool::new(false));
        let mut rt = EngineRuntime::start(
            cfg,
            Box::new(StubInterceptor {
                cb: Arc::clone(&cb_slot),
            }),
            Box::new(StubInjector),
            Box::new(DroppingWatcher),
            Arc::new(FlagObserver(Arc::clone(&ring_shown))),
        )
        .unwrap();

        let cb = cb_slot.lock().unwrap().as_ref().unwrap().clone();
        assert_eq!(
            cb(RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: true,
            }),
            InterceptDecision::Swallow
        );
        thread::sleep(Duration::from_millis(120));
        assert!(ring_shown.load(Ordering::SeqCst));
        rt.stop();
    }

    #[test]
    fn tap_only_and_non_ring_hold_buttons_follow_exact_semantics() {
        let mut cfg = config_with_quiet_haptics();
        cfg.profiles[0].buttons.insert(
            MouseButton::Extra,
            ButtonBinding {
                tap: Some(Action::Media(MediaAction::VolumeMute)),
                hold: None,
                hold_gesture: None,
                shift_layer: None,
                hold_timeout_ms: None,
            },
        );
        cfg.profiles[0].buttons.insert(
            MouseButton::Right,
            ButtonBinding {
                tap: Some(Action::MouseClick(MouseClickAction::RightClick)),
                hold: Some(Action::System(SystemAction::LaunchTerminal)),
                hold_gesture: None,
                shift_layer: None,
                hold_timeout_ms: Some(150),
            },
        );
        let mut engine = CoreEngine::new(cfg);
        let t0 = Instant::now();

        // Tap-only button fires immediately on press, swallows release without duplicate.
        let (d_p, c_p) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Extra,
                pressed: true,
            },
            t0,
        );
        assert_eq!(d_p, InterceptDecision::Swallow);
        assert_eq!(
            c_p,
            vec![WorkerCommand::Execute(Action::Media(
                MediaAction::VolumeMute
            ))]
        );
        let (d_r, c_r) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Extra,
                pressed: false,
            },
            t0 + Duration::from_millis(20),
        );
        assert_eq!(d_r, InterceptDecision::Swallow);
        assert!(c_r.is_empty());

        // Non-ring hold button: quick release -> tap; hold >= 150ms -> hold fires once, release ignored.
        let t1 = t0 + Duration::from_millis(50);
        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Right,
                pressed: true,
            },
            t1,
        );
        let (_, c_quick) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Right,
                pressed: false,
            },
            t1 + Duration::from_millis(80),
        );
        assert_eq!(
            c_quick,
            vec![WorkerCommand::Execute(Action::MouseClick(
                MouseClickAction::RightClick
            ))]
        );

        let t2 = t1 + Duration::from_millis(200);
        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Right,
                pressed: true,
            },
            t2,
        );
        let c_hold = engine.poll_timers(t2 + Duration::from_millis(150));
        assert_eq!(
            c_hold,
            vec![WorkerCommand::Execute(Action::System(
                SystemAction::LaunchTerminal
            ))]
        );
        let (_, c_after) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Right,
                pressed: false,
            },
            t2 + Duration::from_millis(250),
        );
        assert!(c_after.is_empty());
    }

    #[test]
    fn middle_release_during_hold_progress_hides_overlay_and_fires_tap() {
        let mut engine = CoreEngine::new(config_with_middle_hold(2000));
        let t0 = Instant::now();

        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: true,
            },
            t0,
        );
        let c_prog = engine.poll_timers(t0 + Duration::from_millis(200));
        assert!(matches!(
            c_prog.as_slice(),
            [WorkerCommand::Ring(RingUiCommand::HoldProgress { .. })]
        ));

        // Release at 900ms (after progress shown, before 2000ms threshold) -> Hide + MiddleClick.
        let (_, c_rel) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Middle,
                pressed: false,
            },
            t0 + Duration::from_millis(900),
        );
        assert_eq!(
            c_rel,
            vec![
                WorkerCommand::Ring(RingUiCommand::Hide),
                WorkerCommand::Execute(Action::MouseClick(MouseClickAction::MiddleClick)),
            ]
        );
    }

    #[test]
    fn haptics_and_osd_emit_cues_and_osd_auto_hides_cleanly() {
        let mut cfg = AppConfig::default_spk7858();
        cfg.haptics.visual_osd = true;
        let mut engine = CoreEngine::new(cfg);
        let t0 = Instant::now();

        // Fast vertical scroll (SmartShift Free-Spin) must NEVER emit an on-screen OSD popup.
        let mut scroll_t = t0;
        for _ in 0..5 {
            scroll_t += Duration::from_millis(25);
            let (_, scmds) = engine.handle_input(
                RawInputEvent::Wheel {
                    delta_x: 0,
                    delta_y: -1,
                },
                scroll_t,
            );
            assert!(
                !scmds
                    .iter()
                    .any(|c| matches!(c, WorkerCommand::Ring(RingUiCommand::Osd { .. }))),
                "scrolling must never pop up an OSD label"
            );
        }

        // Gesture emits Execute + GestureConfirm haptic + OSD + TimerArmed when visual_osd is enabled.
        let t_g = scroll_t + Duration::from_millis(300);
        engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::SideBack,
                pressed: true,
            },
            t_g,
        );
        engine.handle_input(
            RawInputEvent::Move {
                dx: 0,
                dy: -50,
                cursor: None,
            },
            t_g + Duration::from_millis(10),
        );
        let (_, c_gest) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::SideBack,
                pressed: false,
            },
            t_g + Duration::from_millis(30),
        );
        assert!(c_gest
            .iter()
            .any(|c| matches!(c, WorkerCommand::Haptic(HapticCue::GestureConfirm))));
        assert!(c_gest
            .iter()
            .any(|c| matches!(c, WorkerCommand::Ring(RingUiCommand::Osd { .. }))));
        assert!(engine.next_timer_deadline().is_some());

        // After 450ms OSD auto-hides and timer disarms back to None (0 Hz idle).
        let c_hide = engine.poll_timers(t_g + Duration::from_millis(500));
        assert_eq!(c_hide, vec![WorkerCommand::Ring(RingUiCommand::Hide)]);
        assert!(engine.next_timer_deadline().is_none());
    }

    #[test]
    fn smart_shift_decays_all_inertia_steps_and_button_press_brakes_immediately() {
        let mut cfg = AppConfig::default_spk7858();
        cfg.haptics.visual_osd = false;
        let mut engine = CoreEngine::new(cfg);
        let t0 = Instant::now();

        engine.handle_input(
            RawInputEvent::Wheel {
                delta_x: 0,
                delta_y: 1,
            },
            t0,
        );
        engine.handle_input(
            RawInputEvent::Wheel {
                delta_x: 0,
                delta_y: 1,
            },
            t0 + Duration::from_millis(20),
        );

        // Drain all 5 decaying inertia steps deterministically.
        let mut now = t0 + Duration::from_millis(20);
        let mut injected_steps = 0;
        while let Some(dl) = engine.next_timer_deadline() {
            now = dl;
            let cmds = engine.poll_timers(now);
            for cmd in cmds {
                if matches!(cmd, WorkerCommand::InjectWheel { delta_y: 1, .. }) {
                    injected_steps += 1;
                }
            }
            assert!(injected_steps <= 10, "inertia must terminate");
        }
        assert_eq!(injected_steps, 5);
        assert!(engine.next_timer_deadline().is_none());

        // Trigger inertia again, then press Left button -> instant brake.
        let t2 = now + Duration::from_millis(500);
        engine.handle_input(
            RawInputEvent::Wheel {
                delta_x: 0,
                delta_y: -1,
            },
            t2,
        );
        engine.handle_input(
            RawInputEvent::Wheel {
                delta_x: 0,
                delta_y: -1,
            },
            t2 + Duration::from_millis(20),
        );
        assert!(engine.next_timer_deadline().is_some());
        let (d_click, _) = engine.handle_input(
            RawInputEvent::Button {
                button: MouseButton::Left,
                pressed: true,
            },
            t2 + Duration::from_millis(30),
        );
        assert_eq!(d_click, InterceptDecision::PassThrough);
        assert!(engine.next_timer_deadline().is_none());
    }

    #[test]
    fn hwheel_multiplier_and_direction_reversal_reset_accumulator() {
        let mut cfg = config_with_quiet_haptics();
        let hw = cfg.profiles[0].horizontal_wheel.as_mut().unwrap();
        hw.threshold = 2;
        hw.multiplier = 1.5;

        let mut engine = CoreEngine::new(cfg);
        let t0 = Instant::now();

        // First right tick: acc = +1.5 (< 2)
        let (_, c1) = engine.handle_input(
            RawInputEvent::Wheel {
                delta_x: 1,
                delta_y: 0,
            },
            t0,
        );
        assert!(c1.is_empty());

        // Reverse left tick resets +1.5 -> 0 then adds -1.5 (< 2)
        let (_, c2) = engine.handle_input(
            RawInputEvent::Wheel {
                delta_x: -1,
                delta_y: 0,
            },
            t0 + Duration::from_millis(10),
        );
        assert!(c2.is_empty());

        // Second left tick: acc = -3.0 -> fires VolumeDown once, residual -1.0
        let (_, c3) = engine.handle_input(
            RawInputEvent::Wheel {
                delta_x: -1,
                delta_y: 0,
            },
            t0 + Duration::from_millis(20),
        );
        assert_eq!(
            c3,
            vec![WorkerCommand::Execute(Action::Media(
                MediaAction::VolumeDown
            ))]
        );
    }
}
