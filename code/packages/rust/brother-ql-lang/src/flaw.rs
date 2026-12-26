//! Deliberate defects, for the tests only.
//!
//! A property is only worth something if it fails when the code is wrong. Each
//! numbered property therefore has a *mutant*: a defect that the unit tests
//! switch on and must see caught. The switch is a field that exists under
//! `cfg(test)` only, so no feature, no dependent and no release build can turn
//! a defect on (`tests/no_test_hooks.rs` checks that).

use command_stream::validate::RuleId;

/// One deliberate defect.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Flaw {
    /// The validator forgets to enforce one rule (QL-V1 to QL-V11, QL-ORDER).
    SkipRule(RuleId),
    /// A failed validator accepts the next push (LG-P5).
    NotSticky,
    /// The writer loses the auto-cut flag (LG-P1).
    WriterDropsFlag,
    /// The writer swaps the margin's two bytes (LG-P2).
    WriterSwapsBytes,
    /// The decoder forgets a command split across two chunks (QL-P2).
    ForgetsPartialCommand,
    /// Page columns are not mirrored onto head pins (QL-P1).
    Unmirrored,
    /// A failing push throws away what it had decoded (QL-P2).
    DropsEventsOnError,
    /// The decoder stores lines beyond the declared count (QL-P8).
    UnboundedPage,
    /// The injected model is ignored for a built-in one (QL-P9).
    BuiltInModel,
    /// The two error bytes of a status reply are swapped (QL-P10).
    SwapsErrorBytes,
}

/// Which defect is switched on: always none outside this crate's unit tests.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct Flaws {
    #[cfg(test)]
    on: Option<Flaw>,
}

impl Flaws {
    #[cfg(test)]
    pub(crate) fn with(flaw: Flaw) -> Self {
        Flaws { on: Some(flaw) }
    }

    /// `bad` if `flaw` is on, else `good`. A mutant site is written with this
    /// and [`when`](Self::when), so the library's own code holds no branch that
    /// only a test can take.
    pub(crate) fn pick<T>(self, flaw: Flaw, bad: T, good: T) -> T {
        if self.has(flaw) {
            bad
        } else {
            good
        }
    }

    /// Runs `defect` if `flaw` is on.
    pub(crate) fn when(self, flaw: Flaw, defect: impl FnOnce()) {
        if self.has(flaw) {
            defect();
        }
    }

    fn has(self, flaw: Flaw) -> bool {
        #[cfg(test)]
        return self.on == Some(flaw);
        #[cfg(not(test))]
        {
            let _ = flaw;
            false
        }
    }
}
