//! Deliberate defects, for unit tests only (`cfg(test)`): each switch brings
//! back one bug that a numbered property must notice. The default is all off,
//! per thread.

use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flaws {
    /// PB-P1.
    pub(crate) keeps_only_the_last: bool,
    /// PB-P2.
    pub(crate) index_from_zero: bool,
    /// PB-P3.
    pub(crate) one_round_short: bool,
    /// PB-P4.
    pub(crate) always_derives_the_key: bool,
    /// PB-P5.
    pub(crate) drops_the_partial_block: bool,
    /// PB-P6.
    pub(crate) floor_ignored: bool,
    /// PB-P7.
    pub(crate) ceilings_ignored: bool,
    /// PB-P8.
    pub(crate) writes_before_checking: bool,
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
