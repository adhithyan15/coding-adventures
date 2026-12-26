//! Deliberate defects, for unit tests only (`cfg(test)`): each switch brings
//! back one bug that a numbered property must notice. The default is all off,
//! per thread.

use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flaws {
    /// PRV-P28.
    pub(crate) accepts_weaker: bool,
    /// PRV-P28.
    pub(crate) accepts_unknown: bool,
    /// PRV-P28.
    pub(crate) accepts_unprotected: bool,
    /// PRV-P29.
    pub(crate) no_deadline: bool,
    /// PRV-P29.
    pub(crate) unbounded_retry: bool,
    /// NJ-P1.
    pub(crate) silent_cancel: bool,
    /// NJ-P1.
    pub(crate) second_result: bool,
    /// NJ-P2.
    pub(crate) ignores_required: bool,
    /// NJ-P3.
    pub(crate) skips_gateway: bool,
    /// NJ-P4.
    pub(crate) ignores_loss: bool,
    /// NJ-P5.
    pub(crate) no_restore_retry: bool,
    /// NJ-P5.
    pub(crate) backoff_unbounded: bool,
    /// PRV-P31.
    pub(crate) prints_secret: bool,
    /// PRV-P46.
    pub(crate) reserved_bits_ignored: bool,
    /// NJ-P6.
    pub(crate) unbounded_scan: bool,
    /// NJ-P7.
    pub(crate) ignores_failed_leave: bool,
    /// NJ-P8.
    pub(crate) forgets_trial_on_replace: bool,
    /// NJ-P9.
    pub(crate) ignores_release_failure: bool,
    /// PRV-P29 and P30.
    pub(crate) events_before_deadlines: bool,
    /// NJ-P10.
    pub(crate) blocks_on_both: bool,
    /// PRV-P41.
    pub(crate) recheck_trusts_silence: bool,
    /// PRV-P41.
    pub(crate) recheck_skips_probes: bool,
    /// NJ-P12.
    pub(crate) abandons_before_refusing: bool,
    /// PRV-P41.
    pub(crate) drain_error_is_silence: bool,
    /// NJ-P11.
    pub(crate) scan_restarts_backoff: bool,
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
