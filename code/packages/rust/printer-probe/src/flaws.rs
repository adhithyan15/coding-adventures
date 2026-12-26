//! Deliberate defects, for unit tests only (`cfg(test)`): each switch brings
//! back one bug that a numbered property must notice. The default is all off,
//! per thread.

use core::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flaws {
    /// PP-P1.
    pub(crate) any_vendor_is_ours: bool,
    /// PP-P2.
    pub(crate) interface_not_required: bool,
    /// PP-P3.
    pub(crate) names_may_disagree: bool,
    /// PP-P3.
    pub(crate) unreadable_id_ignored: bool,
    /// PP-P4.
    pub(crate) reply_model_ignored: bool,
    /// PP-P5.
    pub(crate) first_of_several_picked: bool,
    /// PP-P6.
    pub(crate) bad_reply_is_ready: bool,
    /// PP-P7.
    pub(crate) problems_ignored: bool,
    /// PP-P8.
    pub(crate) die_cut_accepted: bool,
    /// PP-P8.
    pub(crate) one_width_only: bool,
    /// PP-P9.
    pub(crate) a_disk_may_print: bool,
    /// PP-P10.
    pub(crate) names_unscrubbed: bool,
    /// PP-P11.
    pub(crate) query_prints: bool,
    /// PP-P12.
    pub(crate) asks_every_device: bool,
    /// PP-P13.
    pub(crate) failed_query_ignored: bool,
    /// PP-P14.
    pub(crate) other_kinds_accepted: bool,
    /// PP-P15.
    pub(crate) drain_skipped: bool,
    /// PP-P15.
    pub(crate) noisy_input_ignored: bool,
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
