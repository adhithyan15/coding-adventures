//! Deliberate defects, for unit tests only (`cfg(test)`): each switch brings
//! back one bug that a numbered property must notice. The default is all off,
//! per thread.

use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flaws {
    /// CM-P1.
    pub(crate) reduction_always: bool,
    /// CM-P2.
    pub(crate) empty_is_complete: bool,
    /// CM-P3.
    pub(crate) new_piece_overwrites: bool,
    /// CM-P4.
    pub(crate) stale_padding: bool,
    /// CM-P5.
    pub(crate) compares_first_byte_only: bool,
    /// CM-P6.
    pub(crate) truncates_the_tail: bool,
    /// CM-P7.
    pub(crate) prf_always_derives: bool,
    /// CM-P8.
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
