//! Deliberate defects, for unit tests only (`cfg(test)`): each switch brings
//! back one bug that a numbered property must notice. The default is all off,
//! per thread.

use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flaws {
    /// PRV-P1.
    pub(crate) accepts_unordered_tags: bool,
    /// PRV-P2.
    pub(crate) trusts_a_length: bool,
    /// PRV-P3.
    pub(crate) unknown_is_optional: bool,
    /// PRV-P4.
    pub(crate) accepts_a_conflict: bool,
    /// PRV-P39.
    pub(crate) padding_from_passphrase: bool,
    /// PC-1.
    pub(crate) values_unchecked: bool,
    /// PC-2.
    pub(crate) no_size_limit: bool,
    /// PC-3.
    pub(crate) never_expires: bool,
    /// PC-4.
    pub(crate) keeps_reassembly_bytes: bool,
    /// PC-5.
    pub(crate) debug_shows_secrets: bool,
    /// PRV-P46.
    pub(crate) reads_reserved_as_default: bool,
    /// PRV-P46.
    pub(crate) ignores_reserved_bits: bool,
    /// PC-6.
    pub(crate) retry_unchecked: bool,
    /// PC-7.
    pub(crate) any_code_in_refuse: bool,
    /// PC-7.
    pub(crate) any_code_in_error: bool,
    /// PC-8.
    pub(crate) lists_unchecked: bool,
    /// PC-9.
    pub(crate) keeps_empty_fragments: bool,
    /// PC-9.
    pub(crate) accepts_a_changed_count: bool,
    /// PC-10.
    pub(crate) long_passphrase_is_too_large: bool,
    /// PC-11.
    pub(crate) sends_a_response_timeout: bool,
    /// PC-12.
    pub(crate) status_fields_optional: bool,
    /// PC-13.
    pub(crate) accepts_inconsistent_status: bool,
    /// PC-14.
    pub(crate) accepts_bad_scan_pages: bool,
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
