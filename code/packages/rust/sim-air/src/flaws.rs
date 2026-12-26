//! Deliberate defects, for unit tests only (`cfg(test)`): each switch brings
//! back one bug that a numbered property must notice. The default is all off,
//! per thread.

use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flaws {
    /// AIR-P1.
    pub(crate) draws_from_outside_the_run: bool,
    /// AIR-P3.
    pub(crate) draws_in_sequence: bool,
    /// AIR-P4.
    pub(crate) no_half_duplex: bool,
    /// AIR-P5.
    pub(crate) delivered_at_start: bool,
    /// AIR-P6.
    pub(crate) silent_alteration: bool,
    /// AIR-P7.
    pub(crate) first_one_wins: bool,
    /// AIR-P9.
    pub(crate) partition_at_transmit_only: bool,
    /// AIR-P10.
    pub(crate) timer_rounds_down: bool,
    /// AIR-P11.
    pub(crate) limit_checked_late: bool,
    /// AIR-P12.
    pub(crate) forgets_unfired: bool,
    /// AIR-P13.
    pub(crate) loss_without_record: bool,
    /// AIR-P14.
    pub(crate) clock_recomputed: bool,
    /// AIR-P15.
    pub(crate) end_after_arrivals: bool,
    /// AIR-P16.
    pub(crate) words_mixed_backwards: bool,
    /// AIR-P16.
    pub(crate) closed_intervals: bool,
    /// AIR-P17.
    pub(crate) clear_ignored: bool,
    /// SA-1.
    pub(crate) accepts_endless_periods: bool,
    /// SA-2.
    pub(crate) fires_without_effect: bool,
    /// SA-3.
    pub(crate) uncapped_reception: bool,
    /// SA-3.
    pub(crate) work_not_counted: bool,
    /// SA-4.
    pub(crate) forgets_ended_power: bool,
    /// SA-5.
    pub(crate) accepts_a_null_hold: bool,
}

std::thread_local! {
    static ON: Cell<Flaws> = Cell::new(Flaws::default());
    static OUTSIDE: Cell<u64> = const { Cell::new(0) };
}

/// What is switched on in this thread.
pub(crate) fn current() -> Flaws {
    ON.with(Cell::get)
}

/// A counter that outlives a run: what a run must never draw from.
pub(crate) fn next_outside() -> u64 {
    OUTSIDE.with(|c| {
        c.set(c.get() + 1);
        c.get()
    })
}

/// Puts the previous setting back, also when the closure panics.
struct Restore(Flaws);

impl Drop for Restore {
    fn drop(&mut self) {
        ON.with(|on| on.set(self.0));
    }
}

/// Runs `body` with these defects switched on.
pub(crate) fn with_flaws<R>(flaws: Flaws, body: impl FnOnce() -> R) -> R {
    let _restore = Restore(ON.with(|on| on.replace(flaws)));
    body()
}
