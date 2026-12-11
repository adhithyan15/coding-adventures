//! Mock oracles shared by the test files.
//!
//! * [`Script`] is a fully scriptable oracle: a closure decides what every step
//!   returns, so a test can make an oracle lie in exactly one field, fail in one
//!   place, or disagree on everything.
//! * [`MiniCpu`] is a tiny but real CPU (six opcodes) that implements
//!   [`GateMutable`], standing in for the future netlist adapter.  Its mutants
//!   are the kind of single faults a stuck-at gate would cause.
#![allow(dead_code)]

use cpu_lockstep::{ArchState, GateMutable, Oracle, OracleError, Retired};

type StepFn = Box<dyn FnMut(usize) -> Result<(u16, String, ArchState), String>>;

/// An oracle whose behaviour is a closure of the step number (1-based).
pub struct Script {
    pub name: String,
    pub reset_state: ArchState,
    pub step_fn: StepFn,
    pub fail_load: bool,
    /// `state()` fails once this many steps have run.
    pub fail_state_after: Option<usize>,
    count: usize,
    current: ArchState,
}

impl Script {
    pub fn new(name: &str, step_fn: StepFn) -> Self {
        Script {
            name: name.to_string(),
            reset_state: ArchState::default(),
            step_fn,
            fail_load: false,
            fail_state_after: None,
            count: 0,
            current: ArchState::default(),
        }
    }

    /// An oracle that retires `NOP` forever, never halting, state unchanged.
    pub fn idle(name: &str) -> Self {
        Script::new(
            name,
            Box::new(|n| Ok(((n & 0xFFFF) as u16, "NOP".into(), ArchState::default()))),
        )
    }

    /// An oracle that halts at step `n` in an otherwise-zero state.
    pub fn halts_at(name: &str, n: usize) -> Self {
        Script::new(
            name,
            Box::new(move |i| {
                let st = ArchState {
                    halted: i == n,
                    pc: u16::try_from(i).unwrap(),
                    ..ArchState::default()
                };
                Ok((u16::try_from(i - 1).unwrap(), "NOP".into(), st))
            }),
        )
    }
}

impl Oracle for Script {
    fn name(&self) -> &str {
        &self.name
    }
    fn reset(&mut self) {
        self.count = 0;
        self.current = self.reset_state;
    }
    fn load(&mut self, _program: &[u8]) -> Result<(), OracleError> {
        if self.fail_load {
            Err(OracleError::new("scripted load failure"))
        } else {
            Ok(())
        }
    }
    fn step(&mut self) -> Result<Retired, OracleError> {
        self.count += 1;
        let (pc, m, st) = (self.step_fn)(self.count).map_err(OracleError::new)?;
        self.current = st;
        Ok(Retired {
            pc_before: pc,
            mnemonic: m,
        })
    }
    fn state(&self) -> Result<ArchState, OracleError> {
        match self.fail_state_after {
            Some(n) if self.count >= n => Err(OracleError::new("scripted state failure")),
            _ => Ok(self.current),
        }
    }
}

/// Mutants of [`MiniCpu`].
pub const MUTANTS: [&str; 4] = [
    "ADD drops the carry out",
    "ADD ignores the carry in",
    "XCH never writes the accumulator",
    "LDM of 15 is read as 14 (never exercised by the test program)",
];

/// A six-opcode CPU: `HLT 01`, `CLC F1`, `LDM Dn`, `XCH Bn`, `LD An`, `ADD 8n`.
pub struct MiniCpu {
    name: String,
    rom: Vec<u8>,
    st: ArchState,
    mutation: Option<usize>,
}

impl MiniCpu {
    pub fn new(name: &str) -> Self {
        MiniCpu {
            name: name.to_string(),
            rom: Vec::new(),
            st: ArchState::default(),
            mutation: None,
        }
    }
}

impl Oracle for MiniCpu {
    fn name(&self) -> &str {
        &self.name
    }
    fn reset(&mut self) {
        self.st = ArchState::default();
        self.rom.clear();
    }
    fn load(&mut self, program: &[u8]) -> Result<(), OracleError> {
        self.rom = program.to_vec();
        Ok(())
    }
    fn step(&mut self) -> Result<Retired, OracleError> {
        let pc = self.st.pc;
        let op = *self
            .rom
            .get(usize::from(pc))
            .ok_or_else(|| OracleError::new("fell off the ROM"))?;
        self.st.pc += 1;
        let n = usize::from(op & 0xF);
        let m = match op {
            0x01 => {
                self.st.halted = true;
                "HLT"
            }
            0xF1 => {
                self.st.carry = false;
                "CLC"
            }
            0xD0..=0xDF => {
                self.st.acc = if self.mutation == Some(3) && n == 15 {
                    14
                } else {
                    op & 0xF
                };
                "LDM"
            }
            0xB0..=0xBF => {
                let old = self.st.acc;
                if self.mutation != Some(2) {
                    self.st.acc = self.st.regs[n];
                }
                self.st.regs[n] = old;
                "XCH"
            }
            0xA0..=0xAF => {
                self.st.acc = self.st.regs[n];
                "LD"
            }
            0x80..=0x8F => {
                let cin = if self.mutation == Some(1) {
                    0
                } else {
                    u8::from(self.st.carry)
                };
                let sum = self.st.acc + self.st.regs[n] + cin;
                self.st.acc = sum & 0xF;
                self.st.carry = sum > 15 && self.mutation != Some(0);
                "ADD"
            }
            _ => return Err(OracleError::new(format!("unknown opcode {op:#04x}"))),
        };
        Ok(Retired {
            pc_before: pc,
            mnemonic: m.to_string(),
        })
    }
    fn state(&self) -> Result<ArchState, OracleError> {
        Ok(self.st)
    }
}

impl GateMutable for MiniCpu {
    fn mutation_count(&self) -> usize {
        MUTANTS.len()
    }
    fn mutation_label(&self, index: usize) -> Option<String> {
        MUTANTS.get(index).map(|s| s.to_string())
    }
    fn set_mutation(&mut self, index: Option<usize>) -> Result<(), OracleError> {
        match index {
            Some(i) if i >= MUTANTS.len() => Err(OracleError::new(format!("no mutant {i}"))),
            _ => {
                self.mutation = index;
                Ok(())
            }
        }
    }
    fn active_mutation(&self) -> Option<usize> {
        self.mutation
    }
}

/// `CLC; LDM 9; XCH R2; LDM 9; ADD R2; XCH R3; HLT`.
/// Step 5 (`ADD`) produces ACC=2, CY=1: the first instruction a carry fault can touch.
pub const ADD_PROGRAM: [u8; 7] = [0xF1, 0xD9, 0xB2, 0xD9, 0x82, 0xB3, 0x01];
