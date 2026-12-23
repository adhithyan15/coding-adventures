//! Rhythmic grid quantization, tuplets, MPC-style swing, and groove templates (`AUD09`).

use crate::budget::WorkBudget;
use crate::error::{
    validate_finite_range, validate_ppqn, validate_tick, MidiEditError, MAX_GRID_TICKS,
    MAX_GROOVE_OFFSET_TICKS, MAX_GROOVE_STEPS, MAX_SWING_MILLI, MAX_SWING_RATIO, MAX_TICK,
};
use crate::note::{validate_note_slice, PianoRollNote};
use crate::warrant_ops::{compute_tuplet_grid_ticks_nat, quantize_tick_swung_nat};

/// Standard musical rhythmic grid divisions (`1/1` through `1/64`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GridDivision {
    /// Whole note (`4/1` quarter notes).
    Whole,
    /// Half note (`2/1` quarter notes).
    Half,
    /// Quarter note (`1/1` quarter note).
    Quarter,
    /// Eighth note (`1/2` quarter note).
    Eighth,
    /// Sixteenth note (`1/4` quarter note).
    Sixteenth,
    /// Thirty-second note (`1/8` quarter note).
    ThirtySecond,
    /// Sixty-fourth note (`1/16` quarter note).
    SixtyFourth,
}

impl GridDivision {
    /// Quarter-note rational multiplier `(numerator, denominator)`.
    #[inline]
    pub const fn quarter_ratio(self) -> (u16, u16) {
        match self {
            Self::Whole => (4, 1),
            Self::Half => (2, 1),
            Self::Quarter => (1, 1),
            Self::Eighth => (1, 2),
            Self::Sixteenth => (1, 4),
            Self::ThirtySecond => (1, 8),
            Self::SixtyFourth => (1, 16),
        }
    }
}

/// Tuplet rhythmic ratio: `actual_notes` fit into the duration of `normal_notes`.
///
/// For example, an eighth-note triplet has `actual_notes = 3`, `normal_notes = 2`
/// (each triplet note takes `2/3` of a straight eighth note).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TupletRatio {
    /// Number of notes played in the tuplet (`1..=64`).
    pub actual_notes: u16,
    /// Number of straight notes whose span is filled (`1..=64`).
    pub normal_notes: u16,
}

impl TupletRatio {
    /// Straight (`1:1`, no tuplet scaling).
    #[inline]
    pub const fn straight() -> Self {
        Self {
            actual_notes: 1,
            normal_notes: 1,
        }
    }

    /// Standard triplet (`3:2`).
    #[inline]
    pub const fn triplet() -> Self {
        Self {
            actual_notes: 3,
            normal_notes: 2,
        }
    }

    /// Quintuplet (`5:4`).
    #[inline]
    pub const fn quintuplet() -> Self {
        Self {
            actual_notes: 5,
            normal_notes: 4,
        }
    }

    /// Septuplet (`7:4`).
    #[inline]
    pub const fn septuplet() -> Self {
        Self {
            actual_notes: 7,
            normal_notes: 4,
        }
    }

    /// Dotted feel (`2:3`, i.e., `3/2` of straight note duration).
    #[inline]
    pub const fn dotted() -> Self {
        Self {
            actual_notes: 2,
            normal_notes: 3,
        }
    }

    /// Validate that both `actual_notes` and `normal_notes` lie in `1..=64`.
    pub fn validate(self) -> Result<Self, MidiEditError> {
        if self.actual_notes == 0 {
            return Err(MidiEditError::ZeroDivision {
                field: "tuplet.actual_notes",
            });
        }
        if self.actual_notes > 64 {
            return Err(MidiEditError::InvalidParameter {
                field: "tuplet.actual_notes",
                reason: format!("actual_notes {} exceeds 64", self.actual_notes),
            });
        }
        if self.normal_notes == 0 || self.normal_notes > 64 {
            return Err(MidiEditError::InvalidParameter {
                field: "tuplet.normal_notes",
                reason: format!("normal_notes {} out of 1..=64", self.normal_notes),
            });
        }
        Ok(self)
    }
}

/// Compute exact integer grid step duration in ticks for `ppqn`, `division`, and `tuplet`.
///
/// Rejects zero `ppqn`, zero `tuplet.actual_notes`, and grid steps resolving to `0` ticks (**CWE-369**).
pub fn grid_ticks_checked(
    ppqn: u16,
    division: GridDivision,
    tuplet: Option<TupletRatio>,
) -> Result<u64, MidiEditError> {
    let ppqn = validate_ppqn(ppqn)?;
    let tuplet = tuplet.unwrap_or_else(TupletRatio::straight).validate()?;
    let (q_num, q_den) = division.quarter_ratio();
    let ticks_u128 = compute_tuplet_grid_ticks_nat(
        u128::from(ppqn),
        u128::from(q_num),
        u128::from(q_den),
        u128::from(tuplet.normal_notes),
        u128::from(tuplet.actual_notes),
    )?;
    let ticks = u64::try_from(ticks_u128).map_err(|_| MidiEditError::ArithmeticOverflow {
        context: "grid_ticks_checked",
    })?;
    if ticks > MAX_GRID_TICKS {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_GRID_TICKS",
            actual: ticks,
            max: MAX_GRID_TICKS,
        });
    }
    Ok(ticks)
}

/// Quantize `tick` onto a swung grid in exact integer arithmetic (`CWE-190 / CWE-369`).
///
/// - `grid_ticks`: `1..=MAX_GRID_TICKS`
/// - `strength_milli`: `0..=1000` (`1000` = 100% snap, strictly idempotent)
/// - `swing_milli`: `0..=750` (`500` delays odd steps by half a grid step)
pub fn quantize_tick_swung_checked(
    tick: u64,
    grid_ticks: u64,
    strength_milli: u16,
    swing_milli: u16,
) -> Result<u64, MidiEditError> {
    let tick = validate_tick("tick", tick)?;
    if grid_ticks == 0 {
        return Err(MidiEditError::ZeroDivision {
            field: "grid_ticks",
        });
    }
    if grid_ticks > MAX_GRID_TICKS {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_GRID_TICKS",
            actual: grid_ticks,
            max: MAX_GRID_TICKS,
        });
    }
    if strength_milli > 1000 {
        return Err(MidiEditError::InvalidParameter {
            field: "strength_milli",
            reason: format!("strength_milli {strength_milli} out of 0..=1000"),
        });
    }
    if swing_milli > MAX_SWING_MILLI {
        return Err(MidiEditError::InvalidParameter {
            field: "swing_milli",
            reason: format!("swing_milli {swing_milli} out of 0..={MAX_SWING_MILLI}"),
        });
    }
    let out_i128 = quantize_tick_swung_nat(
        i128::from(tick),
        i128::from(grid_ticks),
        i128::from(strength_milli),
        i128::from(swing_milli),
    )?;
    let out = u64::try_from(out_i128).map_err(|_| MidiEditError::ArithmeticOverflow {
        context: "quantize_tick_swung_checked",
    })?;
    validate_tick("quantized_tick", out)
}

/// A single step inside a repeating [`GrooveTemplate`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrooveStep {
    /// Micro-timing nudge in ticks (`[-MAX_GROOVE_OFFSET_TICKS, +MAX_GROOVE_OFFSET_TICKS]`).
    pub timing_offset_ticks: i64,
    /// Velocity multiplier (`[0.0, 2.0]`, FTZ canonicalized).
    pub velocity_scale: f64,
    /// Duration multiplier (`[0.1, 4.0]`).
    pub duration_scale: f64,
}

impl GrooveStep {
    /// Construct and validate a [`GrooveStep`].
    pub fn new(
        timing_offset_ticks: i64,
        velocity_scale: f64,
        duration_scale: f64,
    ) -> Result<Self, MidiEditError> {
        if !(-MAX_GROOVE_OFFSET_TICKS..=MAX_GROOVE_OFFSET_TICKS).contains(&timing_offset_ticks) {
            return Err(MidiEditError::InvalidParameter {
                field: "timing_offset_ticks",
                reason: format!(
                    "timing_offset_ticks {timing_offset_ticks} out of [{}, {}]",
                    -MAX_GROOVE_OFFSET_TICKS, MAX_GROOVE_OFFSET_TICKS
                ),
            });
        }
        let velocity_scale = validate_finite_range("velocity_scale", velocity_scale, 0.0, 2.0)?;
        let duration_scale = validate_finite_range("duration_scale", duration_scale, 0.1, 4.0)?;
        Ok(Self {
            timing_offset_ticks,
            velocity_scale,
            duration_scale,
        })
    }

    /// Neutral identity step (`offset = 0`, `velocity_scale = 1.0`, `duration_scale = 1.0`).
    #[inline]
    pub const fn identity() -> Self {
        Self {
            timing_offset_ticks: 0,
            velocity_scale: 1.0,
            duration_scale: 1.0,
        }
    }
}

/// Repeating groove template combining MPC-style swing, pull strength, and per-step micro-timing/dynamics.
#[derive(Debug, Clone, PartialEq)]
pub struct GrooveTemplate {
    /// Duration of each groove pattern step in ticks (`1..=MAX_GRID_TICKS`).
    pub step_ticks: u64,
    /// MPC-style swing ratio (`0.0..=0.75`).
    pub swing_ratio: f64,
    /// Overall quantization & groove strength (`0.0..=1.0`).
    pub strength: f64,
    /// Repeating sequence of `1..=MAX_GROOVE_STEPS` groove steps.
    pub steps: Vec<GrooveStep>,
}

impl GrooveTemplate {
    /// Construct and validate a [`GrooveTemplate`].
    pub fn new(
        step_ticks: u64,
        swing_ratio: f64,
        strength: f64,
        steps: Vec<GrooveStep>,
    ) -> Result<Self, MidiEditError> {
        if step_ticks == 0 {
            return Err(MidiEditError::ZeroDivision {
                field: "step_ticks",
            });
        }
        if step_ticks > MAX_GRID_TICKS {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_GRID_TICKS",
                actual: step_ticks,
                max: MAX_GRID_TICKS,
            });
        }
        let swing_ratio = validate_finite_range("swing_ratio", swing_ratio, 0.0, MAX_SWING_RATIO)?;
        let strength = validate_finite_range("strength", strength, 0.0, 1.0)?;
        if steps.is_empty() {
            return Err(MidiEditError::InvalidParameter {
                field: "steps",
                reason: "groove template must contain at least 1 step".to_string(),
            });
        }
        if steps.len() > MAX_GROOVE_STEPS {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_GROOVE_STEPS",
                actual: steps.len() as u64,
                max: MAX_GROOVE_STEPS as u64,
            });
        }
        let mut validated = Vec::with_capacity(steps.len());
        for s in steps {
            validated.push(GrooveStep::new(
                s.timing_offset_ticks,
                s.velocity_scale,
                s.duration_scale,
            )?);
        }
        Ok(Self {
            step_ticks,
            swing_ratio,
            strength,
            steps: validated,
        })
    }

    /// Straight 100%-quantize template with neutral dynamics.
    pub fn straight(step_ticks: u64) -> Result<Self, MidiEditError> {
        Self::new(step_ticks, 0.0, 1.0, vec![GrooveStep::identity()])
    }

    /// MPC-style swing template (`swing_ratio` in `0.0..=0.75`, `strength` in `0.0..=1.0`).
    pub fn mpc_swing(
        step_ticks: u64,
        swing_ratio: f64,
        strength: f64,
    ) -> Result<Self, MidiEditError> {
        Self::new(step_ticks, swing_ratio, strength, vec![GrooveStep::identity()])
    }

    /// Validate all invariants on `self`.
    pub fn validate(&self) -> Result<(), MidiEditError> {
        if self.step_ticks == 0 {
            return Err(MidiEditError::ZeroDivision {
                field: "step_ticks",
            });
        }
        if self.step_ticks > MAX_GRID_TICKS {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_GRID_TICKS",
                actual: self.step_ticks,
                max: MAX_GRID_TICKS,
            });
        }
        let _ = validate_finite_range("swing_ratio", self.swing_ratio, 0.0, MAX_SWING_RATIO)?;
        let _ = validate_finite_range("strength", self.strength, 0.0, 1.0)?;
        if self.steps.is_empty() {
            return Err(MidiEditError::InvalidParameter {
                field: "steps",
                reason: "groove template must contain at least 1 step".to_string(),
            });
        }
        if self.steps.len() > MAX_GROOVE_STEPS {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_GROOVE_STEPS",
                actual: self.steps.len() as u64,
                max: MAX_GROOVE_STEPS as u64,
            });
        }
        for s in &self.steps {
            let _ = GrooveStep::new(s.timing_offset_ticks, s.velocity_scale, s.duration_scale)?;
        }
        Ok(())
    }
}

/// Quantize a slice of [`PianoRollNote`]s onto `grid_ticks` and apply `groove`.
///
/// Charges `&mut WorkBudget` directly (never rolled back on `Err`).
pub fn quantize_and_apply_groove(
    notes: &[PianoRollNote],
    grid_ticks: u64,
    groove: &GrooveTemplate,
    quantize_duration: bool,
    budget: &mut WorkBudget,
) -> Result<Vec<PianoRollNote>, MidiEditError> {
    if grid_ticks == 0 {
        return Err(MidiEditError::ZeroDivision {
            field: "grid_ticks",
        });
    }
    if grid_ticks > MAX_GRID_TICKS {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_GRID_TICKS",
            actual: grid_ticks,
            max: MAX_GRID_TICKS,
        });
    }
    groove.validate()?;
    validate_note_slice(notes, budget)?;

    let strength_milli = (groove.strength * 1000.0).round().clamp(0.0, 1000.0) as u16;
    let swing_milli = (groove.swing_ratio * 1000.0)
        .round()
        .clamp(0.0, f64::from(MAX_SWING_MILLI)) as u16;

    let mut out = budget.alloc_vec::<PianoRollNote>(notes.len(), notes.len() as u64)?;
    let step_count = groove.steps.len() as u64;

    for n in notes {
        let q_start =
            quantize_tick_swung_checked(n.start_tick, grid_ticks, strength_milli, swing_milli)?;
        let step_idx = ((q_start / groove.step_ticks) % step_count) as usize;
        let step = groove.steps[step_idx];

        let scaled_offset = ((step.timing_offset_ticks as f64) * groove.strength).round() as i128;
        let new_start_i128 = i128::from(q_start) + scaled_offset;
        let new_start = if new_start_i128 <= 0 {
            0
        } else {
            u64::try_from(new_start_i128).map_err(|_| MidiEditError::ArithmeticOverflow {
                context: "quantize_and_apply_groove start_tick",
            })?
        };
        validate_tick("start_tick", new_start)?;

        let base_dur = if quantize_duration {
            let q_dur = ((n.duration_ticks + grid_ticks / 2) / grid_ticks).max(1) * grid_ticks;
            let blend = ((n.duration_ticks as f64) * (1.0 - groove.strength)
                + (q_dur as f64) * groove.strength)
                .round();
            blend.max(1.0)
        } else {
            n.duration_ticks as f64
        };
        let dur_f64 = (base_dur * (1.0 + (step.duration_scale - 1.0) * groove.strength)).round();
        if !dur_f64.is_finite() || dur_f64 > (MAX_TICK as f64) {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_TICK",
                actual: MAX_TICK + 1,
                max: MAX_TICK,
            });
        }
        let new_dur = (dur_f64.max(1.0)) as u64;

        let new_vel = if n.velocity == 0 {
            0
        } else {
            let vel_factor = 1.0 + (step.velocity_scale - 1.0) * groove.strength;
            let v = ((f64::from(n.velocity)) * vel_factor).round().clamp(1.0, 127.0);
            v as u8
        };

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
