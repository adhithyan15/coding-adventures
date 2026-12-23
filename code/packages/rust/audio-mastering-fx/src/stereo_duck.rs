//! Mid-Side Stereo Imager and Sidechain Auto-Duck (`AUD05`).
//!
//! - [`MidSideImager`]: Exact `M = (L + R) * 0.5`, `S = (L - R) * 0.5`,
//!   bounded `width in [0.0, 2.0]`, optional LR4 mono-bass crossover below
//!   `mono_below_hz` (with matched all-pass phase compensation on `M`), and
//!   bit-clean identity reconstruction when `width == 1.0` and `mono_below_hz == None`.
//! - [`AutoDuck`]: Sidechain envelope follower (`threshold_db`, `duck_db in [0.0, 48.0]`,
//!   `attack_ms`, `release_ms`, `hold_ms`) ducking a multi-channel target bed
//!   smoothly from an external control signal.

use crate::error::{
    begin_block_budget, canonicalize_sample, db_to_linear, flush_denormal_unchecked,
    linear_to_db_floored, ms_to_samples, time_constant_coeff, validate_channels,
    validate_mutable_block_samples, validate_mutable_block_shape, validate_positive_nonzero,
    validate_range, validate_readonly_block_samples, validate_readonly_block_shape,
    validate_sample, validate_sample_rate, MasteringError, WorkBudget, SUBNORMAL_THRESHOLD,
};
use crate::multiband::{
    design_butterworth_trio, BiquadCoeffs, BiquadState, MAX_ATTACK_MS,
    MAX_CROSSOVER_NYQUIST_RATIO, MAX_RELEASE_MS, MAX_THRESHOLD_DB, MIN_CROSSOVER_HZ,
    MIN_THRESHOLD_DB,
};

/// Minimum stereo width (`0.0` = pure mono).
pub const MIN_MS_WIDTH: f64 = 0.0;

/// Maximum stereo width (`2.0` = +6 dB side emphasis).
pub const MAX_MS_WIDTH: f64 = 2.0;

/// Minimum auto-duck attenuation depth in dB.
pub const MIN_DUCK_DB: f64 = 0.0;

/// Maximum auto-duck attenuation depth in dB.
pub const MAX_DUCK_DB: f64 = 48.0;

/// Maximum auto-duck hold time in milliseconds.
pub const MAX_HOLD_MS: f64 = 10_000.0;

/// Exact Mid-Side encode (`M = (L + R) * 0.5`, `S = (L - R) * 0.5`).
#[inline]
pub fn encode_mid_side(left: f64, right: f64) -> Result<(f64, f64), MasteringError> {
    let l = validate_sample(left)?;
    let r = validate_sample(right)?;
    let m = canonicalize_sample((l + r) * 0.5)?;
    let s = canonicalize_sample((l - r) * 0.5)?;
    Ok((m, s))
}

/// Exact Mid-Side decode (`L = M + S`, `R = M - S`).
#[inline]
pub fn decode_mid_side(mid: f64, side: f64) -> Result<(f64, f64), MasteringError> {
    let m = validate_sample(mid)?;
    let s = validate_sample(side)?;
    let l = canonicalize_sample(m + s)?;
    let r = canonicalize_sample(m - s)?;
    Ok((l, r))
}

/// Configuration for [`MidSideImager`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MidSideImagerConfig {
    /// Stereo width multiplier in `[0.0, 2.0]` (`1.0` = unchanged).
    pub width: f64,
    /// Optional LR4 mono-bass crossover frequency in `[20.0, 0.45 * sr]`.
    pub mono_below_hz: Option<f64>,
}

impl Default for MidSideImagerConfig {
    fn default() -> Self {
        Self {
            width: 1.0,
            mono_below_hz: None,
        }
    }
}

/// Stereo Mid-Side Imager with optional LR4 mono-bass crossover (`AUD05`).
#[derive(Debug, Clone, PartialEq)]
pub struct MidSideImager {
    sample_rate_hz: f64,
    config: MidSideImagerConfig,
    mono_xover: Option<(BiquadCoeffs, BiquadCoeffs)>, // (HP2 for S, AP for M)
    side_hp_state: [BiquadState; 2],
    mid_ap_state: BiquadState,
}

impl MidSideImager {
    /// Construct a validated stereo [`MidSideImager`].
    pub fn new(sample_rate_hz: f64, config: MidSideImagerConfig) -> Result<Self, MasteringError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let (clean, xover) = validate_ms_config(sr, config)?;
        Ok(Self {
            sample_rate_hz: sr,
            config: clean,
            mono_xover: xover,
            side_hp_state: [BiquadState::default(); 2],
            mid_ap_state: BiquadState::default(),
        })
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Current validated configuration.
    #[inline]
    pub fn config(&self) -> MidSideImagerConfig {
        self.config
    }

    /// Atomically update configuration (leaving filter state untouched on error).
    pub fn set_config(&mut self, config: MidSideImagerConfig) -> Result<(), MasteringError> {
        let (clean, xover) = validate_ms_config(self.sample_rate_hz, config)?;
        if clean.mono_below_hz != self.config.mono_below_hz {
            self.side_hp_state = [BiquadState::default(); 2];
            self.mid_ap_state = BiquadState::default();
        }
        self.config = clean;
        self.mono_xover = xover;
        Ok(())
    }

    /// Reset internal mono-bass filter memory.
    pub fn reset(&mut self) {
        self.side_hp_state = [BiquadState::default(); 2];
        self.mid_ap_state = BiquadState::default();
    }

    /// Process a stereo `[L, R]` block in-place (`channels.len() == 2`).
    pub fn process_block(&mut self, channels: &mut [&mut [f64]]) -> Result<(), MasteringError> {
        let mut budget = WorkBudget::default_max();
        self.process_block_with_budget(channels, &mut budget)
    }

    /// Process a stereo `[L, R]` block in-place with an explicit [`WorkBudget`].
    pub fn process_block_with_budget(
        &mut self,
        channels: &mut [&mut [f64]],
        budget: &mut WorkBudget,
    ) -> Result<(), MasteringError> {
        let frames = validate_mutable_block_shape(2, channels)?;
        let fr_u64 = frames as u64;
        let upfront = 2_u64
            .checked_mul(fr_u64)
            .ok_or(MasteringError::CheckedOverflow {
                field: "channels * frames",
            })?;
        let total_est = upfront
            .checked_add(fr_u64)
            .ok_or(MasteringError::CheckedOverflow {
                field: "mid_side total work",
            })?;
        if total_est > budget.remaining() {
            return Err(MasteringError::WorkBudgetExceeded {
                requested: total_est,
                remaining: budget.remaining(),
                limit: budget.limit(),
            });
        }
        let mut local_budget = *budget;
        let _ = begin_block_budget(2, frames, fr_u64)?;
        local_budget.charge(upfront)?;
        validate_mutable_block_samples(channels)?;

        // Bit-clean unity pass-through when width == 1.0 and mono_below_hz == None.
        if self.config.width == 1.0 && self.mono_xover.is_none() {
            local_budget.charge(fr_u64)?;
            for ch in channels.iter_mut().take(2) {
                for s in ch.iter_mut().take(frames) {
                    *s = canonicalize_sample(*s)?;
                }
            }
            *budget = local_budget;
            return Ok(());
        }

        let mut trial = self.clone();
        let mut staged_l = channels[0].to_vec();
        let mut staged_r = channels[1].to_vec();
        let width = trial.config.width;

        for f in 0..frames {
            local_budget.charge(1)?;
            let l = flush_denormal_unchecked(staged_l[f]);
            let r = flush_denormal_unchecked(staged_r[f]);
            let m_raw = (l + r) * 0.5;
            let s_raw = (l - r) * 0.5;

            let (m, s_filtered) = if let Some((hp, ap)) = trial.mono_xover {
                let m_ap = trial.mid_ap_state.process(ap, m_raw)?;
                let s1 = trial.side_hp_state[0].process(hp, s_raw)?;
                let s2 = trial.side_hp_state[1].process(hp, s1)?;
                (m_ap, s2)
            } else {
                (m_raw, s_raw)
            };

            let s_scaled = s_filtered * width;
            staged_l[f] = canonicalize_sample(m + s_scaled)?;
            staged_r[f] = canonicalize_sample(m - s_scaled)?;
        }

        *self = trial;
        *budget = local_budget;
        channels[0].copy_from_slice(&staged_l);
        channels[1].copy_from_slice(&staged_r);
        Ok(())
    }
}

fn validate_ms_config(
    sr: f64,
    config: MidSideImagerConfig,
) -> Result<(MidSideImagerConfig, Option<(BiquadCoeffs, BiquadCoeffs)>), MasteringError> {
    let width = validate_range("width", config.width, MIN_MS_WIDTH, MAX_MS_WIDTH)?;
    let (mono_hz, xover) = match config.mono_below_hz {
        Some(hz) => {
            let max_hz = MAX_CROSSOVER_NYQUIST_RATIO * sr;
            let f = validate_range("mono_below_hz", hz, MIN_CROSSOVER_HZ, max_hz)?;
            let (_lp, hp, ap) = design_butterworth_trio(sr, f)?;
            (Some(f), Some((hp, ap)))
        }
        None => (None, None),
    };
    Ok((
        MidSideImagerConfig {
            width,
            mono_below_hz: mono_hz,
        },
        xover,
    ))
}

/// Configuration for [`AutoDuck`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoDuckConfig {
    /// Sidechain trigger threshold in dBFS (`[-120.0, 24.0]`).
    pub threshold_db: f64,
    /// Maximum ducking attenuation depth in dB (`[0.0, 48.0]`).
    pub duck_db: f64,
    /// Attack time constant in ms (`(0.0, 5000.0]`; `0.0` rejected as `ZeroDivision`).
    pub attack_ms: f64,
    /// Release time constant in ms (`(0.0, 10000.0]`; `0.0` rejected as `ZeroDivision`).
    pub release_ms: f64,
    /// Hold duration in ms before release begins (`[0.0, 10000.0]`).
    pub hold_ms: f64,
}

impl Default for AutoDuckConfig {
    fn default() -> Self {
        Self {
            threshold_db: -24.0,
            duck_db: 12.0,
            attack_ms: 5.0,
            release_ms: 150.0,
            hold_ms: 20.0,
        }
    }
}

/// Telemetry returned by [`AutoDuck::process_block`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoDuckTelemetry {
    /// Maximum ducking attenuation applied during the block in dB (`<= 0.0`).
    pub max_attenuation_db: f64,
    /// Peak sidechain control signal amplitude observed in the block.
    pub sidechain_peak: f64,
}

/// Sidechain-triggered Auto-Duck envelope follower (`AUD05`).
#[derive(Debug, Clone, PartialEq)]
pub struct AutoDuck {
    sample_rate_hz: f64,
    channels: usize,
    config: AutoDuckConfig,
    attack_coeff: f64,
    release_coeff: f64,
    hold_frames: usize,
    hold_remaining: usize,
    envelope_db: f64,
}

impl AutoDuck {
    /// Construct a validated [`AutoDuck`] processor for a `channels`-wide target bed.
    pub fn new(
        sample_rate_hz: f64,
        channels: usize,
        config: AutoDuckConfig,
    ) -> Result<Self, MasteringError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        let validated = validate_duck_config(sr, config)?;
        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            config: validated.config,
            attack_coeff: validated.attack_coeff,
            release_coeff: validated.release_coeff,
            hold_frames: validated.hold_frames,
            hold_remaining: 0,
            envelope_db: 0.0,
        })
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Configured target bed channel count.
    #[inline]
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Current validated configuration.
    #[inline]
    pub fn config(&self) -> AutoDuckConfig {
        self.config
    }

    /// Hold duration converted to discrete frames.
    #[inline]
    pub fn hold_frames(&self) -> usize {
        self.hold_frames
    }

    /// Atomically update configuration (leaving envelope memory untouched on error).
    pub fn set_config(&mut self, config: AutoDuckConfig) -> Result<(), MasteringError> {
        let validated = validate_duck_config(self.sample_rate_hz, config)?;
        self.config = validated.config;
        self.attack_coeff = validated.attack_coeff;
        self.release_coeff = validated.release_coeff;
        self.hold_frames = validated.hold_frames;
        self.hold_remaining = self.hold_remaining.min(self.hold_frames);
        Ok(())
    }

    /// Reset hold timer and attenuation envelope to idle `0.0 dB` gain reduction.
    pub fn reset(&mut self) {
        self.hold_remaining = 0;
        self.envelope_db = 0.0;
    }

    /// Process `target` bed in-place driven by external `sidechain` control slices.
    pub fn process_block(
        &mut self,
        target: &mut [&mut [f64]],
        sidechain: &[&[f64]],
    ) -> Result<AutoDuckTelemetry, MasteringError> {
        let mut budget = WorkBudget::default_max();
        self.process_block_with_budget(target, sidechain, &mut budget)
    }

    /// Process `target` bed in-place driven by `sidechain` with explicit [`WorkBudget`].
    pub fn process_block_with_budget(
        &mut self,
        target: &mut [&mut [f64]],
        sidechain: &[&[f64]],
        budget: &mut WorkBudget,
    ) -> Result<AutoDuckTelemetry, MasteringError> {
        let frames = validate_mutable_block_shape(self.channels, target)?;
        let (sc_ch, _) = validate_readonly_block_shape(None, Some(frames), sidechain)?;

        let total_ch = (self.channels as u64)
            .checked_add(sc_ch as u64)
            .ok_or(MasteringError::CheckedOverflow { field: "channels" })?;
        let fr_u64 = frames as u64;
        let upfront = (self.channels as u64)
            .checked_mul(fr_u64)
            .ok_or(MasteringError::CheckedOverflow {
                field: "channels * frames",
            })?;
        let inner_est = total_ch
            .checked_mul(fr_u64)
            .ok_or(MasteringError::CheckedOverflow {
                field: "auto_duck work",
            })?;
        let total_est = upfront
            .checked_add(inner_est)
            .ok_or(MasteringError::CheckedOverflow {
                field: "auto_duck total work",
            })?;
        if total_est > budget.remaining() {
            return Err(MasteringError::WorkBudgetExceeded {
                requested: total_est,
                remaining: budget.remaining(),
                limit: budget.limit(),
            });
        }
        let mut local_budget = *budget;
        let _ = begin_block_budget(self.channels, frames, inner_est)?;
        local_budget.charge(upfront)?;
        validate_mutable_block_samples(target)?;
        validate_readonly_block_samples(sidechain)?;

        let mut trial = self.clone();
        let mut staged_out: Vec<Vec<f64>> = target.iter().map(|c| c.to_vec()).collect();
        let mut max_attenuation_db = 0.0_f64;
        let mut sidechain_peak = 0.0_f64;

        for f in 0..frames {
            local_budget.charge(total_ch)?;
            let mut sc_frame_peak = 0.0_f64;
            for sc in sidechain.iter().take(sc_ch) {
                let a = flush_denormal_unchecked(sc[f]).abs();
                if a > sc_frame_peak {
                    sc_frame_peak = a;
                }
            }
            if sc_frame_peak > sidechain_peak {
                sidechain_peak = sc_frame_peak;
            }

            let sc_db = linear_to_db_floored(sc_frame_peak)?;
            let target_atten_db = if sc_db > trial.config.threshold_db {
                trial.hold_remaining = trial.hold_frames;
                -trial.config.duck_db
            } else if trial.hold_remaining > 0 {
                trial.hold_remaining -= 1;
                -trial.config.duck_db
            } else {
                0.0
            };

            let coeff = if target_atten_db < trial.envelope_db {
                trial.attack_coeff
            } else {
                trial.release_coeff
            };
            trial.envelope_db = flush_denormal_unchecked(
                coeff * trial.envelope_db + (1.0 - coeff) * target_atten_db,
            );
            if trial.envelope_db < max_attenuation_db {
                max_attenuation_db = trial.envelope_db;
            }

            let lin_gain = db_to_linear(trial.envelope_db)?;
            for ch_buf in staged_out.iter_mut().take(trial.channels) {
                let y = flush_denormal_unchecked(ch_buf[f]) * lin_gain;
                ch_buf[f] = canonicalize_sample(y)?;
            }
        }

        *self = trial;
        *budget = local_budget;
        for (dst, src) in target.iter_mut().zip(staged_out.iter()) {
            dst.copy_from_slice(src);
        }

        Ok(AutoDuckTelemetry {
            max_attenuation_db: flush_denormal_unchecked(max_attenuation_db),
            sidechain_peak: flush_denormal_unchecked(sidechain_peak),
        })
    }
}

struct ValidatedDuck {
    config: AutoDuckConfig,
    attack_coeff: f64,
    release_coeff: f64,
    hold_frames: usize,
}

fn validate_duck_config(sr: f64, config: AutoDuckConfig) -> Result<ValidatedDuck, MasteringError> {
    let threshold_db = validate_range(
        "threshold_db",
        config.threshold_db,
        MIN_THRESHOLD_DB,
        MAX_THRESHOLD_DB,
    )?;
    let duck_db = validate_range("duck_db", config.duck_db, MIN_DUCK_DB, MAX_DUCK_DB)?;
    let attack_ms = validate_positive_nonzero(
        "attack_ms",
        config.attack_ms,
        SUBNORMAL_THRESHOLD,
        MAX_ATTACK_MS,
    )?;
    let release_ms = validate_positive_nonzero(
        "release_ms",
        config.release_ms,
        SUBNORMAL_THRESHOLD,
        MAX_RELEASE_MS,
    )?;
    let hold_ms = validate_range("hold_ms", config.hold_ms, 0.0, MAX_HOLD_MS)?;
    let hold_frames = ms_to_samples("hold_ms", hold_ms, MAX_HOLD_MS, sr)?;

    Ok(ValidatedDuck {
        config: AutoDuckConfig {
            threshold_db,
            duck_db,
            attack_ms,
            release_ms,
            hold_ms,
        },
        attack_coeff: time_constant_coeff(attack_ms, sr),
        release_coeff: time_constant_coeff(release_ms, sr),
        hold_frames,
    })
}
