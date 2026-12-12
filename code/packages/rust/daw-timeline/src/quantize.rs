//! Deterministic grid quantization and MPC-style swing engine (`DAW04`).
//!
//! ## Swung Grid Geometry & Idempotence
//!
//! Given grid spacing `G` ticks and MPC-style swing `s in [0.0, 0.75]`
//! (`swing_milli in 0..=750`), odd grid steps are delayed by
//! `d = round(G * s) < G`:
//!
//! ```text
//! Grid index:   0           1               2           3
//! Tick pos:     0         G + d            2G        3G + d
//!               |<-- G+d -->|<--- G-d ----->|<-- G+d -->|
//! ```
//!
//! Because `d <= 0.75 * G < G`, swung grid points remain strictly increasing
//! (`pos(k) < pos(k + 1)`). Snapping to the nearest swung grid point guarantees:
//! - **Monotonicity**: `t1 <= t2` implies `q(t1) <= q(t2)`.
//! - **Idempotence** at `strength = 1.0`: `q(q(t)) == q(t)`.
//! - **Exact Integer Math**: [`quantize_tick_swung_checked`] operates purely in
//!   `u128` checked integer arithmetic (**CWE-190 / CWE-369**).

use crate::clip::{MidiClip, NoteEvent};
use crate::error::{
    validate_finite_range, validate_ppqn, TimelineError, MAX_GRID_TICKS, MAX_STRENGTH_MILLI,
    MAX_SWING, MAX_SWING_MILLI,
};

/// Standard musical rhythmic grid divisions (`1/1` through `1/64`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridDivision {
    /// Whole note (`1/1` = 4 quarter notes).
    Whole,
    /// Half note (`1/2` = 2 quarter notes).
    Half,
    /// Quarter note (`1/4` = 1 quarter note).
    Quarter,
    /// Eighth note (`1/8` = 1/2 quarter note).
    Eighth,
    /// Sixteenth note (`1/16` = 1/4 quarter note).
    Sixteenth,
    /// Thirty-second note (`1/32` = 1/8 quarter note).
    ThirtySecond,
    /// Sixty-fourth note (`1/64` = 1/16 quarter note).
    SixtyFourth,
}

impl GridDivision {
    /// Rational multiplier relative to a single quarter note `(numerator, denominator)`.
    #[inline]
    pub const fn quarter_ratio(self) -> (u64, u64) {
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

/// Grid rhythmic feel modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridModifier {
    /// Straight subdivision (`1/1`).
    Straight,
    /// Triplet subdivision (`2/3` of straight duration).
    Triplet,
    /// Dotted subdivision (`3/2` of straight duration).
    Dotted,
}

impl GridModifier {
    /// Rational modifier ratio `(numerator, denominator)`.
    #[inline]
    pub const fn ratio(self) -> (u64, u64) {
        match self {
            Self::Straight => (1, 1),
            Self::Triplet => (2, 3),
            Self::Dotted => (3, 2),
        }
    }
}

/// Validated quantization configuration.
///
/// Enforces:
/// - `strength in [0.0, 1.0]` (canonicalized `-0.0`/subnormals -> `+0.0`),
/// - `swing in [0.0, 0.75]` (MPC-style swing, canonicalized `-0.0`/subnormals -> `+0.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuantizeConfig {
    /// Base note division (`1/1`..`1/64`).
    pub division: GridDivision,
    /// Feel modifier (`Straight`, `Triplet`, `Dotted`).
    pub modifier: GridModifier,
    /// Quantize pull strength (`0.0..=1.0`).
    pub strength: f64,
    /// MPC-style swing amount (`0.0..=0.75`).
    pub swing: f64,
}

impl QuantizeConfig {
    /// Construct and validate a [`QuantizeConfig`].
    pub fn new(
        division: GridDivision,
        modifier: GridModifier,
        strength: f64,
        swing: f64,
    ) -> Result<Self, TimelineError> {
        let strength = validate_finite_range("strength", strength, 0.0, 1.0)?;
        let swing = validate_finite_range("swing", swing, 0.0, MAX_SWING)?;
        Ok(Self {
            division,
            modifier,
            strength,
            swing,
        })
    }
}

/// Compute exact integer grid step duration in ticks for `ppqn`, `division`, and `modifier`.
///
/// Rejects invalid `ppqn` and configurations where `ppqn` is too coarse to
/// yield at least 1 tick per grid step (**CWE-369**).
pub fn grid_ticks_checked(
    ppqn: u16,
    division: GridDivision,
    modifier: GridModifier,
) -> Result<u64, TimelineError> {
    let ppqn = validate_ppqn(ppqn)?;
    let (d_num, d_den) = division.quarter_ratio();
    let (m_num, m_den) = modifier.ratio();
    let num = u128::from(ppqn)
        .checked_mul(u128::from(d_num))
        .and_then(|v| v.checked_mul(u128::from(m_num)))
        .ok_or(TimelineError::ArithmeticOverflow {
            context: "grid_ticks_checked numerator",
        })?;
    let den = u128::from(d_den) * u128::from(m_den);
    let ticks = u64::try_from(num / den).map_err(|_| TimelineError::ArithmeticOverflow {
        context: "grid_ticks_checked result",
    })?;
    if ticks == 0 {
        return Err(TimelineError::InvalidParameter {
            field: "ppqn",
            reason: "grid step resolves to 0 ticks at this PPQN".to_string(),
        });
    }
    if ticks > MAX_GRID_TICKS {
        return Err(TimelineError::InvalidParameter {
            field: "grid_ticks",
            reason: format!("grid step {ticks} exceeds MAX_GRID_TICKS ({MAX_GRID_TICKS})"),
        });
    }
    Ok(ticks)
}

#[inline]
fn swung_grid_pos(idx: u128, g: u128, swing_delay: u128) -> u128 {
    let base = idx * g;
    if idx % 2 == 1 {
        base + swing_delay
    } else {
        base
    }
}

/// Pure Warrant-bound integer quantize & MPC-style swing kernel.
///
/// - `grid_ticks in 1..=MAX_GRID_TICKS`,
/// - `strength_milli in 0..=1000`,
/// - `swing_milli in 0..=750`.
///
/// Returns `Ok((quantized_tick, target_grid_index))`.
pub fn quantize_tick_swung_checked(
    tick: u64,
    grid_ticks: u64,
    strength_milli: u16,
    swing_milli: u16,
) -> Result<(u64, u64), TimelineError> {
    if grid_ticks == 0 || grid_ticks > MAX_GRID_TICKS {
        return Err(TimelineError::InvalidParameter {
            field: "grid_ticks",
            reason: format!("grid_ticks {grid_ticks} out of range 1..={MAX_GRID_TICKS}"),
        });
    }
    if strength_milli > MAX_STRENGTH_MILLI {
        return Err(TimelineError::InvalidParameter {
            field: "strength_milli",
            reason: format!("strength_milli {strength_milli} exceeds {MAX_STRENGTH_MILLI}"),
        });
    }
    if swing_milli > MAX_SWING_MILLI {
        return Err(TimelineError::InvalidParameter {
            field: "swing_milli",
            reason: format!("swing_milli {swing_milli} exceeds {MAX_SWING_MILLI}"),
        });
    }

    let g = u128::from(grid_ticks);
    let t = u128::from(tick);
    let swing_delay = (g * u128::from(swing_milli) + 500) / 1_000;

    let base_idx = t / g;
    let c0 = base_idx.saturating_sub(1);
    let c1 = base_idx;
    let c2 = base_idx + 1;

    let p0 = swung_grid_pos(c0, g, swing_delay);
    let p1 = swung_grid_pos(c1, g, swing_delay);
    let p2 = swung_grid_pos(c2, g, swing_delay);

    let d0 = t.abs_diff(p0);
    let d1 = t.abs_diff(p1);
    let d2 = t.abs_diff(p2);

    let (best01_idx, best01_dist) = if d1 <= d0 { (c1, d1) } else { (c0, d0) };
    let best_idx = if d2 <= best01_dist { c2 } else { best01_idx };
    let target = swung_grid_pos(best_idx, g, swing_delay);

    let sm = u128::from(strength_milli);
    let q = if target >= t {
        t + ((target - t) * sm + 500) / 1_000
    } else {
        t - ((t - target) * sm + 500) / 1_000
    };

    let q_u64 = u64::try_from(q).map_err(|_| TimelineError::ArithmeticOverflow {
        context: "quantize_tick_swung_checked tick",
    })?;
    let idx_u64 = u64::try_from(best_idx).map_err(|_| TimelineError::ArithmeticOverflow {
        context: "quantize_tick_swung_checked grid index",
    })?;
    Ok((q_u64, idx_u64))
}

/// Quantize a single tick using `QuantizeConfig` and `ppqn`.
pub fn quantize_tick(
    tick: u64,
    ppqn: u16,
    config: &QuantizeConfig,
) -> Result<u64, TimelineError> {
    let clean = QuantizeConfig::new(
        config.division,
        config.modifier,
        config.strength,
        config.swing,
    )?;
    let grid_ticks = grid_ticks_checked(ppqn, clean.division, clean.modifier)?;
    let strength_milli = (clean.strength * 1_000.0).round() as u16;
    let swing_milli = (clean.swing * 1_000.0).round() as u16;
    let (q, _) = quantize_tick_swung_checked(tick, grid_ticks, strength_milli, swing_milli)?;
    Ok(q)
}

/// Non-destructively quantize all notes in a [`MidiClip`], returning a new
/// validated [`MidiClip`] without mutating the source clip.
///
/// Rejects if quantization causes same-`(channel, note)` collisions or tick overflow.
pub fn quantize_midi_clip(
    clip: &MidiClip,
    ppqn: u16,
    config: &QuantizeConfig,
) -> Result<MidiClip, TimelineError> {
    let clean = QuantizeConfig::new(
        config.division,
        config.modifier,
        config.strength,
        config.swing,
    )?;
    let grid_ticks = grid_ticks_checked(ppqn, clean.division, clean.modifier)?;
    let strength_milli = (clean.strength * 1_000.0).round() as u16;
    let swing_milli = (clean.swing * 1_000.0).round() as u16;

    let mut out_events = Vec::with_capacity(clip.events().len());
    let mut max_end = clip.length_ticks();
    for ev in clip.events() {
        let (new_start, _) =
            quantize_tick_swung_checked(ev.start_tick, grid_ticks, strength_milli, swing_milli)?;
        let new_note = NoteEvent::new(
            new_start,
            ev.duration_ticks,
            ev.channel,
            ev.note,
            ev.velocity,
            ev.pitch_bend_cents,
            ev.timbre,
            ev.pressure,
        )?;
        let end = new_note.end_tick()?;
        if end > max_end {
            max_end = end;
        }
        out_events.push(new_note);
    }

    MidiClip::new(max_end, out_events)
}
