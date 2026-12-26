//! Deliberate defects, for unit tests only (`cfg(test)`): each switch brings
//! back one bug that a numbered property of PRN03 must notice. The default is
//! all off, per thread.

use core::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flaws {
    /// DI-P1.
    pub(crate) row_restarts_per_call: bool,
    /// DI-P2.
    pub(crate) whole_frame_per_read: bool,
    /// DI-P3.
    pub(crate) garbage_consumes_nothing: bool,
    /// DI-P4.
    pub(crate) page_end_marked_command: bool,
    /// DI-P5.
    pub(crate) asks_in_any_phase: bool,
    /// DI-P6.
    pub(crate) failure_forgotten: bool,
    /// DI-P7.
    pub(crate) leftover_rows_ignored: bool,
    /// DI-P8.
    pub(crate) expected_lines_ignored: bool,
    /// DI-P9.
    pub(crate) unknown_errors_ignored: bool,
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
