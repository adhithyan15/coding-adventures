//! # `IsaOracle`: the system model as a `cpu_lockstep::Oracle`
//!
//! ```text
//!   intel4004-simulator --\
//!   intel4004-gatelevel ---+--> cpu_lockstep::run_lockstep --> Verdict
//!   IsaOracle ------------/         (PF46 tuple + ExtState)
//! ```
//!
//! It owns a ROM image (2^W bytes, zero beyond the program), the core state and the lock-step
//! environment. A `step` is one [`crate::env::system_step`].
//!
//! ## `TEST` is tied off by name
//!
//! The oracles have no `TEST` pin and behave as if it is not asserted. `JCN`'s pin condition
//! is true when the pin is **0**, so an all-zero default input would make every such `JCN`
//! jump. The tie-off is therefore the named constant [`TEST_PIN_NOT_ASSERTED`].
//!
//! ## What is reported, and what is refused
//!
//! * The mnemonic comes from [`crate::opcodes`], from the byte this machine fetched.
//! * `step()` on a halted machine is an error (both oracles do the same).
//! * An undefined byte, or `HLT` with `hlt_enable = false`, **executes** (as a `NOP`) and then
//!   `step()` returns `Err` naming the byte and address: no oracle voted, so a run can never
//!   report "agree" across it. [`IsaOracle::tagged`] lists them.
//! * The model's `pc` is modulo 2^W. The behavioural oracle can hold `0x1000`; wrap it in
//!   [`PcModulo4096`] to compare `pc` modulo 2^12 (spec section 9.1).
//! * A `TEST` level over 1, or a state field wider than the model's (a `pc` of 2^W or more),
//!   makes `step()` fail ([`crate::IsaError::OutOfRange`]); nothing is masked into range.

use crate::concrete::CoreState;
use crate::defect::Defect;
use crate::env::{system_step, System};
use crate::opcodes::describe;
use crate::step::{Isa, Tag};
use cpu_lockstep::{ArchState, ExtFieldSet, ExtState, GateMutable, Oracle, OracleError, Retired};

/// The `TEST` pin level both oracles behave as: 1, "not asserted" (spec section 2.1).
pub const TEST_PIN_NOT_ASSERTED: u8 = 1;

/// Most tagged steps kept per run.
pub const MAX_TAGGED: usize = 16;

/// The system model as a lock-step oracle.
pub struct IsaOracle {
    isa: Isa,
    name: String,
    rom: Vec<u8>,
    system: System,
    test: u8,
    defect: Option<usize>,
    tagged: Vec<(u16, u8, Tag)>,
}

impl IsaOracle {
    /// The model at PC width `w` (`8..=12`).
    pub fn new(w: usize) -> Result<IsaOracle, OracleError> {
        let isa = Isa::new(w).map_err(OracleError::new)?;
        Ok(IsaOracle::from_isa(isa))
    }

    /// The model with these parameters.
    pub fn from_isa(isa: Isa) -> IsaOracle {
        IsaOracle {
            isa,
            name: format!("ingot4x-isa-w{}", isa.width()),
            rom: Vec::new(),
            system: System::reset(),
            test: TEST_PIN_NOT_ASSERTED,
            defect: None,
            tagged: Vec::new(),
        }
    }

    /// Drive the `TEST` pin (model-only: the oracles cannot follow `0`). A level over 1 is
    /// kept as given and refused by the next `step()`.
    pub fn set_test_pin(&mut self, level: u8) {
        self.test = level;
    }

    /// Core plus environment as they are now.
    pub fn system(&self) -> &System {
        &self.system
    }

    /// Overwrite the machine (for tests that start from an arbitrary state).
    pub fn set_system(&mut self, system: System) {
        self.system = system;
    }

    /// The `(address, byte, tag)` of each tagged step since `reset` (at most [`MAX_TAGGED`]).
    pub fn tagged(&self) -> &[(u16, u8, Tag)] {
        &self.tagged
    }

    fn active(&self) -> Option<Defect> {
        self.defect.and_then(|i| Defect::ALL.get(i).copied())
    }
}

impl Oracle for IsaOracle {
    fn name(&self) -> &str {
        &self.name
    }

    fn reset(&mut self) {
        self.rom.clear();
        self.system = System::reset();
        self.tagged.clear();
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
        if self.system.core.arch.halted {
            return Err(OracleError::new("the machine is halted"));
        }
        let pc = self.system.core.arch.pc;
        // The same fetch index as `system_step`; an out-of-width `pc` is refused there.
        let index = usize::from(pc) & ((1usize << self.isa.width()) - 1);
        let byte0 = self.rom.get(index).copied().unwrap_or(0);
        let defect = self.active();
        let out = system_step(
            &self.isa,
            &mut self.system,
            &self.rom,
            self.test,
            true,
            defect,
        )
        .map_err(OracleError::new)?;
        if matches!(out.tag, Tag::UndefinedAsNop | Tag::HltDisabled) {
            if self.tagged.len() < MAX_TAGGED {
                self.tagged.push((pc, byte0, out.tag));
            }
            return Err(OracleError::new(format!(
                "byte {byte0:#04x} at {pc:#05x} is not voted on by the oracles: executed as a NOP ({:?})",
                out.tag
            )));
        }
        Ok(Retired {
            pc_before: pc,
            mnemonic: describe(byte0).mnemonic.to_string(),
        })
    }

    fn state(&self) -> Result<ArchState, OracleError> {
        let CoreState { arch, .. } = self.system.core;
        Ok(arch)
    }

    fn ext_state(&self) -> Result<ExtState, OracleError> {
        Ok(self.system.ext_state())
    }

    fn ext_claims(&self) -> ExtFieldSet {
        ExtFieldSet::ALL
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

/// The largest `pc` [`PcModulo4096`] folds: one two-byte step past `0xFFF`.
const MAX_WRAPPING_PC: u16 = 0x1001;

/// `pc` modulo 2^12, for a `pc` no further than one instruction past `0xFFF`.
fn fold_pc(pc: u16) -> Result<u16, OracleError> {
    if pc <= MAX_WRAPPING_PC {
        Ok(pc & 0x0FFF)
    } else {
        Err(OracleError::new(format!(
            "pc {pc:#06x} is more than one instruction past 0xfff: not a single wrap"
        )))
    }
}

/// Another oracle with its `pc` reported modulo 2^12 (spec section 9.1).
///
/// The behavioural simulator increments `pc` unmasked, so after an instruction ending at
/// `0xFFF` it holds `0x1000` where the model holds 0. Only the two places a `pc` is reported
/// are changed, [`Oracle::state`] and [`Retired::pc_before`]; everything else, extended state
/// included, is forwarded.
///
/// Only that single wrap is folded: a `pc` over `0x1001` is an error, because discarding its
/// high bits would hide a broken oracle behind an agreement.
pub struct PcModulo4096<O>(pub O);

impl<O: Oracle> Oracle for PcModulo4096<O> {
    fn name(&self) -> &str {
        self.0.name()
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn load(&mut self, program: &[u8]) -> Result<(), OracleError> {
        self.0.load(program)
    }
    fn step(&mut self) -> Result<Retired, OracleError> {
        let mut retired = self.0.step()?;
        retired.pc_before = fold_pc(retired.pc_before)?;
        Ok(retired)
    }
    fn state(&self) -> Result<ArchState, OracleError> {
        let mut state = self.0.state()?;
        state.pc = fold_pc(state.pc)?;
        Ok(state)
    }
    fn ext_state(&self) -> Result<ExtState, OracleError> {
        self.0.ext_state()
    }
    fn ext_claims(&self) -> ExtFieldSet {
        self.0.ext_claims()
    }
}
