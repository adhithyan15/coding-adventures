//! The [`Oracle`] trait: what the harness needs from a CPU model.
//!
//! An oracle is an *independent* implementation of the machine under test.
//! Independence is the whole point (ING00 section 9.1, G4): a wrapper around the
//! thing being tested would agree with it by construction.  The trait is tiny so
//! that adapters for very different engines (a behavioural simulator, a gate-level
//! simulator, a netlist run by an HNL simulator, later Verilator) all fit:
//!
//! ```text
//!   name()   who am I, for reports
//!   reset()  back to the all-zero power-on state, ROM cleared
//!   load()   put the program bytes at address 0
//!   step()   retire exactly one instruction (however many clocks that takes)
//!   state()  read the architectural state at the instruction boundary
//!   ext_state()  RAM, ports, bank and SRC latch (optional: default votes on nothing)
//! ```
//!
//! ## Contract
//!
//! * The runner calls `reset()` then `load()` before every run, so an oracle
//!   need not support loading into a dirty machine.
//! * `step()` on a halted machine should return an error (both 4004 oracles do);
//!   the runner never calls it then.
//! * `state()` and `ext_state()` must be pure reads.
//! * A wrapper oracle must forward `ext_state()` as well as `state()`, or it
//!   silently stops voting.  The run still agrees; only
//!   [`Run::require_ext_compared`](crate::Run::require_ext_compared) refuses it.
//! * An oracle that models extended state should also say so in `ext_claims()`,
//!   so that [`mutation_sweep`](crate::mutation_sweep) can require it.
//! * An adapter must derive the mnemonic it reports in [`Retired`] from **its own
//!   fetched byte** (what *its* machine decoded), never from the reference
//!   oracle or from the program image it was given.  A mnemonic copied from the
//!   reference would make the "mnemonic" field agree by construction and hide a
//!   decoder fault.
//! * The netlist adapter will sample at the *instruction boundary*, the clock
//!   that executes the instruction (PF46 section 10.1), so its clock count
//!   differs from the oracles' by design.  `step()` hides that.

use crate::ext::{ExtFieldSet, ExtState};
use crate::state::ArchState;

/// A failure reported by an oracle, carried as text so oracles with different
/// native error types (`Intel4004Error`, a netlist simulator error, ...) share
/// one type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OracleError(pub String);

impl OracleError {
    /// Build an error from anything displayable.
    pub fn new(message: impl std::fmt::Display) -> Self {
        OracleError(message.to_string())
    }
}

impl std::fmt::Display for OracleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for OracleError {}

/// What an oracle says about the instruction it just retired.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retired {
    /// PC of the instruction that retired.
    pub pc_before: u16,
    /// The oracle's own mnemonic text (dialect; the normaliser folds it).
    pub mnemonic: String,
}

/// An independent implementation of the CPU under test.
pub trait Oracle {
    /// A short name for reports, for example `"intel4004-simulator"`.
    fn name(&self) -> &str;
    /// Return to the power-on state (all registers zero, ROM cleared).
    fn reset(&mut self);
    /// Load program bytes at address 0.  Fails, rather than truncating, if they
    /// do not fit.
    fn load(&mut self, program: &[u8]) -> Result<(), OracleError>;
    /// Retire one instruction.
    fn step(&mut self) -> Result<Retired, OracleError>;
    /// Read the architectural state at the instruction boundary.
    fn state(&self) -> Result<ArchState, OracleError>;
    /// Read the state outside the PF46 tuple: RAM, status characters, ports,
    /// `DCL` bank and `SRC` latch.
    ///
    /// The default is [`ExtState::NONE`], "does not vote" on every field, which
    /// is right for a CPU-only model (the Ingot-4 netlist has no RAM).  An
    /// oracle that has some of the state returns `Some` for exactly those
    /// fields; it must never fill in a default for state it does not model.
    fn ext_state(&self) -> Result<ExtState, OracleError> {
        Ok(ExtState::NONE)
    }
    /// The extended fields this oracle undertakes to vote on at *every* row.
    ///
    /// [`mutation_sweep`](crate::mutation_sweep) requires a field claimed by
    /// both of its oracles to have been compared throughout the healthy
    /// baseline.  The default claims nothing.  A claim is only as good as the
    /// adapter that makes it (a wrapper that forwards neither method claims
    /// nothing), so a caller that *depends* on a field names it itself with
    /// [`Run::require_ext_compared`](crate::Run::require_ext_compared).
    fn ext_claims(&self) -> ExtFieldSet {
        ExtFieldSet::EMPTY
    }
}
