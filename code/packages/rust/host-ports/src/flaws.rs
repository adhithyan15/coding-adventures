//! Deliberate defects, for unit tests only (`cfg(test)`): each switch brings
//! back one bug that a numbered property must notice. The default is all off,
//! per thread.

use core::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flaws {
    /// HP-P1.
    pub(crate) forced_death_ignored: bool,
    /// HP-P2.
    pub(crate) debug_shows_device_bytes: bool,
    /// HP-P3.
    pub(crate) replace_in_two_steps: bool,
    /// HP-P4.
    pub(crate) reply_limit_ignored: bool,
    /// HP-P5.
    pub(crate) epochs_restart: bool,
    /// HP-P6.
    pub(crate) random_unbounded: bool,
    /// HP-P7.
    pub(crate) requests_never_expire: bool,
    /// HP-P8.
    pub(crate) url_userinfo_shown: bool,
    /// HP-P9.
    pub(crate) names_not_scrubbed: bool,
    /// HP-P10.
    pub(crate) device_bytes_unbounded: bool,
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
