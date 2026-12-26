//! Deliberate defects, for unit tests only (`cfg(test)`): each switch brings
//! back one bug that a numbered property must notice. The default is all off,
//! per thread.

use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flaws {
    /// CCM-P1.
    pub(crate) data_flag_always_set: bool,
    /// CCM-P1.
    pub(crate) tag_not_encrypted: bool,
    /// CCM-P2.
    pub(crate) no_padding_after_data: bool,
    /// CCM-P3.
    pub(crate) short_form_for_long_data: bool,
    /// CCM-P4.
    pub(crate) compares_first_byte_only: bool,
    /// CCM-P5.
    pub(crate) decrypts_before_checking: bool,
    /// CCM-P6.
    pub(crate) payload_length_unchecked: bool,
    /// CCM-P7.
    pub(crate) counter_one_byte: bool,
    /// CCM-P8.
    pub(crate) mic_only_skips_payload: bool,
    /// CCM-P9.
    pub(crate) open_accepts_no_mic: bool,
    /// CCM-P10.
    pub(crate) debug_shows_the_key: bool,
    /// CCM-P11.
    #[cfg(feature = "unauthenticated-decrypt")]
    pub(crate) unauthenticated_takes_any_level: bool,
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
