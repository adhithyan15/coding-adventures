//! Power without floating point (RAD01 section 5.2).
//!
//! Levels are whole hundredths of a dBm. To add two signals they must be
//! turned into linear power: here a `u128` count of yoctowatts (10^-24 W).
//!
//! ```text
//!   level L in cdBm  =  10^(L / 1000) mW  =  10^((L + 21000) / 1000) yW
//!
//!   n = L + 21000,  decades = n / 1000,  k = n % 1000
//!   power = table[k] * 10^decades / 10^9
//! ```

use alloc::vec::Vec;

use crate::table::TEN_TO_THE;

/// The fixed-point scale of the table.
pub(crate) const SCALE: u128 = 1_000_000_000;

/// Levels below this are no power at all.
const FLOOR_CDBM: i32 = -21_000;
/// The highest level used: inputs are validated well below it.
const CEILING_CDBM: i32 = 5_000;

/// `10^(value / 1000)` in fixed point; `value` up to 26,000.
fn exp10(value: u32) -> u128 {
    let entry = u128::from(TEN_TO_THE[(value % 1000) as usize]);
    entry * 10u128.pow(value / 1000)
}

/// A level as linear power in yoctowatts.
pub(crate) fn linear(cdbm: i32) -> u128 {
    if cdbm < FLOOR_CDBM {
        return 0;
    }
    exp10((cdbm.min(CEILING_CDBM) - FLOOR_CDBM) as u32) / SCALE
}

/// Whether `signal >= sum * 10^(margin / 1000)`. A product too large to hold
/// means the signal cannot reach it.
pub(crate) fn beats(signal: u128, sum: u128, margin_cdb: u32) -> bool {
    signal.saturating_mul(SCALE) >= sum.saturating_mul(exp10(margin_cdb))
}

/// The signal to interference ratio in whole dB: the largest `k` from 0 to 60
/// that [`beats`] still holds for; 0 also when it holds for none.
pub(crate) fn sir_db(signal: u128, sum: u128) -> u8 {
    (1..=60u8)
        .take_while(|&k| beats(signal, sum, u32::from(k) * 100))
        .last()
        .unwrap_or(0)
}

/// The sum of noise and other power as it changes over time.
///
/// Built from the stretches of constant power by one sweep over their sorted
/// edges with a running sum, so `n` stretches cost `n log n` to build and
/// `log n` to read at an instant, however they overlap.
///
/// ```text
///   stretches   |---- 3 ----|
///                     |-- 2 --------|
///   sum         0 --3-5-------2-----0      (plus the noise)
/// ```
pub(crate) struct Levels {
    noise: u128,
    /// `(from, sum from then on)`, times ascending and distinct.
    steps: Vec<(u64, u128)>,
}

impl Levels {
    /// `others` are `(start, end, power)`, on from `start` and off at `end`.
    pub(crate) fn new(others: &[(u64, u64, u128)], noise: u128) -> Self {
        let mut edges = Vec::with_capacity(others.len() * 2);
        for &(start, end, power) in others {
            // The defect of AIR-P16: a stretch that still holds at its end.
            let end = end.saturating_add(u64::from(flawed!(closed_intervals)));
            if start < end {
                edges.push((start, false, power));
                edges.push((end, true, power));
            }
        }
        // At one instant, what starts is added before what ends is taken away.
        edges.sort_unstable();
        let mut steps: Vec<(u64, u128)> = Vec::new();
        let mut sum = noise;
        for (at, ends, power) in edges {
            sum = match ends {
                false => sum.saturating_add(power),
                true if flawed!(forgets_ended_power) => sum,
                true => sum.saturating_sub(power),
            };
            match steps.last_mut() {
                Some(last) if last.0 == at => last.1 = sum,
                _ => steps.push((at, sum)),
            }
        }
        Self { noise, steps }
    }

    /// The sum at instant `t`.
    pub(crate) fn at(&self, t: u64) -> u128 {
        let after = self.steps.partition_point(|step| step.0 <= t);
        after.checked_sub(1).map_or(self.noise, |i| self.steps[i].1)
    }

    /// Whether `holds` for every sum there is during `[start, end)`.
    pub(crate) fn all(&self, start: u64, end: u64, holds: impl Fn(u128) -> bool) -> bool {
        let first = self.steps.partition_point(|step| step.0 <= start);
        holds(self.at(start))
            && self.steps[first..]
                .iter()
                .take_while(|step| step.0 < end || flawed!(closed_intervals) && step.0 == end)
                .all(|step| holds(step.1))
    }
}
