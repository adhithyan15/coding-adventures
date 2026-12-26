//! A device's own clock (RAD01 section 4): piecewise linear in air time.
//!
//! ```text
//!   local(t) = L0 + floor((t - t0) * (10^9 + drift) / 10^9)
//! ```
//!
//! A change of drift or a jump first moves `(t0, L0)` to now, so local time
//! never goes backwards.

/// Drift is at most 500 parts per million either way.
pub(crate) const MAX_DRIFT_PPB: i32 = 500_000;
const BILLION: u128 = 1_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DeviceClock {
    t0: u64,
    l0: u64,
    drift_ppb: i32,
}

impl DeviceClock {
    pub(crate) fn new(offset_ns: u64, drift_ppb: i32) -> Self {
        Self {
            t0: 0,
            l0: offset_ns,
            drift_ppb,
        }
    }

    fn rate(&self) -> u128 {
        (BILLION as i64 + i64::from(self.drift_ppb)) as u128
    }

    /// Local nanoseconds at air time `t`, which is not before the last change.
    pub(crate) fn local(&self, t: u64) -> u64 {
        if flawed!(clock_recomputed) {
            let drift = i128::from(self.drift_ppb) * i128::from(t) / BILLION as i128;
            return (i128::from(self.l0) - i128::from(self.t0) + i128::from(t) + drift) as u64;
        }
        let elapsed = u128::from(t.saturating_sub(self.t0)) * self.rate() / BILLION;
        self.l0.saturating_add(elapsed as u64)
    }

    /// The earliest air time at which local time has reached `target`.
    pub(crate) fn air_time_for(&self, target: u64) -> u64 {
        let want = u128::from(target.saturating_sub(self.l0)) * BILLION;
        let elapsed = if flawed!(timer_rounds_down) {
            want / self.rate()
        } else {
            want.div_ceil(self.rate())
        };
        self.t0
            .saturating_add(u64::try_from(elapsed).unwrap_or(u64::MAX))
    }

    /// Change point at air time `t`: add `jump` and take a new drift.
    pub(crate) fn change(&mut self, t: u64, jump: u64, drift_ppb: Option<i32>) {
        let local = self.local(t).saturating_add(jump);
        self.t0 = t;
        self.l0 = local;
        self.drift_ppb = drift_ppb.unwrap_or(self.drift_ppb);
    }
}
