//! Oracle adapters for the two existing 4004 models.
//!
//! * [`SimulatorOracle`] wraps `intel4004-simulator` (behavioural, "oracle 1"),
//!   enabled by the `simulator` feature.
//! * [`GateLevelOracle`] wraps `intel4004-gatelevel` (every operation routed
//!   through real logic gates, "oracle 2"), enabled by the `gatelevel` feature.
//!
//! Both are thin: construct, then drive through the [`Oracle`] trait.  Neither
//! oracle crate is modified; everything the harness needs is read through their
//! public API (`step`, `snapshot`, `load_program`, `reset`).
//!
//! ## Normalising the state
//!
//! The two crates describe the same machine differently:
//!
//! | field | simulator | gate-level | here |
//! |---|---|---|---|
//! | PC | `usize` | `u16` | `u16` (a value above `u16::MAX` is an error, not a wrap) |
//! | registers | `Vec<u8>` | `Vec<u8>` | `[u8; 16]` (any other length is an error) |
//! | stack slots | `[u16; 3]` | `Vec<u16>` | `[u16; 3]` (any other length is an error) |
//! | stack pointer | `stack_pointer: usize` | `stack_pointer: usize` | `u8` |
//!
//! ## Known gap: the gate-level `pc_before`
//!
//! Neither crate exposes the PC *before* a step except through the trace, so the
//! adapters take `pc_before` from the trace (`address`) of the step they ran.

use crate::oracle::{Oracle, OracleError, Retired};
use crate::state::{ArchState, REGISTER_COUNT, STACK_DEPTH};

/// Size of the behavioural simulator's ROM: the full 12-bit address space.
const ROM_BYTES: usize = 4096;

/// Fold the vectors both oracles expose into the fixed-size [`ArchState`].
fn build_state(
    acc: u8,
    carry: bool,
    regs: &[u8],
    pc: usize,
    stack: &[u16],
    stack_ptr: usize,
    halted: bool,
) -> Result<ArchState, OracleError> {
    let regs: [u8; REGISTER_COUNT] = regs
        .try_into()
        .map_err(|_| OracleError::new(format!("register file has {} entries", regs.len())))?;
    let stack: [u16; STACK_DEPTH] = stack
        .try_into()
        .map_err(|_| OracleError::new(format!("stack has {} slots", stack.len())))?;
    let pc = u16::try_from(pc).map_err(|_| OracleError::new(format!("pc {pc} out of range")))?;
    let stack_ptr = u8::try_from(stack_ptr)
        .map_err(|_| OracleError::new(format!("stack pointer {stack_ptr} out of range")))?;
    Ok(ArchState {
        acc,
        carry,
        regs,
        pc,
        stack,
        stack_ptr,
        halted,
    })
}

/// The behavioural `intel4004-simulator` as an [`Oracle`].
pub struct SimulatorOracle {
    cpu: intel4004_simulator::Intel4004Simulator,
}

impl Default for SimulatorOracle {
    fn default() -> Self {
        Self::new()
    }
}

impl SimulatorOracle {
    /// A simulator with the full 4 KiB ROM.
    pub fn new() -> Self {
        SimulatorOracle {
            cpu: intel4004_simulator::Intel4004Simulator::new(ROM_BYTES),
        }
    }
}

impl Oracle for SimulatorOracle {
    fn name(&self) -> &str {
        "intel4004-simulator"
    }
    fn reset(&mut self) {
        self.cpu.reset();
    }
    fn load(&mut self, program: &[u8]) -> Result<(), OracleError> {
        self.cpu.load_program(program).map_err(OracleError::new)
    }
    fn step(&mut self) -> Result<Retired, OracleError> {
        let trace = self.cpu.step().map_err(OracleError::new)?;
        let pc_before = u16::try_from(trace.address)
            .map_err(|_| OracleError::new("trace address out of range"))?;
        Ok(Retired {
            pc_before,
            mnemonic: trace.mnemonic,
        })
    }
    fn state(&self) -> Result<ArchState, OracleError> {
        let s = self.cpu.snapshot();
        build_state(
            s.accumulator,
            s.carry,
            &s.registers,
            s.pc,
            &s.hw_stack,
            s.stack_pointer,
            s.halted,
        )
    }
}

/// The gate-level `intel4004-gatelevel` as an [`Oracle`].
#[cfg(feature = "gatelevel")]
pub struct GateLevelOracle {
    cpu: intel4004_gatelevel::Intel4004GateLevel,
}

#[cfg(feature = "gatelevel")]
impl Default for GateLevelOracle {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "gatelevel")]
impl GateLevelOracle {
    /// A gate-level CPU (4 KiB ROM).
    pub fn new() -> Self {
        GateLevelOracle {
            cpu: intel4004_gatelevel::Intel4004GateLevel::new(),
        }
    }
}

#[cfg(feature = "gatelevel")]
impl Oracle for GateLevelOracle {
    fn name(&self) -> &str {
        "intel4004-gatelevel"
    }
    fn reset(&mut self) {
        self.cpu.reset();
    }
    fn load(&mut self, program: &[u8]) -> Result<(), OracleError> {
        self.cpu.load_program(program).map_err(OracleError::new)
    }
    fn step(&mut self) -> Result<Retired, OracleError> {
        let trace = self.cpu.step().map_err(OracleError::new)?;
        Ok(Retired {
            pc_before: trace.address,
            mnemonic: trace.mnemonic,
        })
    }
    fn state(&self) -> Result<ArchState, OracleError> {
        let s = self.cpu.snapshot();
        build_state(
            s.accumulator,
            s.carry,
            &s.registers,
            usize::from(s.pc),
            &s.hw_stack,
            s.stack_pointer,
            s.halted,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_state_rejects_every_malformed_shape_without_panicking() {
        let ok = build_state(1, true, &[0; 16], 5, &[0; 3], 1, false).unwrap();
        assert_eq!((ok.acc, ok.pc, ok.stack_ptr), (1, 5, 1));
        assert!(build_state(0, false, &[0; 15], 0, &[0; 3], 0, false).is_err());
        assert!(build_state(0, false, &[0; 17], 0, &[0; 3], 0, false).is_err());
        assert!(build_state(0, false, &[0; 16], 0, &[0; 4], 0, false).is_err());
        assert!(build_state(0, false, &[0; 16], 70_000, &[0; 3], 0, false).is_err());
        assert!(build_state(0, false, &[0; 16], 0, &[0; 3], 256, false).is_err());
    }
}
