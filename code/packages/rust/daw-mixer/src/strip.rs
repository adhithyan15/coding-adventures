//! Channel strips, constant-power panning, solo logic, and pre/post-fader aux sends (`DAW02`).
//!
//! ## Signal Flow inside a [`ChannelStrip`]
//!
//! ```text
//!   input ──► [polarity] ──┬──► [pre-fader AuxSends] ──────────────────► aux bus
//!                          │
//!                          └──► [gain] ──► [mute / solo] ──► [pan] ──┬─► target_bus
//!                                                                    └─► [post-fader AuxSends]
//! ```
//!
//! ## Solo Truth Table
//!
//! | `any_solo` | `strip.solo` | `strip.mute` | Strip Main/Post-Fader Active? |
//! |------------|--------------|--------------|-------------------------------|
//! | `false`    | `false`      | `false`      | Yes                           |
//! | `false`    | `false`      | `true`       | No (muted)                    |
//! | `true`     | `true`       | `false`      | Yes (soloed)                  |
//! | `true`     | `true`       | `true`       | No (explicit mute overrides)   |
//! | `true`     | `false`      | `*`          | No (silenced by another solo) |

use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_4};

use crate::block::AudioBlock;
use crate::error::{
    db_to_linear, flush_denormal_unchecked, validate_finite, validate_gain_linear, validate_pan,
    MixerError, MAX_BUSES, MAX_SENDS,
};

/// Solo behavior policy when toggling solo on a [`ChannelStrip`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SoloMode {
    /// Soloing a strip automatically clears `solo` on all other strips.
    Exclusive,
    /// Multiple strips may be soloed simultaneously (Solo-in-Place).
    #[default]
    Multi,
}

/// Aux send routing tap from a strip or bus into another bus.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AuxSend {
    /// Destination bus index (`0..bus_count`).
    pub bus_index: usize,
    /// Linear send level in `[0.0, MAX_GAIN_LINEAR]`.
    pub level_linear: f64,
    /// If `true`, taps after polarity invert and before fader/mute/solo/pan.
    /// If `false`, taps post-fader, post-mute/solo, and post-pan.
    pub pre_fader: bool,
}

impl AuxSend {
    /// Create a validated [`AuxSend`] from a linear send level.
    pub fn new(bus_index: usize, level_linear: f64, pre_fader: bool) -> Result<Self, MixerError> {
        if bus_index >= MAX_BUSES {
            return Err(MixerError::InvalidRouting {
                detail: format!("aux send bus_index {bus_index} >= MAX_BUSES ({MAX_BUSES})"),
            });
        }
        let level = validate_gain_linear(level_linear)?;
        Ok(Self {
            bus_index,
            level_linear: level,
            pre_fader,
        })
    }

    /// Create a validated [`AuxSend`] from a dBFS send level.
    pub fn new_db(bus_index: usize, level_db: f64, pre_fader: bool) -> Result<Self, MixerError> {
        let level = db_to_linear(level_db)?;
        Self::new(bus_index, level, pre_fader)
    }
}

/// Compute constant-power stereo panning gains `(left, right)` for `pan ∈ [-1.0, 1.0]`.
///
/// Uses the `-3 dB` equal-power law:
/// `θ = (pan + 1) * π/4`, `left = cos(θ)`, `right = sin(θ)`, so `left² + right² == 1.0`.
/// Exact endpoints (`-1.0`, `0.0`, `+1.0`) snap cleanly without trigonometric residuals.
pub fn constant_power_gains(pan: f64) -> Result<(f64, f64), MixerError> {
    let p = validate_pan(pan)?;
    if p == -1.0 {
        return Ok((1.0, 0.0));
    }
    if p == 0.0 {
        return Ok((FRAC_1_SQRT_2, FRAC_1_SQRT_2));
    }
    if p == 1.0 {
        return Ok((0.0, 1.0));
    }
    let theta = (p + 1.0) * FRAC_PI_4;
    let left = flush_denormal_unchecked(theta.cos().clamp(0.0, 1.0));
    let right = flush_denormal_unchecked(theta.sin().clamp(0.0, 1.0));
    Ok((left, right))
}

/// Per-channel pan multiplier for mono, stereo, or multichannel (`<= 16`) blocks.
///
/// - `total_channels == 1`: `1.0` (mono unity)
/// - `total_channels >= 2`: even channels receive `left`, odd channels receive `right`;
///   an unpaired final odd channel receives `-3 dB` center (`FRAC_1_SQRT_2`).
#[inline]
pub fn channel_pan_gain(pan_gains: (f64, f64), channel: usize, total_channels: usize) -> f64 {
    if total_channels <= 1 {
        return 1.0;
    }
    if channel.is_multiple_of(2) {
        if channel + 1 == total_channels {
            FRAC_1_SQRT_2
        } else {
            pan_gains.0
        }
    } else {
        pan_gains.1
    }
}

/// Studio mixer channel strip with gain, mute, solo, polarity invert, pan, and aux sends.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelStrip {
    gain_linear: f64,
    mute: bool,
    solo: bool,
    polarity_invert: bool,
    pan: f64,
    target_bus: usize,
    sends: Vec<AuxSend>,
}

impl Default for ChannelStrip {
    fn default() -> Self {
        Self {
            gain_linear: 1.0,
            mute: false,
            solo: false,
            polarity_invert: false,
            pan: 0.0,
            target_bus: 0,
            sends: Vec::new(),
        }
    }
}

impl ChannelStrip {
    /// Construct a new unity-gain, centered [`ChannelStrip`] routed to `target_bus`.
    pub fn new(target_bus: usize) -> Result<Self, MixerError> {
        if target_bus >= MAX_BUSES {
            return Err(MixerError::InvalidRouting {
                detail: format!("target_bus {target_bus} >= MAX_BUSES ({MAX_BUSES})"),
            });
        }
        Ok(Self {
            target_bus,
            ..Self::default()
        })
    }

    /// Current linear fader gain (`[0.0, MAX_GAIN_LINEAR]`).
    #[inline]
    pub fn gain_linear(&self) -> f64 {
        self.gain_linear
    }

    /// Whether the strip is muted.
    #[inline]
    pub fn is_muted(&self) -> bool {
        self.mute
    }

    /// Whether the strip is soloed.
    #[inline]
    pub fn is_soloed(&self) -> bool {
        self.solo
    }

    /// Whether phase polarity is inverted (`-1.0` multiplier).
    #[inline]
    pub fn is_polarity_inverted(&self) -> bool {
        self.polarity_invert
    }

    /// Current pan position in `[-1.0, 1.0]`.
    #[inline]
    pub fn pan(&self) -> f64 {
        self.pan
    }

    /// Destination bus index.
    #[inline]
    pub fn target_bus(&self) -> usize {
        self.target_bus
    }

    /// Configured aux sends on this strip.
    #[inline]
    pub fn sends(&self) -> &[AuxSend] {
        &self.sends
    }

    /// Set linear fader gain (`[0.0, MAX_GAIN_LINEAR]`).
    pub fn set_gain_linear(&mut self, gain: f64) -> Result<(), MixerError> {
        self.gain_linear = validate_gain_linear(gain)?;
        Ok(())
    }

    /// Set fader gain in dBFS (`[MIN_GAIN_DB, MAX_GAIN_DB]`).
    pub fn set_gain_db(&mut self, db: f64) -> Result<(), MixerError> {
        self.gain_linear = db_to_linear(db)?;
        Ok(())
    }

    /// Set mute flag.
    #[inline]
    pub fn set_mute(&mut self, mute: bool) {
        self.mute = mute;
    }

    /// Set solo flag directly on this strip.
    #[inline]
    pub fn set_solo(&mut self, solo: bool) {
        self.solo = solo;
    }

    /// Set polarity inversion flag (`true` multiplies samples by `-1.0`).
    #[inline]
    pub fn set_polarity_invert(&mut self, invert: bool) {
        self.polarity_invert = invert;
    }

    /// Set stereo/multichannel pan in `[-1.0, 1.0]`.
    pub fn set_pan(&mut self, pan: f64) -> Result<(), MixerError> {
        self.pan = validate_pan(pan)?;
        Ok(())
    }

    /// Retarget main strip output bus (`0..MAX_BUSES`).
    pub fn set_target_bus(&mut self, target_bus: usize) -> Result<(), MixerError> {
        if target_bus >= MAX_BUSES {
            return Err(MixerError::InvalidRouting {
                detail: format!("target_bus {target_bus} >= MAX_BUSES ({MAX_BUSES})"),
            });
        }
        self.target_bus = target_bus;
        Ok(())
    }

    /// Attach a validated [`AuxSend`] to this strip, bounded by `MAX_SENDS`.
    pub fn add_send(&mut self, send: AuxSend) -> Result<(), MixerError> {
        if self.sends.len() >= MAX_SENDS {
            return Err(MixerError::LimitExceeded {
                limit: "MAX_SENDS",
                actual: self.sends.len() + 1,
                max: MAX_SENDS,
            });
        }
        let clean = AuxSend::new(send.bus_index, send.level_linear, send.pre_fader)?;
        self.sends.push(clean);
        Ok(())
    }

    /// Evaluate whether the strip's post-fader path is audible given `any_solo`.
    #[inline]
    pub fn is_audible(&self, any_solo: bool) -> bool {
        if any_solo {
            self.solo && !self.mute
        } else {
            !self.mute
        }
    }

    /// Process `input` through polarity, gain, mute/solo, and constant-power pan
    /// atomically into `output`.
    pub fn process_into(
        &self,
        input: &AudioBlock,
        any_solo: bool,
        output: &mut AudioBlock,
    ) -> Result<(), MixerError> {
        input.check_compatible(output)?;
        for &s in input.samples() {
            let _ = validate_finite("sample", s)?;
        }

        let channels = input.channels();
        let pan_gains = constant_power_gains(self.pan)?;
        let polarity = if self.polarity_invert { -1.0 } else { 1.0 };
        let audible = self.is_audible(any_solo);

        if !audible || self.gain_linear == 0.0 {
            output.clear();
            return Ok(());
        }

        let mut ch_gains = Vec::with_capacity(channels);
        for ch in 0..channels {
            let g = polarity * self.gain_linear * channel_pan_gain(pan_gains, ch, channels);
            if !g.is_finite() {
                return Err(MixerError::NonFiniteOutput);
            }
            ch_gains.push(g);
        }

        for (ch, &g) in ch_gains.iter().enumerate() {
            let src = input.channel(ch)?;
            for &s in src {
                let v = s * g;
                if !v.is_finite() {
                    return Err(MixerError::NonFiniteOutput);
                }
            }
        }

        for (ch, &g) in ch_gains.iter().enumerate() {
            let src = input.channel(ch)?;
            let dst = output.channel_mut(ch)?;
            for (d, &s) in dst.iter_mut().zip(src.iter()) {
                *d = flush_denormal_unchecked(s * g);
            }
        }

        Ok(())
    }
}
