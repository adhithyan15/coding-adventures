//! Deliberate defects, so that each numbered property can be shown to fail.
//!
//! This file is compiled only for the crate's own unit tests. A property that
//! never fails proves nothing: it might compare a value with itself. So every
//! property is run twice, once on the code as built (it must pass) and once
//! with exactly one of these defects switched on (it must not).
//!
//! The switch is per thread, because the test harness runs tests in parallel,
//! and it is restored when the closure returns or unwinds.

use std::cell::Cell;

/// One field per way to get it wrong. All false is the code as built.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flaws {
    pub(crate) swap_sides_orientation: bool,
    pub(crate) trust_length: bool,
    pub(crate) last_severity_wins: bool,
    pub(crate) no_cleared: bool,
    pub(crate) no_overflow_change: bool,
    pub(crate) lowercase_alias: bool,
    pub(crate) delta_by_age: bool,
    pub(crate) apply_drops_system: bool,
    pub(crate) ready_when_stale: bool,
    pub(crate) drop_unmapped: bool,
    pub(crate) decode_keeps_reserved: bool,
    pub(crate) report_adds_inputs: bool,
    pub(crate) fixed_loaded_wins: bool,
    pub(crate) loaded_by_width_only: bool,
    pub(crate) skip_validation: bool,
    pub(crate) stopped_is_silent: bool,
}

std::thread_local! {
    static ON: Cell<Flaws> = Cell::new(Flaws::default());
}

/// What is switched on in this thread.
pub(crate) fn current() -> Flaws {
    ON.with(Cell::get)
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
