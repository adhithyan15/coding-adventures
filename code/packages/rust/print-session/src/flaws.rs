//! Deliberate defects, switched on one at a time by the unit tests to show
//! that a property would notice. Compiled only under `cfg(test)`.

use std::cell::Cell;

#[derive(Clone, Copy, Default)]
pub(crate) struct Flaws {
    pub any_result_accepted: bool,
    pub lapses_ignored: bool,
    pub torn_step_forgotten: bool,
    pub die_cut_is_a_roll: bool,
    pub media_by_width_only: bool,
    pub late_reply_believed: bool,
    pub late_write_believed: bool,
    pub end_overwritten: bool,
    pub failed_write_repeated: bool,
    pub readiness_unchecked: bool,
    pub inferred_taken_as_report: bool,
    pub direction_ignored: bool,
    pub accepted_is_printed: bool,
    pub failure_after_bytes_is_clean: bool,
    pub latch_ignored: bool,
    pub polls_unbounded: bool,
    pub queries_while_printing: bool,
    pub hold_ignored: bool,
    pub stream_pages_unawaited: bool,
    pub dry_run_skipped: bool,
    pub other_model_accepted: bool,
    pub stale_completion_counted: bool,
    pub busy_latch_ignored: bool,
    pub connect_while_held: bool,
    pub refused_start_takes_over: bool,
    pub other_job_accepted: bool,
    pub persisted_doubt_dropped: bool,
    pub busy_counts_for_every_page: bool,
    pub last_look_busy_ignored: bool,
    pub missing_pages_are_printed: bool,
    pub connect_skipped_when_printing: bool,
    pub abandoned_unsent_is_clean: bool,
}

std::thread_local! {
    static CURRENT: Cell<Flaws> = Cell::new(Flaws::default());
}

pub(crate) fn current() -> Flaws {
    CURRENT.with(Cell::get)
}

/// Runs `body` with `flaws` switched on for this thread.
pub(crate) fn with_flaws<T>(flaws: Flaws, body: impl FnOnce() -> T) -> T {
    struct Restore(Flaws);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.with(|c| c.set(self.0));
        }
    }
    let _restore = Restore(CURRENT.with(|c| c.replace(flaws)));
    body()
}
