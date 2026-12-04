//! Pure, hardware-free software PWM and animation state machine.

use std::f64::consts::TAU;
use std::time::Duration;

/// PWM timing configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PwmConfig {
    /// Target carrier frequency in Hz (default: 100 Hz).
    pub hz: u32,
    /// Discrete sub-slots per carrier period (default: 10, giving 1 ms steps at 100 Hz).
    pub slots: u32,
}

impl Default for PwmConfig {
    fn default() -> Self {
        Self { hz: 100, slots: 10 }
    }
}

impl PwmConfig {
    pub fn new(hz: u32, slots: u32) -> Self {
        Self {
            hz: hz.clamp(10, 500),
            slots: slots.clamp(2, 100),
        }
    }

    pub fn step_duration(self) -> Duration {
        let total_steps_per_sec = u64::from(self.hz) * u64::from(self.slots);
        let nanos = 1_000_000_000u64 / total_steps_per_sec.max(1);
        Duration::from_nanos(nanos)
    }
}

/// Pure LED animation effect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Effect {
    /// Constant dimmed duty cycle across all channels (`0.0..=1.0`).
    Solid { duty: f64 },
    /// Smooth cosine breathing across all channels.
    Breathe { period_ms: u64 },
    /// Phase-shifted traveling cosine wave across channels.
    Wave { period_ms: u64, phase_step: f64 },
    /// Two-channel color mix: channel 0 = warm (orange), channel 1 = cool (white).
    /// `warmth` is `0.0` (pure white) to `1.0` (pure orange).
    Mix {
        warmth: f64,
        breathe_period_ms: Option<u64>,
    },
}

/// A state change emitted only when a channel flips between off and on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelWrite {
    pub channel: usize,
    pub on: bool,
}

fn clamp_unit(val: f64) -> f64 {
    if val.is_nan() {
        0.0
    } else {
        val.clamp(0.0, 1.0)
    }
}

fn cosine_breathe(elapsed_ms: f64, period_ms: u64, phase_cycles: f64) -> f64 {
    let period = (period_ms.max(1)) as f64;
    let angle = TAU * ((elapsed_ms / period) - phase_cycles);
    clamp_unit(0.5 - 0.5 * angle.cos())
}

/// Compute per-channel target duty cycles (`0.0..=1.0`) at `elapsed_ms`.
pub fn duties_at(effect: &Effect, elapsed_ms: f64, channels: usize) -> Vec<f64> {
    match *effect {
        Effect::Solid { duty } => vec![clamp_unit(duty); channels],
        Effect::Breathe { period_ms } => {
            let level = cosine_breathe(elapsed_ms, period_ms, 0.0);
            vec![level; channels]
        }
        Effect::Wave {
            period_ms,
            phase_step,
        } => (0..channels)
            .map(|i| cosine_breathe(elapsed_ms, period_ms, (i as f64) * phase_step))
            .collect(),
        Effect::Mix {
            warmth,
            breathe_period_ms,
        } => {
            let w = clamp_unit(warmth);
            let scale = match breathe_period_ms {
                Some(period_ms) => cosine_breathe(elapsed_ms, period_ms, 0.0),
                None => 1.0,
            };
            let mut out = vec![0.0; channels];
            if !out.is_empty() {
                out[0] = clamp_unit(w * scale);
            }
            if out.len() > 1 {
                out[1] = clamp_unit((1.0 - w) * scale);
            }
            out
        }
    }
}

/// Stateful PWM scheduler that suppresses redundant consecutive writes.
#[derive(Debug, Clone)]
pub struct PwmScheduler {
    config: PwmConfig,
    last_state: Vec<Option<bool>>,
}

impl PwmScheduler {
    pub fn new(channels: usize, config: PwmConfig) -> Self {
        Self {
            config,
            last_state: vec![None; channels],
        }
    }

    pub const fn config(&self) -> PwmConfig {
        self.config
    }

    /// Advance one PWM sub-slot (`0..config.slots`) and return only channels
    /// whose on/off output changed since the previous tick.
    pub fn tick(&mut self, effect: &Effect, elapsed_ms: f64, slot: u32) -> Vec<ChannelWrite> {
        let channels = self.last_state.len();
        let duties = duties_at(effect, elapsed_ms, channels);
        let slot_wrapped = slot % self.config.slots;
        let threshold = (f64::from(slot_wrapped) + 0.5) / f64::from(self.config.slots);

        let mut writes = Vec::new();
        for (idx, duty) in duties.into_iter().enumerate() {
            let on = duty >= threshold && duty > 0.0;
            if self.last_state[idx] != Some(on) {
                self.last_state[idx] = Some(on);
                writes.push(ChannelWrite { channel: idx, on });
            }
        }
        writes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_clamps_and_computes_step_duration() {
        let cfg = PwmConfig::new(100, 10);
        assert_eq!(cfg.step_duration(), Duration::from_millis(1));

        let clamped_low = PwmConfig::new(1, 1);
        assert_eq!(clamped_low.hz, 10);
        assert_eq!(clamped_low.slots, 2);

        let clamped_high = PwmConfig::new(9999, 500);
        assert_eq!(clamped_high.hz, 500);
        assert_eq!(clamped_high.slots, 100);
    }

    #[test]
    fn solid_duty_produces_exact_on_slot_count() {
        let cfg = PwmConfig::new(100, 10);
        let mut sched = PwmScheduler::new(1, cfg);
        let effect = Effect::Solid { duty: 0.3 };

        let mut current = false;
        let mut on_slots = 0u32;
        for slot in 0..cfg.slots {
            for w in sched.tick(&effect, 0.0, slot) {
                current = w.on;
            }
            if current {
                on_slots += 1;
            }
        }
        assert_eq!(on_slots, 3);
    }

    #[test]
    fn suppresses_redundant_writes_on_constant_0_and_100() {
        let cfg = PwmConfig::new(100, 10);
        let mut sched = PwmScheduler::new(2, cfg);

        let first = sched.tick(&Effect::Solid { duty: 1.0 }, 0.0, 0);
        assert_eq!(
            first,
            vec![
                ChannelWrite {
                    channel: 0,
                    on: true
                },
                ChannelWrite {
                    channel: 1,
                    on: true
                }
            ]
        );
        for slot in 1..cfg.slots {
            assert!(
                sched
                    .tick(&Effect::Solid { duty: 1.0 }, 0.0, slot)
                    .is_empty()
            );
        }

        let off_first = sched.tick(&Effect::Solid { duty: 0.0 }, 0.0, 0);
        assert_eq!(off_first.len(), 2);
        assert!(off_first.iter().all(|w| !w.on));
        for slot in 1..cfg.slots {
            assert!(
                sched
                    .tick(&Effect::Solid { duty: 0.0 }, 0.0, slot)
                    .is_empty()
            );
        }
    }

    #[test]
    fn breathe_reaches_zero_at_start_and_one_at_half_period() {
        let effect = Effect::Breathe { period_ms: 2000 };
        let d0 = duties_at(&effect, 0.0, 1)[0];
        let d_half = duties_at(&effect, 1000.0, 1)[0];
        let d_full = duties_at(&effect, 2000.0, 1)[0];
        assert!(d0 < 1e-6);
        assert!((d_half - 1.0).abs() < 1e-6);
        assert!(d_full < 1e-6);
    }

    #[test]
    fn wave_offsets_channels_by_phase_step() {
        let effect = Effect::Wave {
            period_ms: 1000,
            phase_step: 0.25,
        };
        // At t = 250ms (0.25 cycles):
        // ch0: phase 0.25 -> 0.5
        // ch1: phase 0.00 -> 0.0
        // ch2: phase -0.25 -> 0.5
        // ch3: phase -0.50 -> 1.0
        let d = duties_at(&effect, 250.0, 4);
        assert!((d[0] - 0.5).abs() < 1e-6);
        assert!(d[1] < 1e-6);
        assert!((d[2] - 0.5).abs() < 1e-6);
        assert!((d[3] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn mix_blends_warm_and_cool_channels_and_clamps_nan() {
        let cool = duties_at(
            &Effect::Mix {
                warmth: 0.0,
                breathe_period_ms: None,
            },
            0.0,
            2,
        );
        assert_eq!(cool, vec![0.0, 1.0]);

        let warm = duties_at(
            &Effect::Mix {
                warmth: 1.0,
                breathe_period_ms: None,
            },
            0.0,
            2,
        );
        assert_eq!(warm, vec![1.0, 0.0]);

        let mid = duties_at(
            &Effect::Mix {
                warmth: 0.5,
                breathe_period_ms: Some(2000),
            },
            1000.0,
            2,
        );
        assert!((mid[0] - 0.5).abs() < 1e-6);
        assert!((mid[1] - 0.5).abs() < 1e-6);

        let nan_safe = duties_at(&Effect::Solid { duty: f64::NAN }, 0.0, 1);
        assert_eq!(nan_safe, vec![0.0]);
    }
}
