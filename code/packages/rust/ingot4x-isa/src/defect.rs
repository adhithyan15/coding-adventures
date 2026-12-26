//! # Deliberately broken rules (the test of the test)
//!
//! A lock-step harness that cannot see a wrong rule is not evidence of anything. So the model
//! can be run with **one rule broken**, chosen from this list (ISA-ingot4x-step-model section
//! 10), and the harness must report a divergence at the *first affected instruction*.
//!
//! Some rules live in the core ([`crate::step`]), some in the lock-step environment
//! ([`crate::env`]), and one only in how the two are joined (`system_step`). The healthy model
//! passes `None` everywhere, so there is still one definition of the semantics; a broken one
//! differs from it in one place.

/// One broken rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Defect {
    /// The page is taken from the instruction's own address (finding F1 reintroduced).
    PageFromOwnAddress,
    /// `INC` changes `cy` (it sets the carry out).
    IncChangesCarry,
    /// Two RAM banks (0 and 1) share storage.
    RamBanksAliased,
    /// A status write goes to main RAM.
    StatusWritesMain,
    /// `WMP` ignores the bank and always writes output latch 0.
    WmpIgnoresBank,
    /// Only the selected bank latches `SRC` (per-bank latches).
    SrcLatchSelectedOnly,
    /// The slave decodes `opa` during `SRC`, so `SRC` also writes like a `WRM`.
    SrcDecodedAsWrm,
    /// `DAA` clears `cy`.
    DaaClearsCarry,
    /// A two-slot return stack.
    TwoSlotStack,
    /// `SUB` and `SBM` add `cy` instead of `~cy`.
    SubCarryInNotInverted,
    /// `DAC` produces the inverted carry.
    DacCarry,
    /// One `KBP` table entry is wrong (`8 -> 5` instead of `4`).
    KbpWrongEntry,
    /// `JMS` pushes `pc+1`.
    JmsPushesPcPlus1,
    /// `ISZ` branches on the value before the increment.
    IszBranchesOnOldValue,
    /// `FIN` takes its byte from the address formed by the new `R0:R1`.
    FinUsesNewR0R1,
    /// `DCL` stores `acc[3:1]` instead of `acc[2:0]`.
    DclStoresWrongBits,
}

impl Defect {
    /// Every defect, in the order of the spec's table.
    pub const ALL: [Defect; 16] = [
        Defect::PageFromOwnAddress,
        Defect::IncChangesCarry,
        Defect::RamBanksAliased,
        Defect::StatusWritesMain,
        Defect::WmpIgnoresBank,
        Defect::SrcLatchSelectedOnly,
        Defect::SrcDecodedAsWrm,
        Defect::DaaClearsCarry,
        Defect::TwoSlotStack,
        Defect::SubCarryInNotInverted,
        Defect::DacCarry,
        Defect::KbpWrongEntry,
        Defect::JmsPushesPcPlus1,
        Defect::IszBranchesOnOldValue,
        Defect::FinUsesNewR0R1,
        Defect::DclStoresWrongBits,
    ];

    /// The name of the defect.
    pub fn label(self) -> &'static str {
        match self {
            Defect::PageFromOwnAddress => "PageFromOwnAddress",
            Defect::IncChangesCarry => "IncChangesCarry",
            Defect::RamBanksAliased => "RamBanksAliased",
            Defect::StatusWritesMain => "StatusWritesMain",
            Defect::WmpIgnoresBank => "WmpIgnoresBank",
            Defect::SrcLatchSelectedOnly => "SrcLatchSelectedOnly",
            Defect::SrcDecodedAsWrm => "SrcDecodedAsWrm",
            Defect::DaaClearsCarry => "DaaClearsCarry",
            Defect::TwoSlotStack => "TwoSlotStack",
            Defect::SubCarryInNotInverted => "SubCarryInNotInverted",
            Defect::DacCarry => "DacCarry",
            Defect::KbpWrongEntry => "KbpWrongEntry",
            Defect::JmsPushesPcPlus1 => "JmsPushesPcPlus1",
            Defect::IszBranchesOnOldValue => "IszBranchesOnOldValue",
            Defect::FinUsesNewR0R1 => "FinUsesNewR0R1",
            Defect::DclStoresWrongBits => "DclStoresWrongBits",
        }
    }
}
