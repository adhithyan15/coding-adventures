//! Deterministic SplitMix64 humanizer for MIDI timing, velocity, and duration (`AUD09`).

use crate::budget::WorkBudget;
use crate::error::{
    MidiEditError, MAX_HUMANIZE_DURATION_TICKS, MAX_HUMANIZE_TIMING_TICKS,
    MAX_HUMANIZE_VELOCITY, MAX_TICK,
};
use crate::note::{validate_note_slice, PianoRollNote};
use crate::rng::SplitMix64;

/// Configuration for [`humanize_notes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HumanizeConfig {
    /// Deterministic 64-bit SplitMix64 seed.
    pub seed: u64,
    /// Maximum timing perturbation in ticks (`±timing_jitter_ticks`, `<= MAX_HUMANIZE_TIMING_TICKS`).
    pub timing_jitter_ticks: u64,
    /// Maximum velocity perturbation (`±velocity_jitter`, `<= 127`).
    pub velocity_jitter: u8,
    /// Maximum duration perturbation in ticks (`±duration_jitter_ticks`, `<= MAX_HUMANIZE_DURATION_TICKS`).
    pub duration_jitter_ticks: u64,
    /// Keep non-zero note velocities `>= 1` so NoteOn events never silently become NoteOff.
    pub preserve_nonzero_velocity: bool,
}

impl HumanizeConfig {
    /// Construct and validate a [`HumanizeConfig`].
    pub fn new(
        seed: u64,
        timing_jitter_ticks: u64,
        velocity_jitter: u8,
        duration_jitter_ticks: u64,
        preserve_nonzero_velocity: bool,
    ) -> Result<Self, MidiEditError> {
        if timing_jitter_ticks > MAX_HUMANIZE_TIMING_TICKS {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_HUMANIZE_TIMING_TICKS",
                actual: timing_jitter_ticks,
                max: MAX_HUMANIZE_TIMING_TICKS,
            });
        }
        if velocity_jitter > MAX_HUMANIZE_VELOCITY {
            return Err(MidiEditError::InvalidParameter {
                field: "velocity_jitter",
                reason: format!("velocity_jitter {velocity_jitter} out of 0..=127"),
            });
        }
        if duration_jitter_ticks > MAX_HUMANIZE_DURATION_TICKS {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_HUMANIZE_DURATION_TICKS",
                actual: duration_jitter_ticks,
                max: MAX_HUMANIZE_DURATION_TICKS,
            });
        }
        Ok(Self {
            seed,
            timing_jitter_ticks,
            velocity_jitter,
            duration_jitter_ticks,
            preserve_nonzero_velocity,
        })
    }

    /// Validate all fields on `self`.
    pub fn validate(&self) -> Result<(), MidiEditError> {
        let _ = Self::new(
            self.seed,
            self.timing_jitter_ticks,
            self.velocity_jitter,
            self.duration_jitter_ticks,
            self.preserve_nonzero_velocity,
        )?;
        Ok(())
    }
}

/// Apply deterministic [`SplitMix64`] timing, velocity, and duration humanization
/// within the configured bounded jitter ranges.
///
/// Guarantees:
/// - Bit-exact determinism for fixed `(notes, config)`.
/// - `|out.start_tick - in.start_tick| <= timing_jitter_ticks`.
/// - `|out.velocity - in.velocity| <= velocity_jitter`.
/// - `|out.duration_ticks - in.duration_ticks| <= duration_jitter_ticks`.
pub fn humanize_notes(
    notes: &[PianoRollNote],
    config: &HumanizeConfig,
    budget: &mut WorkBudget,
) -> Result<Vec<PianoRollNote>, MidiEditError> {
    config.validate()?;
    validate_note_slice(notes, budget)?;

    let mut out = budget.alloc_vec::<PianoRollNote>(notes.len(), notes.len() as u64)?;
    let mut rng = SplitMix64::new(config.seed);

    for n in notes {
        let dt = rng.signed_range(config.timing_jitter_ticks);
        let dv = rng.signed_range(u64::from(config.velocity_jitter));
        let dd = rng.signed_range(config.duration_jitter_ticks);

        let new_start_i128 = i128::from(n.start_tick) + i128::from(dt);
        let new_start = if new_start_i128 <= 0 {
            0
        } else {
            let s = u64::try_from(new_start_i128).map_err(|_| MidiEditError::ArithmeticOverflow {
                context: "humanize_notes start_tick",
            })?;
            if s > MAX_TICK {
                return Err(MidiEditError::LimitExceeded {
                    limit: "MAX_TICK",
                    actual: s,
                    max: MAX_TICK,
                });
            }
            s
        };

        let min_vel: i64 = if config.preserve_nonzero_velocity && n.velocity > 0 {
            1
        } else {
            0
        };
        let new_vel = (i64::from(n.velocity) + dv).clamp(min_vel, 127) as u8;

        let new_dur_i128 = (i128::from(n.duration_ticks) + i128::from(dd)).max(1);
        let new_dur = u64::try_from(new_dur_i128).map_err(|_| MidiEditError::ArithmeticOverflow {
            context: "humanize_notes duration_ticks",
        })?;
        let end_tick = new_start
            .checked_add(new_dur)
            .ok_or(MidiEditError::ArithmeticOverflow {
                context: "humanize_notes end_tick",
            })?;
        if end_tick > MAX_TICK {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_TICK",
                actual: end_tick,
                max: MAX_TICK,
            });
        }

        out.push(PianoRollNote::with_mpe(
            new_start,
            new_dur,
            n.channel,
            n.note,
            new_vel,
            n.pitch_bend_cents,
            n.timbre_cc74,
            n.pressure,
        )?);
    }

    Ok(out)
}
