use std::f32::consts::TAU;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use crossbeam_channel::{bounded, RecvTimeoutError, Sender};

use crate::core::config::{HapticTheme, HapticsConfig};

const AUDIO_QUEUE_CAP: usize = 64;
const IDLE_SUSPEND_MS: u64 = 2500;
const MAX_ACTIVE_VOICES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HapticCue {
    /// Vertical scroll detent click; `speed_ratio` in `0.0..=1.0` pitches up and softens as velocity rises.
    WheelTick { speed_ratio: f32 },
    /// Horizontal wheel (`HWHEEL`) detent click.
    HWheelTick,
    /// Actions Ring slice hover transition.
    RingSliceHover,
    /// Actions Ring opened / hold threshold reached.
    RingOpen,
    /// 4-way mouse gesture confirmed.
    GestureConfirm,
    /// Software SmartShift disengaged ratchet into free-spin.
    FreeSpinEngage,
    /// Shift Layer chorded action executed.
    ShiftAction,
}

/// Pure mathematical PCM synthesizer (mono `f32` in `[-1.0, 1.0]`, zero external audio files).
pub fn synthesize_cue(
    cue: HapticCue,
    theme: HapticTheme,
    volume: f32,
    sample_rate: u32,
) -> Vec<f32> {
    let vol = volume.clamp(0.0, 1.0);
    if vol <= 0.001 || sample_rate == 0 {
        return Vec::new();
    }

    let sr = sample_rate as f32;
    match cue {
        HapticCue::WheelTick { speed_ratio } => {
            let sr_clamped = speed_ratio.clamp(0.0, 1.0);
            let gain = vol * (0.42 - 0.16 * sr_clamped);
            match theme {
                HapticTheme::Taptic => {
                    let f0 = 185.0 + 95.0 * sr_clamped;
                    let f1 = 1280.0 + 420.0 * sr_clamped;
                    synth_thock(sr, 13.0 - 4.0 * sr_clamped, f0, f1, 0.24, gain)
                }
                HapticTheme::Mechanical => {
                    let f0 = 360.0 + 160.0 * sr_clamped;
                    let f1 = 2100.0 + 600.0 * sr_clamped;
                    synth_thock(sr, 11.0 - 3.0 * sr_clamped, f0, f1, 0.55, gain)
                }
                HapticTheme::Digital => {
                    let f0 = 660.0 + 260.0 * sr_clamped;
                    synth_pluck(sr, 14.0 - 4.0 * sr_clamped, f0, gain * 0.78)
                }
            }
        }
        HapticCue::HWheelTick => {
            let gain = vol * 0.52;
            match theme {
                HapticTheme::Taptic => synth_thock(sr, 15.0, 230.0, 1500.0, 0.28, gain),
                HapticTheme::Mechanical => synth_thock(sr, 12.0, 440.0, 2400.0, 0.52, gain),
                HapticTheme::Digital => synth_pluck(sr, 16.0, 820.0, gain * 0.8),
            }
        }
        HapticCue::RingSliceHover => {
            let gain = vol * 0.36;
            match theme {
                HapticTheme::Taptic => synth_thock(sr, 9.0, 290.0, 1750.0, 0.22, gain),
                HapticTheme::Mechanical => synth_thock(sr, 8.0, 520.0, 2600.0, 0.45, gain),
                HapticTheme::Digital => synth_pluck(sr, 11.0, 980.0, gain * 0.75),
            }
        }
        HapticCue::RingOpen => {
            let gain = vol * 0.60;
            match theme {
                HapticTheme::Taptic => synth_double_pulse(sr, 12.0, 22.0, 220.0, 330.0, gain),
                HapticTheme::Mechanical => synth_double_pulse(sr, 10.0, 20.0, 480.0, 740.0, gain),
                HapticTheme::Digital => {
                    synth_double_pulse(sr, 14.0, 24.0, 660.0, 990.0, gain * 0.85)
                }
            }
        }
        HapticCue::GestureConfirm => {
            let gain = vol * 0.55;
            match theme {
                HapticTheme::Taptic => synth_thock(sr, 20.0, 155.0, 980.0, 0.20, gain),
                HapticTheme::Mechanical => synth_thock(sr, 16.0, 320.0, 1850.0, 0.42, gain),
                HapticTheme::Digital => synth_pluck(sr, 20.0, 580.0, gain * 0.85),
            }
        }
        HapticCue::FreeSpinEngage => {
            let gain = vol * 0.45;
            match theme {
                HapticTheme::Taptic => synth_sweep(sr, 26.0, 280.0, 620.0, gain * 0.75),
                HapticTheme::Mechanical => synth_sweep(sr, 22.0, 520.0, 1250.0, gain * 0.75),
                HapticTheme::Digital => synth_sweep(sr, 24.0, 740.0, 1380.0, gain * 0.65),
            }
        }
        HapticCue::ShiftAction => {
            let gain = vol * 0.46;
            match theme {
                HapticTheme::Taptic => synth_thock(sr, 11.0, 310.0, 1650.0, 0.25, gain),
                HapticTheme::Mechanical => synth_thock(sr, 10.0, 560.0, 2500.0, 0.48, gain),
                HapticTheme::Digital => synth_pluck(sr, 13.0, 880.0, gain * 0.8),
            }
        }
    }
}

fn synth_thock(
    sr: f32,
    duration_ms: f32,
    body_hz: f32,
    click_hz: f32,
    click_mix: f32,
    gain: f32,
) -> Vec<f32> {
    let len = ((sr * duration_ms / 1000.0).round() as usize).max(16);
    let mut out = Vec::with_capacity(len);
    let attack_samples = (sr * 0.0008).max(4.0);
    let body_decay = 5.2 / (len as f32);
    let click_decay = 16.0 / (len as f32);

    for i in 0..len {
        let t = (i as f32) / sr;
        let attack = ((i as f32) / attack_samples).min(1.0);
        let fade_out = if i + 16 >= len {
            ((len - 1 - i) as f32) / 16.0
        } else {
            1.0
        };
        let body = (TAU * body_hz * t).sin() * (-(i as f32) * body_decay).exp();
        let click = (TAU * click_hz * t).sin() * (-(i as f32) * click_decay).exp();
        let sample = ((1.0 - click_mix) * body + click_mix * click) * attack * fade_out * gain;
        out.push(sample.clamp(-1.0, 1.0));
    }
    out
}

fn synth_pluck(sr: f32, duration_ms: f32, freq_hz: f32, gain: f32) -> Vec<f32> {
    let len = ((sr * duration_ms / 1000.0).round() as usize).max(16);
    let mut out = Vec::with_capacity(len);
    let attack_samples = (sr * 0.0012).max(4.0);
    let decay = 5.5 / (len as f32);

    for i in 0..len {
        let t = (i as f32) / sr;
        let attack = ((i as f32) / attack_samples).min(1.0);
        let fade_out = if i + 16 >= len {
            ((len - 1 - i) as f32) / 16.0
        } else {
            1.0
        };
        let fund = (TAU * freq_hz * t).sin();
        let harm = 0.22 * (TAU * freq_hz * 2.0 * t).sin();
        let env = (-(i as f32) * decay).exp() * attack * fade_out;
        out.push(((fund + harm) * env * gain).clamp(-1.0, 1.0));
    }
    out
}

fn synth_double_pulse(
    sr: f32,
    pulse_ms: f32,
    gap_ms: f32,
    freq1: f32,
    freq2: f32,
    gain: f32,
) -> Vec<f32> {
    let first = synth_pluck(sr, pulse_ms, freq1, gain * 0.8);
    let gap = (sr * gap_ms / 1000.0).round() as usize;
    let second = synth_pluck(sr, pulse_ms * 1.35, freq2, gain);
    let mut out = Vec::with_capacity(first.len() + gap + second.len());
    out.extend_from_slice(&first);
    out.resize(first.len() + gap, 0.0);
    out.extend_from_slice(&second);
    out
}

fn synth_sweep(sr: f32, duration_ms: f32, start_hz: f32, end_hz: f32, gain: f32) -> Vec<f32> {
    let len = ((sr * duration_ms / 1000.0).round() as usize).max(16);
    let mut out = Vec::with_capacity(len);
    let mut phase = 0.0f32;
    let inv_len = 1.0 / (len as f32);

    for i in 0..len {
        let p = (i as f32) * inv_len;
        let freq = start_hz + (end_hz - start_hz) * p;
        phase += TAU * freq / sr;
        // Smooth Hann-like envelope.
        let env = (std::f32::consts::PI * p).sin().powf(1.3);
        out.push((phase.sin() * env * gain).clamp(-1.0, 1.0));
    }
    out
}

struct ActiveVoice {
    samples: Vec<f32>,
    cursor: usize,
}

#[derive(Default)]
struct VoiceMixer {
    voices: Vec<ActiveVoice>,
}

impl VoiceMixer {
    fn push(&mut self, samples: Vec<f32>) {
        if samples.is_empty() {
            return;
        }
        if self.voices.len() >= MAX_ACTIVE_VOICES {
            self.voices.remove(0);
        }
        self.voices.push(ActiveVoice { samples, cursor: 0 });
    }

    fn next_mono(&mut self) -> f32 {
        let mut sum = 0.0f32;
        let mut i = 0;
        while i < self.voices.len() {
            let v = &mut self.voices[i];
            if v.cursor < v.samples.len() {
                sum += v.samples[v.cursor];
                v.cursor += 1;
                i += 1;
            } else {
                self.voices.swap_remove(i);
            }
        }
        sum.clamp(-1.0, 1.0)
    }
}

enum AudioCommand {
    Play {
        cue: HapticCue,
        theme: HapticTheme,
        volume: f32,
    },
    Shutdown,
}

/// Low-latency audio haptic player that drops its OS audio stream after 2.5s of silence
/// so idle CPU usage stays at 0.00% with zero open PipeWire/WASAPI streams.
pub struct HapticAudioPlayer {
    tx: Sender<AudioCommand>,
    worker: Option<JoinHandle<()>>,
}

impl HapticAudioPlayer {
    pub fn start() -> Self {
        let (tx, rx) = bounded::<AudioCommand>(AUDIO_QUEUE_CAP);

        let worker = thread::Builder::new()
            .name("openmouse-audio".to_string())
            .spawn(move || {
                let mixer = Arc::new(Mutex::new(VoiceMixer::default()));
                let mut active_stream: Option<(Stream, u32)> = None;

                loop {
                    let cmd = if active_stream.is_some() {
                        match rx.recv_timeout(Duration::from_millis(IDLE_SUSPEND_MS)) {
                            Ok(c) => c,
                            Err(RecvTimeoutError::Timeout) => {
                                // Drop stream after idle window -> 0% CPU and zero open audio channels.
                                active_stream = None;
                                if let Ok(mut g) = mixer.lock() {
                                    g.voices.clear();
                                }
                                continue;
                            }
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match rx.recv() {
                            Ok(c) => c,
                            Err(_) => break,
                        }
                    };

                    match cmd {
                        AudioCommand::Play { cue, theme, volume } => {
                            if active_stream.is_none() {
                                match open_output_stream(Arc::clone(&mixer)) {
                                    Ok(pair) => active_stream = Some(pair),
                                    Err(err) => {
                                        tracing::debug!(%err, "audio output unavailable for haptic cue");
                                        continue;
                                    }
                                }
                            }

                            if let Some((_, sample_rate)) = &active_stream {
                                let pcm = synthesize_cue(cue, theme, volume, *sample_rate);
                                if let Ok(mut g) = mixer.lock() {
                                    g.push(pcm);
                                }
                            }
                        }
                        AudioCommand::Shutdown => break,
                    }
                }
            })
            .ok();

        Self { tx, worker }
    }

    pub fn play(&self, cue: HapticCue, cfg: &HapticsConfig) {
        if !cfg.enabled || cfg.volume <= 0.001 {
            return;
        }
        let _ = self.tx.try_send(AudioCommand::Play {
            cue,
            theme: cfg.theme,
            volume: cfg.volume,
        });
    }

    pub fn play_direct(&self, cue: HapticCue, theme: HapticTheme, volume: f32) {
        let _ = self.tx.try_send(AudioCommand::Play { cue, theme, volume });
    }
}

impl Drop for HapticAudioPlayer {
    fn drop(&mut self) {
        let _ = self.tx.send(AudioCommand::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn open_output_stream(mixer: Arc<Mutex<VoiceMixer>>) -> Result<(Stream, u32), String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "no default audio output device".to_string())?;
    let supported = device
        .default_output_config()
        .map_err(|e| format!("default_output_config failed: {e}"))?;

    let sample_rate = supported.sample_rate();
    let channels = supported.channels() as usize;
    let sample_format = supported.sample_format();
    let config: StreamConfig = supported.into();

    let err_fn = |err| {
        tracing::debug!(%err, "cpal output stream error");
    };

    let stream = match sample_format {
        SampleFormat::F32 => device
            .build_output_stream(
                config,
                move |data: &mut [f32], _| {
                    if let Ok(mut guard) = mixer.try_lock() {
                        for frame in data.chunks_mut(channels.max(1)) {
                            let s = guard.next_mono();
                            for ch in frame.iter_mut() {
                                *ch = s;
                            }
                        }
                    } else {
                        data.fill(0.0);
                    }
                },
                err_fn,
                None,
            )
            .map_err(|e| format!("build_output_stream(f32) failed: {e}"))?,
        SampleFormat::I16 => device
            .build_output_stream(
                config,
                move |data: &mut [i16], _| {
                    if let Ok(mut guard) = mixer.try_lock() {
                        for frame in data.chunks_mut(channels.max(1)) {
                            let s = (guard.next_mono() * (i16::MAX as f32)) as i16;
                            for ch in frame.iter_mut() {
                                *ch = s;
                            }
                        }
                    } else {
                        data.fill(0);
                    }
                },
                err_fn,
                None,
            )
            .map_err(|e| format!("build_output_stream(i16) failed: {e}"))?,
        SampleFormat::U16 => device
            .build_output_stream(
                config,
                move |data: &mut [u16], _| {
                    if let Ok(mut guard) = mixer.try_lock() {
                        for frame in data.chunks_mut(channels.max(1)) {
                            let s = ((guard.next_mono() * 0.5 + 0.5) * (u16::MAX as f32)) as u16;
                            for ch in frame.iter_mut() {
                                *ch = s;
                            }
                        }
                    } else {
                        data.fill(u16::MAX / 2);
                    }
                },
                err_fn,
                None,
            )
            .map_err(|e| format!("build_output_stream(u16) failed: {e}"))?,
        other => {
            return Err(format!("unsupported audio sample format: {other:?}"));
        }
    };

    stream
        .play()
        .map_err(|e| format!("cpal stream play failed: {e}"))?;
    Ok((stream, sample_rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthesizes_bounded_finite_pcm_for_all_themes_and_cues() {
        let cues = [
            HapticCue::WheelTick { speed_ratio: 0.0 },
            HapticCue::WheelTick { speed_ratio: 0.5 },
            HapticCue::WheelTick { speed_ratio: 1.0 },
            HapticCue::HWheelTick,
            HapticCue::RingSliceHover,
            HapticCue::RingOpen,
            HapticCue::GestureConfirm,
            HapticCue::FreeSpinEngage,
            HapticCue::ShiftAction,
        ];
        let themes = [
            HapticTheme::Taptic,
            HapticTheme::Mechanical,
            HapticTheme::Digital,
        ];

        for theme in themes {
            for cue in cues {
                let pcm = synthesize_cue(cue, theme, 0.5, 48_000);
                assert!(!pcm.is_empty());
                assert!(pcm
                    .iter()
                    .all(|s| s.is_finite() && (-1.0..=1.0).contains(s)));
                assert!(pcm.last().copied().unwrap().abs() < 0.05);
            }
        }
    }

    #[test]
    fn wheel_tick_shortens_and_softens_at_higher_speed_ratio() {
        let slow = synthesize_cue(
            HapticCue::WheelTick { speed_ratio: 0.0 },
            HapticTheme::Taptic,
            0.6,
            48_000,
        );
        let fast = synthesize_cue(
            HapticCue::WheelTick { speed_ratio: 1.0 },
            HapticTheme::Taptic,
            0.6,
            48_000,
        );
        assert!(fast.len() < slow.len());
        let slow_peak = slow.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        let fast_peak = fast.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(fast_peak < slow_peak);
    }

    #[test]
    fn zero_volume_negative_volume_and_zero_sample_rate_are_safe() {
        assert!(synthesize_cue(HapticCue::HWheelTick, HapticTheme::Taptic, 0.0, 48_000).is_empty());
        assert!(
            synthesize_cue(HapticCue::HWheelTick, HapticTheme::Taptic, -0.5, 48_000).is_empty()
        );
        assert!(synthesize_cue(HapticCue::HWheelTick, HapticTheme::Taptic, 0.5, 0).is_empty());

        let loud = synthesize_cue(HapticCue::RingOpen, HapticTheme::Mechanical, 5.0, 44_100);
        assert!(!loud.is_empty());
        assert!(loud.iter().all(|s| (-1.0..=1.0).contains(s)));
    }

    #[test]
    fn voice_mixer_clips_safely_evicts_excess_and_drains_to_silence() {
        let mut mixer = VoiceMixer::default();
        mixer.push(Vec::new());
        assert!(mixer.voices.is_empty());

        for _ in 0..(MAX_ACTIVE_VOICES + 4) {
            mixer.push(vec![0.8, 0.4]);
        }
        assert_eq!(mixer.voices.len(), MAX_ACTIVE_VOICES);

        let s1 = mixer.next_mono();
        let s2 = mixer.next_mono();
        let s3 = mixer.next_mono();
        let s4 = mixer.next_mono();
        assert_eq!(s1, 1.0);
        assert_eq!(s2, 1.0);
        assert_eq!(s3, 0.0);
        assert_eq!(s4, 0.0);
        assert!(mixer.voices.is_empty());
    }

    #[test]
    fn audio_player_ignores_disabled_config_and_drops_cleanly() {
        let player = HapticAudioPlayer::start();
        let disabled = HapticsConfig {
            enabled: false,
            ..Default::default()
        };
        player.play(HapticCue::HWheelTick, &disabled);
        drop(player);
    }
}
