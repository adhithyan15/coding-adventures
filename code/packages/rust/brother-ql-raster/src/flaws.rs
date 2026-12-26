//! Deliberate defects, for unit tests only (`cfg(test)`): each switch brings
//! back one bug that a numbered property must notice. The default is all off,
//! per thread.

use core::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flaws {
    /// QL-P1.
    pub(crate) columns_unmirrored: bool,
    /// QL-P2.
    pub(crate) row_lost_at_boundary: bool,
    /// QL-P3.
    pub(crate) margin_pin_inked: bool,
    /// QL-P4.
    pub(crate) declared_unpadded: bool,
    /// QL-P5.
    pub(crate) error_bytes_swapped: bool,
    /// QL-P6.
    pub(crate) unused_bits_masked: bool,
    /// QL-P7.
    pub(crate) every_copy_ends_the_job: bool,
    /// LG-P3.
    pub(crate) pads_one_short: bool,
    /// QL-P8.
    pub(crate) failure_forgotten: bool,
    /// QL-P9.
    pub(crate) leftover_rows_ignored: bool,
    /// QL-P10.
    pub(crate) media_margin_ignored: bool,
    /// QL-P11.
    pub(crate) page_cap_ignored: bool,
    /// QL-P12.
    pub(crate) gate_ignores_lines: bool,
    /// QL-P13.
    pub(crate) width_claimed: bool,
    /// QL-P14.
    pub(crate) quality_unflagged: bool,
    /// DI-P2.
    pub(crate) whole_frame_per_read: bool,
    /// DI-P5.
    pub(crate) asks_in_any_phase: bool,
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
