//! Deliberate defects, so that each numbered property can be shown to fail.
//!
//! This file is compiled only for the crate's own unit tests. A property that
//! never fails proves nothing: it might compare a value with itself. So every
//! property is run twice, once on the code as built (it must pass) and once
//! with exactly one of these defects switched on (it must not).
//!
//! The switch is per thread, because the test harness runs tests in parallel,
//! and it is restored when the closure returns or unwinds.

use std::cell::Cell;

/// One way to get it wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flaw {
    SwapSidesOrientation,
    TrustLength,
    LastSeverityWins,
    NoCleared,
    LowercaseAlias,
    DeltaByAge,
    ApplyDropsSystem,
    ReadyWhenStale,
    DropUnmapped,
    DecodeKeepsReserved,
    ReportAddsInputs,
    FixedLoadedWins,
    LoadedByWidthOnly,
    SkipValidation,
}

std::thread_local! {
    static ON: Cell<Option<Flaw>> = const { Cell::new(None) };
}

/// Is `flaw` the one switched on in this thread?
pub(crate) fn is_on(flaw: Flaw) -> bool {
    ON.with(|on| on.get() == Some(flaw))
}

/// Puts the previous setting back, also when the closure panics.
struct Restore(Option<Flaw>);

impl Drop for Restore {
    fn drop(&mut self) {
        ON.with(|on| on.set(self.0));
    }
}

/// Runs `body` with `flaw` switched on.
pub(crate) fn with_flaw<R>(flaw: Flaw, body: impl FnOnce() -> R) -> R {
    let _restore = Restore(ON.with(|on| on.replace(Some(flaw))));
    body()
}
