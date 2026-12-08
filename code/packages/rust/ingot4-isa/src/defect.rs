//! # Deliberately broken rules (the test of the test)
//!
//! A lock-step harness that cannot see a wrong rule is not evidence of anything. So the model
//! can be run with **one rule broken**, chosen from this list, and the harness must notice
//! (`cpu_lockstep::mutation_sweep`; the sweep is `every_broken_rule_is_killed_by_the_lockstep` in
//! `tests/lockstep.rs`). Each defect is the
//! kind of slip a person makes reading the 4004 manual: a carry-in dropped, a nibble swapped,
//! a page computed from the wrong address.
//!
//! The healthy model is [`Isa::step`](crate::Isa::step), which passes `None`. A defect is
//! applied by a one-line `if` at the rule it breaks, in [`crate::step`], so there is still
//! only one definition of the semantics; the broken ones differ from it in one place each.

/// One broken rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Defect {
    /// `ADD` ignores the carry-in: `acc + Rn` instead of `acc + Rn + cy`.
    AddIgnoresCarry,
    /// `SUB` ignores the carry (borrow) in: always `acc + ~Rn + 1`.
    SubIgnoresBorrow,
    /// `SUB` reports the carry-out inverted (a borrow flag instead of no-borrow).
    SubCarryInverted,
    /// `IAC` leaves `cy` alone instead of setting it when `acc` was 15.
    IacNoCarry,
    /// `XCH` loads `acc` from `Rn` but does not write `acc` back to `Rn`.
    XchNoWriteBack,
    /// `CMC` does nothing.
    CmcNoop,
    /// `TCS` always loads 9, ignoring the carry.
    TcsAlways9,
    /// `RAL` shifts a 0 in at the bottom instead of the carry.
    RalIgnoresCarry,
    /// `JCN` ignores the invert bit `c3`.
    JcnIgnoresInvert,
    /// `JCN` ignores the carry test bit `c1`.
    JcnIgnoresCarry,
    /// `JCN` takes its page from the address of the `JCN` itself, not of the next instruction.
    JcnPageOfCurrent,
    /// `JUN` and `JMS` drop the high nibble of the target.
    JumpDropsHighNibble,
    /// `JMS` pushes `pc + 1` (the operand byte) instead of `pc + 2`.
    JmsPushesPc1,
    /// `BBL` pops the return address but does not load `acc` with its immediate.
    BblKeepsAcc,
    /// `HLT` does not advance the PC.
    HltFreezesPc,
    /// `FIM` writes the two nibbles to the registers the wrong way round.
    FimSwapsNibbles,
    /// `LD Rn` reads `R[n + 1]`.
    LdReadsRnPlus1,
    /// `LDM` loads the high nibble of the byte (always 0xD) instead of the immediate.
    LdmHighNibble,
    /// `CLB` clears `acc` but leaves `cy` alone.
    ClbKeepsCarry,
    /// `CLC` does nothing.
    ClcNoop,
    /// `CMA` does nothing.
    CmaNoop,
    /// `RAR` shifts a 0 in at the top instead of the carry.
    RarIgnoresCarry,
    /// `TCC` loads `acc` from `cy` but does not clear `cy`.
    TccKeepsCarry,
    /// `JMS` at the top slot lets the stack pointer run on to 3 instead of wrapping to 0.
    PushNoWrap,
    /// `BBL` returns to the slot the next `JMS` would write, not to the top of the stack.
    BblPopsNextWriteSlot,
    /// Every undefined first byte of row 7 (`0x70..0x7F`) is a two-byte instruction instead of a
    /// one-byte `NOP`. The oracles cannot see this: only the netlist check can (PF46 4.3).
    UndefinedIsTwoBytes,
    /// `CMA` still acts while the machine is halted. Only the netlist check can see this: the
    /// oracles never present a halted state to the model.
    HaltedNotGated,
    /// The undefined byte `0xFB` acts as `TCS`. Netlist-only, like the two above.
    FbActsAsTcs,
    /// The undefined row `0xE0..0xEF` acts as `LDM`. Netlist-only.
    ERowActsAsLdm,
}

impl Defect {
    /// Every defect, in a fixed order (the index is the mutant number of `IsaOracle`).
    pub const ALL: [Defect; 29] = [
        Defect::AddIgnoresCarry,
        Defect::SubIgnoresBorrow,
        Defect::SubCarryInverted,
        Defect::IacNoCarry,
        Defect::XchNoWriteBack,
        Defect::CmcNoop,
        Defect::TcsAlways9,
        Defect::RalIgnoresCarry,
        Defect::JcnIgnoresInvert,
        Defect::JcnIgnoresCarry,
        Defect::JcnPageOfCurrent,
        Defect::JumpDropsHighNibble,
        Defect::JmsPushesPc1,
        Defect::BblKeepsAcc,
        Defect::HltFreezesPc,
        Defect::FimSwapsNibbles,
        Defect::LdReadsRnPlus1,
        Defect::LdmHighNibble,
        Defect::ClbKeepsCarry,
        Defect::ClcNoop,
        Defect::CmaNoop,
        Defect::RarIgnoresCarry,
        Defect::TccKeepsCarry,
        Defect::PushNoWrap,
        Defect::BblPopsNextWriteSlot,
        Defect::UndefinedIsTwoBytes,
        Defect::HaltedNotGated,
        Defect::FbActsAsTcs,
        Defect::ERowActsAsLdm,
    ];

    /// Can the two 4004 oracles tell this defect from the healthy model? `false` for the
    /// defects that live where only PF46 and the netlist define behaviour (undefined bytes and
    /// the halted machine): those are killed by `tests/netlist.rs`, not by the lock-step.
    pub fn visible_to_the_oracles(self) -> bool {
        !matches!(
            self,
            Defect::UndefinedIsTwoBytes
                | Defect::HaltedNotGated
                | Defect::FbActsAsTcs
                | Defect::ERowActsAsLdm
        )
    }

    /// A short human-readable label.
    pub fn label(self) -> &'static str {
        match self {
            Defect::AddIgnoresCarry => "ADD without carry-in",
            Defect::SubIgnoresBorrow => "SUB without borrow-in",
            Defect::SubCarryInverted => "SUB carry-out inverted",
            Defect::IacNoCarry => "IAC does not set carry",
            Defect::XchNoWriteBack => "XCH without write-back",
            Defect::CmcNoop => "CMC is a no-op",
            Defect::TcsAlways9 => "TCS always 9",
            Defect::RalIgnoresCarry => "RAL without carry-in",
            Defect::JcnIgnoresInvert => "JCN ignores invert bit",
            Defect::JcnIgnoresCarry => "JCN ignores carry test",
            Defect::JcnPageOfCurrent => "JCN page of current address",
            Defect::JumpDropsHighNibble => "JUN/JMS drop target high nibble",
            Defect::JmsPushesPc1 => "JMS pushes pc+1",
            Defect::BblKeepsAcc => "BBL keeps acc",
            Defect::HltFreezesPc => "HLT freezes pc",
            Defect::FimSwapsNibbles => "FIM swaps nibbles",
            Defect::LdReadsRnPlus1 => "LD reads R[n+1]",
            Defect::LdmHighNibble => "LDM loads the high nibble",
            Defect::ClbKeepsCarry => "CLB keeps carry",
            Defect::ClcNoop => "CLC is a no-op",
            Defect::CmaNoop => "CMA is a no-op",
            Defect::RarIgnoresCarry => "RAR without carry-in",
            Defect::TccKeepsCarry => "TCC keeps carry",
            Defect::PushNoWrap => "JMS does not wrap the stack pointer",
            Defect::BblPopsNextWriteSlot => "BBL pops the next-write slot",
            Defect::UndefinedIsTwoBytes => "undefined 0x7_ bytes are two bytes",
            Defect::HaltedNotGated => "CMA not gated by halted",
            Defect::FbActsAsTcs => "0xFB acts as TCS",
            Defect::ERowActsAsLdm => "0xE_ acts as LDM",
        }
    }
}
