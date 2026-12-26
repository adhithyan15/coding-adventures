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
//! ## Extended state (RAM, ports, bank, `SRC`)
//!
//! Both oracles model all six [`ExtState`] fields, so both vote on all of them:
//! `ram`, `status`, `outputs` (`ram_output`), `rom_port`, `dcl` (`ram_bank`,
//! 2 bits) and `src` (`ram_register`, `ram_character`).  Neither models `DCL`'s
//! third bit or `SRC`'s chip-select bits `[7:6]`; no field carries them, so
//! nothing is ever compared against a made-up value.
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

use crate::ext::{nibble_digest, ExtFieldSet, ExtState, SrcLatch};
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

/// Main characters in the whole RAM: 4 banks x 4 registers x 16.
const RAM_CHARACTERS: usize = 4 * 4 * 16;
/// Status characters in the whole RAM: 4 banks x 4 registers x 4.
const STATUS_CHARACTERS: usize = 4 * 4 * 4;

/// Fold the RAM, ports and selectors both oracles expose into an [`ExtState`]
/// that votes on every field.  `ram` and `status` are flattened in (bank,
/// register, index) order.
fn build_ext(
    ram: &[u8],
    status: &[u8],
    outputs: &[u8],
    rom_port: u8,
    [bank, register, character]: [usize; 3],
) -> Result<ExtState, OracleError> {
    if ram.len() != RAM_CHARACTERS || status.len() != STATUS_CHARACTERS {
        return Err(OracleError::new(format!(
            "RAM has {} main and {} status characters",
            ram.len(),
            status.len()
        )));
    }
    let outputs: [u8; 4] = outputs
        .try_into()
        .map_err(|_| OracleError::new(format!("{} RAM output ports", outputs.len())))?;
    let narrow = |value: usize| {
        u8::try_from(value).map_err(|_| OracleError::new(format!("selector {value} out of range")))
    };
    Ok(ExtState {
        ram: Some(nibble_digest(ram.iter().copied())),
        status: Some(nibble_digest(status.iter().copied())),
        outputs: Some(outputs),
        rom_port: Some(rom_port),
        dcl: Some(narrow(bank)?),
        src: Some(SrcLatch {
            register: narrow(register)?,
            character: narrow(character)?,
        }),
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

    /// The wrapped simulator, for fault injection: a test can corrupt it
    /// between steps and check that the harness notices.
    ///
    /// Only with the non-default `fault-injection` feature: an oracle whose
    /// state anyone can rewrite is not independent evidence.
    #[cfg(feature = "fault-injection")]
    #[doc(hidden)]
    pub fn simulator_mut(&mut self) -> &mut intel4004_simulator::Intel4004Simulator {
        &mut self.cpu
    }
}

impl Oracle for SimulatorOracle {
    fn name(&self) -> &str {
        "intel4004-simulator"
    }
    fn ext_claims(&self) -> ExtFieldSet {
        ExtFieldSet::ALL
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
    fn ext_state(&self) -> Result<ExtState, OracleError> {
        let s = self.cpu.snapshot();
        build_ext(
            s.ram.as_flattened().as_flattened(),
            s.ram_status.as_flattened().as_flattened(),
            &s.ram_output,
            s.rom_port,
            [s.ram_bank, s.ram_register, s.ram_character],
        )
    }
}

/// The gate-level `intel4004-gatelevel` as an [`Oracle`].
///
/// A gate-level snapshot reads all 1,280 RAM flip-flops through the gates, so
/// the adapter takes one after each operation that changes the machine and both
/// [`Oracle::state`] and [`Oracle::ext_state`] read that copy.  The CPU is
/// private, so nothing else can change it behind the copy's back.
///
/// **Invariant:** `snapshot == cpu.snapshot()` after every public operation.
/// Any future mutator of `cpu` (a `GateMutable` impl's `set_mutation`, a fault
/// injection hook) MUST refresh `snapshot` before returning, or `state` and
/// `ext_state` report a machine that no longer exists.  There is none today;
/// `gate_level_cache_is_fresh_after_every_public_operation` pins the invariant.
#[cfg(feature = "gatelevel")]
pub struct GateLevelOracle {
    cpu: intel4004_gatelevel::Intel4004GateLevel,
    snapshot: intel4004_gatelevel::GateState,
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
        let cpu = intel4004_gatelevel::Intel4004GateLevel::new();
        let snapshot = cpu.snapshot();
        GateLevelOracle { cpu, snapshot }
    }
}

#[cfg(feature = "gatelevel")]
impl Oracle for GateLevelOracle {
    fn name(&self) -> &str {
        "intel4004-gatelevel"
    }
    fn ext_claims(&self) -> ExtFieldSet {
        ExtFieldSet::ALL
    }
    fn reset(&mut self) {
        self.cpu.reset();
        self.snapshot = self.cpu.snapshot();
    }
    fn load(&mut self, program: &[u8]) -> Result<(), OracleError> {
        let loaded = self.cpu.load_program(program).map_err(OracleError::new);
        self.snapshot = self.cpu.snapshot();
        loaded
    }
    fn step(&mut self) -> Result<Retired, OracleError> {
        let stepped = self.cpu.step().map_err(OracleError::new);
        self.snapshot = self.cpu.snapshot();
        let trace = stepped?;
        Ok(Retired {
            pc_before: trace.address,
            mnemonic: trace.mnemonic,
        })
    }
    fn state(&self) -> Result<ArchState, OracleError> {
        let s = &self.snapshot;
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
    fn ext_state(&self) -> Result<ExtState, OracleError> {
        let s = &self.snapshot;
        let flat = |banks: &[Vec<Vec<u8>>]| -> Vec<u8> {
            banks.iter().flatten().flatten().copied().collect()
        };
        build_ext(
            &flat(&s.ram),
            &flat(&s.ram_status),
            &s.ram_output,
            s.rom_port,
            [s.ram_bank, s.ram_register, s.ram_character],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_ext_rejects_every_malformed_shape_without_panicking() {
        let ok = build_ext(&[0; 256], &[0; 64], &[1, 2, 3, 4], 5, [3, 2, 15]).unwrap();
        assert_eq!((ok.dcl, ok.rom_port), (Some(3), Some(5)));
        assert!(build_ext(&[0; 255], &[0; 64], &[0; 4], 0, [0; 3]).is_err());
        assert!(build_ext(&[0; 256], &[0; 65], &[0; 4], 0, [0; 3]).is_err());
        assert!(build_ext(&[0; 256], &[0; 64], &[0; 3], 0, [0; 3]).is_err());
        for selectors in [[256, 0, 0], [0, 256, 0], [0, 0, 256]] {
            assert!(build_ext(&[0; 256], &[0; 64], &[0; 4], 0, selectors).is_err());
        }
    }

    #[cfg(feature = "gatelevel")]
    #[test]
    fn gate_level_cache_is_fresh_after_every_public_operation() {
        fn fresh(o: &GateLevelOracle, after: &str) {
            assert!(o.snapshot == o.cpu.snapshot(), "stale after {after}");
        }
        let mut o = GateLevelOracle::new();
        fresh(&o, "new");
        // FIM P0,0x25; LDM 1; DCL; SRC P0; LDM 9; WRM; WMP; WRR; WR0; HLT.
        let program = [
            0x20, 0x25, 0xD1, 0xFD, 0x21, 0xD9, 0xE0, 0xE1, 0xE2, 0xE4, 0x01,
        ];
        o.load(&program).unwrap();
        fresh(&o, "load");
        while !o.state().unwrap().halted {
            o.step().unwrap();
            fresh(&o, "step");
        }
        assert!(o.step().is_err());
        fresh(&o, "a failed step");
        o.reset();
        fresh(&o, "reset");
        assert!(o.load(&[0; 5000]).is_err());
        fresh(&o, "a failed load");
    }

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
