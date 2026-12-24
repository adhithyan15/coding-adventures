//! What a single symbology decoder hands back, and the helpers they share.

use crate::runs::Runs;
use crate::{CheckStatus, Symbology};
use alloc::string::String;

/// Data characters we are prepared to read from one symbol.
///
/// Real labels are far shorter; the cap bounds the work a hostile picture can
/// cause.
pub(crate) const MAX_CHARACTERS: usize = 80;

/// A successful read starting at some bar of a scanline.
#[derive(Debug)]
pub(crate) struct Hit {
    pub(crate) symbology: Symbology,
    pub(crate) text: String,
    pub(crate) check: CheckStatus,
    pub(crate) gs1: bool,
    /// Index of the first bar of the symbol.
    pub(crate) first_run: usize,
    /// One past the index of its last bar.
    pub(crate) end_run: usize,
}

/// How many character-matching steps a frame may still spend.
#[derive(Debug)]
pub(crate) struct Budget {
    pub(crate) remaining: u32,
}

impl Budget {
    /// Spend one step; `None` once the budget is gone, so `?` stops the decoder.
    pub(crate) fn step(&mut self) -> Option<()> {
        self.remaining = self.remaining.checked_sub(1)?;
        Some(())
    }
}

/// The `N` run widths starting at `at`, if the line is long enough.
pub(crate) fn window<const N: usize>(runs: &Runs, at: usize) -> Option<[u32; N]> {
    runs.widths.get(at..at.checked_add(N)?)?.try_into().ok()
}

/// Is run `index` a space at least `needed` wide?
///
/// A **quiet zone** is the blank margin a barcode needs on both sides. It is
/// what tells us that a symbol really starts here, rather than in the middle of
/// some other pattern, or runs off the edge of the picture.
pub(crate) fn quiet(runs: &Runs, index: usize, needed: u32) -> bool {
    runs.widths.get(index).is_some_and(|width| *width >= needed)
}

/// Are two character widths close enough to belong to the same symbol?
/// (Within a quarter of each other.)
pub(crate) fn similar(previous: u32, next: u32) -> bool {
    u64::from(next) * 4 >= u64::from(previous) * 3 && u64::from(next) * 3 <= u64::from(previous) * 4
}
