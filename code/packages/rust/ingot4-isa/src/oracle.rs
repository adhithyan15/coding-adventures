//! # `IsaOracle`: the model as a `cpu_lockstep::Oracle`
//!
//! The model joins the lock-step harness as a third machine next to `intel4004-simulator` and
//! `intel4004-gatelevel`:
//!
//! ```text
//!   intel4004-simulator --\
//!   intel4004-gatelevel ---+--> cpu_lockstep::run_lockstep --> Verdict
//!   IsaOracle (W = 8/12) --/
//! ```
//!
//! It owns a ROM image (the bytes the program was loaded with, zero beyond; 2^W bytes) and one
//! [`ArchState`]. A `step` fetches `ROM[pc]` and `ROM[(pc + 1) mod 2^W]`, runs the model
//! (the `Concrete` form, lane 0) and stores the result. The ROM is *outside* the model: this
//! adapter is the "ROM port" of PF46 section 7.2.
//!
//! ## What is reported, and what is refused
//!
//! * The mnemonic comes from [`crate::opcodes`], from the byte this machine fetched (the
//!   `Oracle` contract: never copied from another oracle).
//! * `step()` on a halted machine is an error (both 4004 oracles do the same).
//! * A first byte outside the 21 defined opcodes **executes** as a `NOP` (the model's rule)
//!   and then `step()` returns `Err` naming the byte, exactly as `ingot4-oracles`'
//!   `NetlistOracle` does: the 4004 oracles implement some of those bytes and reject others,
//!   so reporting success would claim an agreement nobody checked. [`IsaOracle::undefined`]
//!   lists them.
//! * The PC wraps at 2^W; [`IsaOracle::wrapped`] says whether it has since `load`.
//!
//! It also implements `cpu_lockstep::GateMutable` over [`Defect`]: mutant `i` is the model with
//! rule `Defect::ALL[i]` broken. A sweep that does not kill every mutant would mean the
//! harness cannot see a wrong rule.

use crate::concrete::{step_scalar, Case};
use crate::defect::Defect;
use crate::opcodes::{decode, mnemonic};
use crate::step::Isa;
use cpu_lockstep::{ArchState, GateMutable, Oracle, OracleError, Retired};

/// The model as a lock-step oracle.
pub struct IsaOracle {
    isa: Isa,
    name: String,
    rom: Vec<u8>,
    state: ArchState,
    test: bool,
    defect: Option<usize>,
    undefined: Vec<(u16, u8)>,
    wrapped: bool,
}

/// Most undefined-opcode events kept per run.
pub const MAX_UNDEFINED: usize = 16;

impl IsaOracle {
    /// The model at PC width `w` (`8..=12`).
    pub fn new(w: usize) -> Result<IsaOracle, OracleError> {
        let isa = Isa::new(w).map_err(OracleError::new)?;
        Ok(IsaOracle {
            isa,
            name: format!("ingot4-isa-w{w}"),
            rom: Vec::new(),
            state: ArchState::default(),
            test: false,
            defect: None,
            undefined: Vec::new(),
            wrapped: false,
        })
    }

    /// The PC width.
    pub fn width(&self) -> usize {
        self.isa.width()
    }

    /// Drive the `TEST` pin (default 0; the 4004 oracles hard-wire it to 0, PF46 section 10.1).
    pub fn set_test(&mut self, asserted: bool) {
        self.test = asserted;
    }

    /// The `(address, byte)` of each undefined opcode executed since `load` (at most
    /// [`MAX_UNDEFINED`]).
    pub fn undefined(&self) -> &[(u16, u8)] {
        &self.undefined
    }

    /// Has the PC wrapped past 2^W by falling through since `load`?
    pub fn wrapped(&self) -> bool {
        self.wrapped
    }

    /// The ROM byte at `address` (0 beyond the image).
    fn fetch(&self, address: usize) -> u8 {
        self.rom.get(address).copied().unwrap_or(0)
    }

    fn defect(&self) -> Option<Defect> {
        self.defect.and_then(|i| Defect::ALL.get(i).copied())
    }
}

impl Oracle for IsaOracle {
    fn name(&self) -> &str {
        &self.name
    }

    fn reset(&mut self) {
        self.rom.clear();
        self.state = ArchState::default();
        self.undefined.clear();
        self.wrapped = false;
    }

    fn load(&mut self, program: &[u8]) -> Result<(), OracleError> {
        let size = 1usize << self.isa.width();
        if program.len() > size {
            return Err(OracleError::new(format!(
                "program of {} bytes does not fit in the 2^{} address space",
                program.len(),
                self.isa.width()
            )));
        }
        self.rom = program.to_vec();
        Ok(())
    }

    fn step(&mut self) -> Result<Retired, OracleError> {
        if self.state.halted {
            return Err(OracleError::new("the machine is halted"));
        }
        let size = 1usize << self.isa.width();
        let pc = usize::from(self.state.pc);
        let byte0 = self.fetch(pc);
        let byte1 = self.fetch((pc + 1) & (size - 1));
        let case = Case {
            state: self.state,
            byte0,
            byte1,
            test: self.test,
        };
        let (next, used) =
            step_scalar(&self.isa, &case, self.defect()).map_err(OracleError::new)?;
        // Fell through the end of the address space? (`JUN JMS BBL` set the PC outright, so
        // landing on the wrapped address is a jump, not a wrap.) Non-short-circuit `&` keeps
        // this one expression, not three paths.
        let end = pc + usize::from(used);
        let sets_pc = matches!(mnemonic(byte0), "JUN" | "JMS" | "BBL");
        self.wrapped |= (end >= size) & !sets_pc & (usize::from(next.pc) == end & (size - 1));
        self.state = next;
        if decode(byte0).is_none() {
            if self.undefined.len() < MAX_UNDEFINED {
                self.undefined.push((pc as u16, byte0));
            }
            return Err(OracleError::new(format!(
                "opcode {byte0:#04x} at {pc:#05x} is outside the 21 defined opcodes: executed as a NOP"
            )));
        }
        Ok(Retired {
            pc_before: pc as u16,
            mnemonic: mnemonic(byte0).to_string(),
        })
    }

    fn state(&self) -> Result<ArchState, OracleError> {
        Ok(self.state)
    }
}

impl GateMutable for IsaOracle {
    fn mutation_count(&self) -> usize {
        Defect::ALL.len()
    }

    fn mutation_label(&self, index: usize) -> Option<String> {
        Defect::ALL.get(index).map(|d| d.label().to_string())
    }

    fn set_mutation(&mut self, index: Option<usize>) -> Result<(), OracleError> {
        match index {
            Some(i) if i >= Defect::ALL.len() => Err(OracleError::new(format!(
                "mutation {i} out of range (0..{})",
                Defect::ALL.len()
            ))),
            other => {
                self.defect = other;
                Ok(())
            }
        }
    }

    fn active_mutation(&self) -> Option<usize> {
        self.defect
    }
}
