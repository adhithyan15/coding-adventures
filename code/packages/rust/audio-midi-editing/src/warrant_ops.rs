//! Exact-domain integer operations corresponding 1-to-1 with
//! `code/specs/audio-midi-editing.warrant`.
//!
//! Every function in this module uses pure integer arithmetic (`u128` / `i128`)
//! with explicit overflow, zero-division, and bound checks matching the
//! Warrant v1 contract.

use crate::error::{
    MidiEditError, MAX_ALLOC_BYTES, MAX_EVENTS, MAX_GRID_TICKS, MAX_MPE_BEND_RANGE_SEMITONES,
    MAX_PPQN, MAX_SWING_MILLI, MAX_WORK_BUDGET,
};

/// Exact-domain validation of MIDI `(note, velocity, channel)`.
pub fn validate_midi_note_nat(
    note: u128,
    velocity: u128,
    channel: u128,
) -> Result<u128, MidiEditError> {
    if channel > 15 {
        return Err(MidiEditError::InvalidParameter {
            field: "channel",
            reason: format!("channel {channel} out of 0..=15"),
        });
    }
    if note > 127 {
        return Err(MidiEditError::InvalidParameter {
            field: "note",
            reason: format!("note {note} out of 0..=127"),
        });
    }
    if velocity > 127 {
        return Err(MidiEditError::InvalidParameter {
            field: "velocity",
            reason: format!("velocity {velocity} out of 0..=127"),
        });
    }
    Ok(note)
}

/// Exact-domain validation of PPQN (`1..=32_767`).
pub fn validate_ppqn_nat(ppqn: u128) -> Result<u128, MidiEditError> {
    if ppqn == 0 {
        return Err(MidiEditError::ZeroDivision { field: "ppqn" });
    }
    if ppqn > u128::from(MAX_PPQN) {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_PPQN",
            actual: u64::try_from(ppqn).unwrap_or(u64::MAX),
            max: u64::from(MAX_PPQN),
        });
    }
    Ok(ppqn)
}

/// Exact-domain check that `current_events + delta_events <= MAX_EVENTS`.
pub fn validate_event_budget_nat(
    current_events: u128,
    delta_events: u128,
) -> Result<u128, MidiEditError> {
    let sum = current_events
        .checked_add(delta_events)
        .ok_or(MidiEditError::ArithmeticOverflow {
            context: "validate_event_budget_nat",
        })?;
    if sum > MAX_EVENTS as u128 {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_EVENTS",
            actual: u64::try_from(sum).unwrap_or(u64::MAX),
            max: MAX_EVENTS as u64,
        });
    }
    Ok(sum)
}

/// Exact-domain tuplet grid tick computation:
/// `ticks = (ppqn * quarter_num * tuplet_normal) / (quarter_den * tuplet_actual)`.
pub fn compute_tuplet_grid_ticks_nat(
    ppqn: u128,
    quarter_num: u128,
    quarter_den: u128,
    tuplet_normal: u128,
    tuplet_actual: u128,
) -> Result<u128, MidiEditError> {
    if ppqn == 0 {
        return Err(MidiEditError::ZeroDivision { field: "ppqn" });
    }
    if quarter_den == 0 {
        return Err(MidiEditError::ZeroDivision {
            field: "quarter_den",
        });
    }
    if tuplet_actual == 0 {
        return Err(MidiEditError::ZeroDivision {
            field: "tuplet_actual",
        });
    }
    if ppqn > u128::from(MAX_PPQN) {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_PPQN",
            actual: u64::try_from(ppqn).unwrap_or(u64::MAX),
            max: u64::from(MAX_PPQN),
        });
    }
    if quarter_num == 0 || quarter_num > 4 {
        return Err(MidiEditError::InvalidParameter {
            field: "quarter_num",
            reason: format!("quarter_num {quarter_num} out of 1..=4"),
        });
    }
    if quarter_den > 16 {
        return Err(MidiEditError::InvalidParameter {
            field: "quarter_den",
            reason: format!("quarter_den {quarter_den} out of 1..=16"),
        });
    }
    if tuplet_normal == 0 || tuplet_normal > 64 {
        return Err(MidiEditError::InvalidParameter {
            field: "tuplet_normal",
            reason: format!("tuplet_normal {tuplet_normal} out of 1..=64"),
        });
    }
    if tuplet_actual > 64 {
        return Err(MidiEditError::InvalidParameter {
            field: "tuplet_actual",
            reason: format!("tuplet_actual {tuplet_actual} out of 1..=64"),
        });
    }
    let num = ppqn
        .checked_mul(quarter_num)
        .and_then(|v| v.checked_mul(tuplet_normal))
        .ok_or(MidiEditError::ArithmeticOverflow {
            context: "compute_tuplet_grid_ticks_nat numerator",
        })?;
    let den = quarter_den
        .checked_mul(tuplet_actual)
        .ok_or(MidiEditError::ArithmeticOverflow {
            context: "compute_tuplet_grid_ticks_nat denominator",
        })?;
    let ticks = num / den;
    if ticks == 0 {
        return Err(MidiEditError::InvalidParameter {
            field: "ppqn",
            reason: "tuplet grid division resolved to 0 ticks".to_string(),
        });
    }
    Ok(ticks)
}

/// Exact-domain swung quantization matching `quantize_tick_swung_nat` in
/// `audio-midi-editing.warrant`.
pub fn quantize_tick_swung_nat(
    tick: i128,
    grid_ticks: i128,
    strength_milli: i128,
    swing_milli: i128,
) -> Result<i128, MidiEditError> {
    if grid_ticks <= 0 {
        return Err(MidiEditError::ZeroDivision {
            field: "grid_ticks",
        });
    }
    if grid_ticks > i128::from(MAX_GRID_TICKS) {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_GRID_TICKS",
            actual: u64::try_from(grid_ticks).unwrap_or(u64::MAX),
            max: MAX_GRID_TICKS,
        });
    }
    if tick < 0 {
        return Err(MidiEditError::InvalidParameter {
            field: "tick",
            reason: format!("tick {tick} must be >= 0"),
        });
    }
    if !(0..=1000).contains(&strength_milli) {
        return Err(MidiEditError::InvalidParameter {
            field: "strength_milli",
            reason: format!("strength_milli {strength_milli} out of 0..=1000"),
        });
    }
    if !(0..=i128::from(MAX_SWING_MILLI)).contains(&swing_milli) {
        return Err(MidiEditError::InvalidParameter {
            field: "swing_milli",
            reason: format!("swing_milli {swing_milli} out of 0..={MAX_SWING_MILLI}"),
        });
    }

    let delay = (grid_ticks * swing_milli + 500) / 1000;
    let swung_pos = |idx: i128| -> i128 {
        let base = idx * grid_ticks;
        if idx % 2 == 1 {
            base + delay
        } else {
            base
        }
    };

    let base_idx = tick / grid_ticks;
    let c0 = if base_idx > 0 { base_idx - 1 } else { 0 };
    let c1 = base_idx;
    let c2 = base_idx + 1;

    let d0 = (tick - swung_pos(c0)).abs();
    let d1 = (tick - swung_pos(c1)).abs();
    let d2 = (tick - swung_pos(c2)).abs();

    let (best01_idx, best01_dist) = if d1 <= d0 { (c1, d1) } else { (c0, d0) };
    let best_idx = if d2 <= best01_dist { c2 } else { best01_idx };
    let target = swung_pos(best_idx);

    let out = if target >= tick {
        tick + ((target - tick) * strength_milli + 500) / 1000
    } else {
        tick - ((tick - target) * strength_milli + 500) / 1000
    };
    Ok(out)
}

/// Exact-domain 14-bit MPE pitch-bend computation from signed integer cent offset.
pub fn mpe_bend_14_signed_nat(
    is_neg: u128,
    abs_cents: u128,
    bend_range: u128,
) -> Result<i128, MidiEditError> {
    if bend_range == 0 {
        return Err(MidiEditError::ZeroDivision {
            field: "bend_range",
        });
    }
    if bend_range > u128::from(MAX_MPE_BEND_RANGE_SEMITONES) {
        return Err(MidiEditError::InvalidParameter {
            field: "bend_range",
            reason: format!(
                "bend_range {bend_range} out of 1..={MAX_MPE_BEND_RANGE_SEMITONES}"
            ),
        });
    }
    if is_neg > 1 {
        return Err(MidiEditError::InvalidParameter {
            field: "is_neg",
            reason: format!("is_neg {is_neg} must be 0 or 1"),
        });
    }
    let max_cents = bend_range * 100;
    if abs_cents > max_cents {
        return Err(MidiEditError::OutOfBounds {
            context: "mpe_bend_14_signed_nat abs_cents",
        });
    }
    let delta = (abs_cents * 8192) / max_cents;
    let out = if is_neg == 0 {
        let raw = 8192 + delta;
        if raw > 16383 {
            16383
        } else {
            raw as i128
        }
    } else if delta > 8192 {
        0
    } else {
        (8192 - delta) as i128
    };
    Ok(out)
}

/// Exact-domain iterative RDP loop-step & stack-depth guard (`steps < 2 * N`).
pub fn rdp_step_budget_nat(
    point_count: u128,
    steps_taken: u128,
    stack_depth: u128,
) -> Result<u128, MidiEditError> {
    if point_count > MAX_EVENTS as u128 {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_EVENTS",
            actual: u64::try_from(point_count).unwrap_or(u64::MAX),
            max: MAX_EVENTS as u64,
        });
    }
    if stack_depth > point_count {
        return Err(MidiEditError::OutOfBounds {
            context: "rdp_step_budget_nat stack_depth",
        });
    }
    let max_steps = point_count
        .checked_mul(2)
        .ok_or(MidiEditError::ArithmeticOverflow {
            context: "rdp_step_budget_nat max_steps",
        })?;
    if steps_taken >= max_steps {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_RDP_STEPS",
            actual: u64::try_from(steps_taken).unwrap_or(u64::MAX),
            max: u64::try_from(max_steps).unwrap_or(u64::MAX),
        });
    }
    Ok(steps_taken + 1)
}

/// Exact-domain non-rollback work & allocation budget update.
pub fn charge_work_and_alloc_nat(
    work_rem: u128,
    work_cost: u128,
    alloc_used: u128,
    alloc_delta: u128,
) -> Result<(i128, i128), MidiEditError> {
    if work_rem > u128::from(MAX_WORK_BUDGET) {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            actual: u64::try_from(work_rem).unwrap_or(u64::MAX),
            max: MAX_WORK_BUDGET,
        });
    }
    if alloc_used > MAX_ALLOC_BYTES as u128 {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            actual: u64::try_from(alloc_used).unwrap_or(u64::MAX),
            max: MAX_ALLOC_BYTES as u64,
        });
    }
    if work_cost > work_rem {
        return Err(MidiEditError::WorkBudgetExhausted {
            requested: u64::try_from(work_cost).unwrap_or(u64::MAX),
            remaining: work_rem as u64,
        });
    }
    let next_alloc = alloc_used
        .checked_add(alloc_delta)
        .ok_or(MidiEditError::ArithmeticOverflow {
            context: "charge_work_and_alloc_nat alloc",
        })?;
    if next_alloc > MAX_ALLOC_BYTES as u128 {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            actual: u64::try_from(next_alloc).unwrap_or(u64::MAX),
            max: MAX_ALLOC_BYTES as u64,
        });
    }
    Ok(((work_rem - work_cost) as i128, next_alloc as i128))
}
