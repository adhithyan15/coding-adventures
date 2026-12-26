//! Deliberate defects, for unit tests only (`cfg(test)`): each switch brings
//! back one bug that a numbered property must notice. The default is all off,
//! per thread.

use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flaws {
    /// KW-P1.
    pub(crate) one_pass: bool,
    /// KW-P2.
    pub(crate) step_one_byte: bool,
    /// KW-P3.
    pub(crate) compares_first_byte_only: bool,
    /// KW-P4.
    pub(crate) releases_on_failure: bool,
    /// KW-P5.
    pub(crate) partial_units_accepted: bool,
    /// KW-P6.
    pub(crate) one_unit_accepted: bool,
    /// KW-P7.
    pub(crate) debug_shows_the_key: bool,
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
