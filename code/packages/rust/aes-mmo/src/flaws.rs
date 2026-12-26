//! Deliberate defects, for unit tests only (`cfg(test)`): each switch brings
//! back one bug that a numbered property must notice. The default is all off,
//! per thread.

use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flaws {
    /// MMO-P1.
    pub(crate) no_feed_forward: bool,
    /// MMO-P2.
    pub(crate) no_extra_block: bool,
    /// MMO-P3.
    pub(crate) always_short_length: bool,
    /// MMO-P4.
    pub(crate) new_piece_overwrites: bool,
    /// MMO-P5.
    pub(crate) length_unchecked: bool,
    /// MMO-P6.
    pub(crate) long_key_truncated: bool,
    /// MMO-P7.
    pub(crate) compares_first_byte_only: bool,
    /// MMO-P8.
    pub(crate) crc_ignored: bool,
    /// MMO-P9.
    pub(crate) any_code_length: bool,
    /// MMO-P10.
    pub(crate) link_key_without_crc: bool,
    /// MMO-P11.
    pub(crate) debug_shows_secrets: bool,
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
