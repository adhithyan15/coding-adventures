//! Noise Gate / Downward Expander with hysteresis, attack/hold/release state
//! machine, attenuation floor/range dB, and optional external sidechain (`DAW05`).

use crate::error::{
    db_to_linear, flush_denormal_unchecked, linear_to_db_floored, ms_to_samples,
    time_constant_coeff, validate_channels, validate_mutable_audio_block,
    validate_positive_nonzero, validate_range, validate_sample_rate, validate_sidechain_block,
    EqDynamicsError, MAX_ATTACK_MS, MAX_GATE_FLOOR_DB, MAX_HOLD_MS, MAX_HYSTERESIS_DB, MAX_RATIO,
    MAX_RELEASE_MS, MIN_GAIN_DB, MIN_GATE_FLOOR_DB, MIN_HYSTERESIS_DB, MIN_RATIO,
    MIN_THRESHOLD_DB,
};

/// Operational phase of a [`NoiseGate`] detector channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GateState {
    /// Gate is attenuated according to the downward expansion ratio and floor.
    #[default]
    Closed,
    /// Signal exceeded `threshold_db`; gate is open with hold counter refreshed.
    Open,
    /// Signal dropped below `threshold_db - hysteresis_db`; holding open until `hold_ms` elapses.
    Hold,
}

/// Configuration for [`NoiseGate`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoiseGateConfig {
    /// Open threshold in dBFS (`[-120.0, 0.0]`).
    pub threshold_db: f64,
    /// Downward expansion ratio below threshold (`1.0..=100.0`; `0.0` rejected as `ZeroDivision`).
    pub ratio: f64,
    /// Hysteresis in dB (`0.0..=24.0`): close threshold is `threshold_db - hysteresis_db`.
    pub hysteresis_db: f64,
    /// Attack time in ms (`0.0..=5000.0`) when opening.
    pub attack_ms: f64,
    /// Minimum hold duration in ms (`0.0..=10000.0`) before closing.
    pub hold_ms: f64,
    /// Release time in ms (`0.0..=10000.0`) when closing.
    pub release_ms: f64,
    /// Maximum attenuation floor / range in dB (`[-120.0, 0.0]`).
    pub floor_db: f64,
    /// Link detector across all channels (`true` = shared max-linked gate).
    pub link_channels: bool,
}

impl Default for NoiseGateConfig {
    fn default() -> Self {
        Self {
            threshold_db: -40.0,
            ratio: 10.0,
            hysteresis_db: 4.0,
            attack_ms: 1.0,
            hold_ms: 50.0,
            release_ms: 100.0,
            floor_db: -80.0,
            link_channels: true,
        }
    }
}

/// Telemetry emitted by [`NoiseGate::process_block`] / [`NoiseGate::process_block_with_sidechain`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateTelemetry {
    /// Final gate state (channel 0 when unlinked, shared detector when linked).
    pub state: GateState,
    /// Minimum gain applied during the block in dB (`[floor_db, 0.0]`).
    pub min_gain_db: f64,
    /// Peak detector level observed during the block in dBFS.
    pub peak_detector_db: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct GateChannel {
    state: GateState,
    hold_remaining: usize,
    gain_db: f64,
}

/// Noise Gate / Downward Expander (`DAW05`).
#[derive(Debug, Clone, PartialEq)]
pub struct NoiseGate {
    sample_rate_hz: f64,
    channels: usize,
    config: NoiseGateConfig,
    close_threshold_db: f64,
    attack_coeff: f64,
    release_coeff: f64,
    hold_samples: usize,
    detectors: Vec<GateChannel>,
}

impl NoiseGate {
    /// Construct a validated [`NoiseGate`] for `channels` at `sample_rate_hz`.
    pub fn new(
        sample_rate_hz: f64,
        channels: usize,
        config: NoiseGateConfig,
    ) -> Result<Self, EqDynamicsError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        let validated = validate_gate_config(sr, config)?;

        let initial_channel = GateChannel {
            state: GateState::Closed,
            hold_remaining: 0,
            gain_db: validated.config.floor_db,
        };

        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            config: validated.config,
            close_threshold_db: validated.close_threshold_db,
            attack_coeff: validated.attack_coeff,
            release_coeff: validated.release_coeff,
            hold_samples: validated.hold_samples,
            detectors: vec![initial_channel; ch],
        })
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Configured channel count.
    #[inline]
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Current validated configuration.
    #[inline]
    pub fn config(&self) -> NoiseGateConfig {
        self.config
    }

    /// Close threshold (`threshold_db - hysteresis_db`).
    #[inline]
    pub fn close_threshold_db(&self) -> f64 {
        self.close_threshold_db
    }

    /// Current gate state for channel `0` (or shared detector when `link_channels` is true).
    #[inline]
    pub fn state(&self) -> GateState {
        self.detectors[0].state
    }

    /// Atomically update gate configuration.
    pub fn set_config(&mut self, config: NoiseGateConfig) -> Result<(), EqDynamicsError> {
        let validated = validate_gate_config(self.sample_rate_hz, config)?;
        self.config = validated.config;
        self.close_threshold_db = validated.close_threshold_db;
        self.attack_coeff = validated.attack_coeff;
        self.release_coeff = validated.release_coeff;
        self.hold_samples = validated.hold_samples;
        for det in &mut self.detectors {
            det.gain_db = det.gain_db.clamp(self.config.floor_db, 0.0);
            det.hold_remaining = det.hold_remaining.min(self.hold_samples);
        }
        Ok(())
    }

    /// Reset gate detectors to closed state at `floor_db`.
    pub fn reset(&mut self) {
        for det in &mut self.detectors {
            det.state = GateState::Closed;
            det.hold_remaining = 0;
            det.gain_db = self.config.floor_db;
        }
    }

    /// Process `channels` in-place using self-keyed detection.
    pub fn process_block(
        &mut self,
        channels: &mut [&mut [f64]],
    ) -> Result<GateTelemetry, EqDynamicsError> {
        self.process_block_with_sidechain(channels, None)
    }

    /// Process `channels` in-place with optional external `sidechain` (transactional).
    pub fn process_block_with_sidechain(
        &mut self,
        channels: &mut [&mut [f64]],
        sidechain: Option<&[&[f64]]>,
    ) -> Result<GateTelemetry, EqDynamicsError> {
        let frames = validate_mutable_audio_block(self.channels, channels)?;
        if let Some(sc) = sidechain {
            validate_sidechain_block(self.channels, frames, sc)?;
        }

        let mut trial = self.clone();
        let mut staged_out: Vec<Vec<f64>> = channels.iter().map(|c| c.to_vec()).collect();
        let tel = trial.process_block_staged(&mut staged_out, frames, sidechain)?;
        *self = trial;
        for (dst, src) in channels.iter_mut().zip(staged_out.iter()) {
            dst.copy_from_slice(src);
        }
        Ok(tel)
    }

    fn process_block_staged(
        &mut self,
        channels: &mut [Vec<f64>],
        frames: usize,
        sidechain: Option<&[&[f64]]>,
    ) -> Result<GateTelemetry, EqDynamicsError> {
        let mut min_gain_db = 0.0_f64;
        let mut peak_detector_amp = 0.0_f64;

        for f in 0..frames {
            if self.config.link_channels {
                let mut amp = 0.0_f64;
                let sc_count = match sidechain {
                    Some(sc) => sc.len(),
                    None => self.channels,
                };
                for c in 0..sc_count {
                    let s = match sidechain {
                        Some(sc) => flush_denormal_unchecked(sc[c][f]),
                        None => flush_denormal_unchecked(channels[c][f]),
                    };
                    let a = s.abs();
                    if a > amp {
                        amp = a;
                    }
                }
                if amp > peak_detector_amp {
                    peak_detector_amp = amp;
                }

                let gain_db = self.step_detector(0, amp)?;
                if gain_db < min_gain_db {
                    min_gain_db = gain_db;
                }
                let lin_gain = db_to_linear(gain_db)?;
                for slice in channels.iter_mut() {
                    let in_s = flush_denormal_unchecked(slice[f]);
                    let out = in_s * lin_gain;
                    if !out.is_finite() {
                        return Err(EqDynamicsError::NonFiniteOutput);
                    }
                    slice[f] = flush_denormal_unchecked(out);
                }
            } else {
                for (ch, slice) in channels.iter_mut().enumerate() {
                    let in_s = flush_denormal_unchecked(slice[f]);
                    let sc_s = match sidechain {
                        Some(sc) => {
                            let idx = if sc.len() == 1 { 0 } else { ch };
                            flush_denormal_unchecked(sc[idx][f])
                        }
                        None => in_s,
                    };
                    let amp = sc_s.abs();
                    if amp > peak_detector_amp {
                        peak_detector_amp = amp;
                    }

                    let gain_db = self.step_detector(ch, amp)?;
                    if gain_db < min_gain_db {
                        min_gain_db = gain_db;
                    }
                    let lin_gain = db_to_linear(gain_db)?;
                    let out = in_s * lin_gain;
                    if !out.is_finite() {
                        return Err(EqDynamicsError::NonFiniteOutput);
                    }
                    slice[f] = flush_denormal_unchecked(out);
                }
            }
        }

        Ok(GateTelemetry {
            state: self.detectors[0].state,
            min_gain_db: flush_denormal_unchecked(min_gain_db),
            peak_detector_db: linear_to_db_floored(peak_detector_amp, MIN_GAIN_DB)?,
        })
    }

    fn step_detector(&mut self, ch: usize, amp: f64) -> Result<f64, EqDynamicsError> {
        let level_db = if amp <= 0.0 {
            -240.0
        } else {
            (20.0 * amp.log10()).max(-240.0)
        };
        if !level_db.is_finite() {
            return Err(EqDynamicsError::NonFiniteOutput);
        }

        let det = &mut self.detectors[ch];
        let target_gain_db = match det.state {
            GateState::Open => {
                if level_db >= self.close_threshold_db {
                    det.hold_remaining = self.hold_samples;
                    0.0
                } else if det.hold_remaining > 0 {
                    det.state = GateState::Hold;
                    det.hold_remaining -= 1;
                    0.0
                } else {
                    det.state = GateState::Closed;
                    expander_gain_db(
                        level_db,
                        self.close_threshold_db,
                        self.config.ratio,
                        self.config.floor_db,
                    )
                }
            }
            GateState::Hold => {
                if level_db >= self.close_threshold_db {
                    det.state = GateState::Open;
                    det.hold_remaining = self.hold_samples;
                    0.0
                } else if det.hold_remaining > 0 {
                    det.hold_remaining -= 1;
                    0.0
                } else {
                    det.state = GateState::Closed;
                    expander_gain_db(
                        level_db,
                        self.close_threshold_db,
                        self.config.ratio,
                        self.config.floor_db,
                    )
                }
            }
            GateState::Closed => {
                if level_db >= self.config.threshold_db {
                    det.state = GateState::Open;
                    det.hold_remaining = self.hold_samples;
                    0.0
                } else {
                    expander_gain_db(
                        level_db,
                        self.config.threshold_db,
                        self.config.ratio,
                        self.config.floor_db,
                    )
                }
            }
        };

        let coeff = if target_gain_db > det.gain_db {
            self.attack_coeff
        } else {
            self.release_coeff
        };
        let next_gain = flush_denormal_unchecked(
            coeff * det.gain_db + (1.0 - coeff) * target_gain_db,
        )
        .clamp(self.config.floor_db, 0.0);
        det.gain_db = next_gain;
        Ok(next_gain)
    }
}

#[inline]
fn expander_gain_db(level_db: f64, threshold_db: f64, ratio: f64, floor_db: f64) -> f64 {
    let diff = level_db - threshold_db;
    if diff >= 0.0 {
        0.0
    } else {
        ((ratio - 1.0) * diff).clamp(floor_db, 0.0)
    }
}

struct ValidatedGate {
    config: NoiseGateConfig,
    close_threshold_db: f64,
    attack_coeff: f64,
    release_coeff: f64,
    hold_samples: usize,
}

fn validate_gate_config(
    sample_rate_hz: f64,
    mut config: NoiseGateConfig,
) -> Result<ValidatedGate, EqDynamicsError> {
    config.threshold_db = validate_range(
        "threshold_db",
        config.threshold_db,
        MIN_THRESHOLD_DB,
        0.0,
    )?;
    config.ratio = validate_positive_nonzero("ratio", config.ratio, MIN_RATIO, MAX_RATIO)?;
    config.hysteresis_db = validate_range(
        "hysteresis_db",
        config.hysteresis_db,
        MIN_HYSTERESIS_DB,
        MAX_HYSTERESIS_DB,
    )?;
    config.attack_ms = validate_range("attack_ms", config.attack_ms, 0.0, MAX_ATTACK_MS)?;
    config.hold_ms = validate_range("hold_ms", config.hold_ms, 0.0, MAX_HOLD_MS)?;
    config.release_ms = validate_range("release_ms", config.release_ms, 0.0, MAX_RELEASE_MS)?;
    config.floor_db = validate_range(
        "floor_db",
        config.floor_db,
        MIN_GATE_FLOOR_DB,
        MAX_GATE_FLOOR_DB,
    )?;

    let close_threshold_db = config.threshold_db - config.hysteresis_db;
    let attack_coeff = time_constant_coeff(config.attack_ms, sample_rate_hz);
    let release_coeff = time_constant_coeff(config.release_ms, sample_rate_hz);
    let hold_samples = ms_to_samples("hold_ms", config.hold_ms, MAX_HOLD_MS, sample_rate_hz)?;

    Ok(ValidatedGate {
        config,
        close_threshold_db,
        attack_coeff,
        release_coeff,
        hold_samples,
    })
}
