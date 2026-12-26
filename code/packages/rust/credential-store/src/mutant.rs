//! Deliberate defects, compiled only for this crate's own tests.
//!
//! Every property of RAD02 6.4.13 has a mutant: a way of getting the rule
//! wrong. A test turns it on and must then see the property fail. Outside
//! `cfg(test)` the `mutant!` macro is the constant `false`, so no build of the
//! library can switch a defect on; `tests/no_test_hooks.rs` checks that.

/// `true` when the named mutant is switched on in a test build.
macro_rules! mutant {
    ($set:expr, $name:ident) => {{
        #[cfg(test)]
        let on = {
            use crate::mutant::Mutant::*;
            $set & (1u64 << ($name as u32)) != 0
        };
        #[cfg(not(test))]
        let on = false;
        on
    }};
}
pub(crate) use mutant;

/// The defects. Names follow the model of RAD02 6.4.15 where it has one.
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mutant {
    TrustBlank,
    EraseValid,
    EraseFirst,
    ReturnEarly,
    NoBusy,
    TrustBusy,
    NoSeal,
    SealEarly,
    SkipE2,
    SkipBlankE2,
    NoPositionCheck,
    CommitFirst,
    SkipVerify,
    NoFailAErase,
    NoSourceReread,
    FailAErasesSource,
    KeepSecond,
    FallbackSecondHighest,
    NoRecovered,
    BlankAsEmpty,
    ReadFailAsInvalid,
    BlockedErases,
    FmtWriteFirst,
    ResetKeeps,
    ScrubAlways,
    WrapGen,
    UseBeforeCommit,
    AlwaysA,
    RaiseOnDoubtOnly,
    NoDoubt,
    BigR,
    Load2,
    EmptyAsZero,
    ScrubCopiesDoubt,
    DeferCharge,
    DeliverUnsealed,
    SealAfterFailedE2,
    StaleScan,
    NoClose,
    NoAck,
    FormatUnknown,
    NoCrc,
    TornMarkIsSet,
    IgnoreErrors,
    WholeSlot,
    RaiseDropsOthers,
    DropBeforeCommit,
    AbsentIsNew,
    AdmitRetired,
    DeliverBeforeAdmit,
    RemoveWithoutRecord,
    ReinstallIsFresh,
    FormatOnUnformatted,
    WipeTrustsSealed,
    WipeAcceptsUnsealed,
    UnsealedIsFloor,
    KeepOldFallback,
    SkipWipeOnError,
    UnsealedOpenIsSealed,
}
