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
