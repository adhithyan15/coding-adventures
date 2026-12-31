//! A validating, recording, fault-injectable harness around [`JVMSimulator`].
//!
//! The faithful simulator is the execution oracle; this wrapper is the test
//! double. It never re-implements execution (every step delegates), so it
//! cannot drift from the oracle. Its three jobs:
//!
//! 1. **Validate inputs** — every loaded byte must be a known opcode, or
//!    `load` refuses loudly. Backends prove what they emit by loading it here.
//! 2. **Record everything** — every load and the step count are kept for
//!    assertions about what the backend passed in.
//! 3. **Inject faults** — scripted boundary faults (refused loads, corrupted
//!    bytes, truncated runs) prove callers handle a hostile VM, not just a
//!    correct one.

use super::{
    JVMSimulator, JVMTrace, OP_BIPUSH, OP_GOTO, OP_IADD, OP_ICONST_0, OP_ICONST_5, OP_IDIV,
    OP_IF_ICMPEQ, OP_IF_ICMPGT, OP_ILOAD, OP_ILOAD_0, OP_ILOAD_3, OP_IMUL, OP_IRETURN, OP_ISTORE,
    OP_ISTORE_0, OP_ISTORE_3, OP_ISUB, OP_LDC, OP_RETURN,
};

/// Every opcode byte the oracle implements: `iconst_0..=iconst_5` plus the
/// single-byte operations below.
fn is_known_opcode(byte: u8) -> bool {
    (OP_ICONST_0..=OP_ICONST_5).contains(&byte)
        || matches!(
            byte,
            OP_BIPUSH
                | OP_LDC
                | OP_ILOAD
                | OP_ILOAD_0
                | OP_ILOAD_3
                | OP_ISTORE
                | OP_ISTORE_0
                | OP_ISTORE_3
                | OP_IADD
                | OP_ISUB
                | OP_IMUL
                | OP_IDIV
                | OP_IF_ICMPEQ
                | OP_IF_ICMPGT
                | OP_GOTO
                | OP_IRETURN
                | OP_RETURN
        )
}

/// A scripted boundary fault, applied in script order at `load`/`run` time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VmFault {
    /// `load` fails with the reason instead of installing the program.
    RefuseLoad { reason: &'static str },
    /// XOR one installed bytecode byte before delegating the load.
    CorruptByte { index: usize, xor: u8 },
    /// `run` stops after this many steps even if the program has not halted.
    TruncateSteps { max: usize },
}

/// Why a load was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FakeError {
    /// A scripted [`VmFault::RefuseLoad`] fired.
    LoadRefused { reason: &'static str },
    /// A byte no oracle opcode decodes. Fail-closed: nothing is installed.
    UnknownOpcode { index: usize, byte: u8 },
    /// An instruction's operands run past the program end. Fail-closed:
    /// a truncated program is refused, never executed into the void.
    TruncatedProgram { index: usize },
    /// A [`VmFault::CorruptByte`] points past the end of the program.
    CorruptOutOfRange { index: usize, len: usize },
}

impl std::fmt::Display for FakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LoadRefused { reason } => write!(f, "fake JVM refused the load: {reason}"),
            Self::UnknownOpcode { index, byte } => {
                write!(f, "byte {index} is not a known opcode: 0x{byte:02X}")
            }
            Self::TruncatedProgram { index } => {
                write!(f, "instruction at {index} runs past the program end")
            }
            Self::CorruptOutOfRange { index, len } => {
                write!(f, "corrupt index {index} past program end {len}")
            }
        }
    }
}

impl std::error::Error for FakeError {}

/// What one accepted `load` installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadRecord {
    /// Installed bytecode length in bytes.
    pub len: usize,
    /// Constant-pool length.
    pub constants_len: usize,
    /// Configured local count.
    pub num_locals: usize,
}

/// The harness: validation + recording + faults in front of the oracle.
pub struct FakeJvm {
    inner: JVMSimulator,
    faults: Vec<VmFault>,
    loads: Vec<LoadRecord>,
    steps_executed: usize,
}

impl FakeJvm {
    /// Wrap a fresh oracle with no faults scripted.
    pub fn new() -> Self {
        Self {
            inner: JVMSimulator::new(),
            faults: Vec::new(),
            loads: Vec::new(),
            steps_executed: 0,
        }
    }

    /// Script one fault, applied in order with the others at load/run time.
    pub fn script(&mut self, fault: VmFault) {
        self.faults.push(fault);
    }

    /// Every accepted load, oldest first.
    pub fn loads(&self) -> &[LoadRecord] {
        &self.loads
    }

    /// Steps delegated to the oracle so far.
    pub fn steps_executed(&self) -> usize {
        self.steps_executed
    }

    /// The oracle underneath, for agreement checks against a bare run.
    pub fn oracle(&self) -> &JVMSimulator {
        &self.inner
    }

    /// Validate, apply load-time faults, then install. On any refusal
    /// nothing is installed and the previous program (if any) is untouched.
    pub fn load(
        &mut self,
        bytecode: &[u8],
        constants: &[i32],
        num_locals: usize,
    ) -> Result<(), FakeError> {
        for fault in &self.faults {
            if let VmFault::RefuseLoad { reason } = fault {
                return Err(FakeError::LoadRefused { reason });
            }
        }
        // Walk instruction by instruction, skipping operand bytes exactly
        // as the oracle's assembler lays them out: one extra byte after
        // BIPUSH/ILOAD/ISTORE/LDC, two after GOTO/IF_*. A truncated tail
        // is refused — the oracle would step off the end.
        let mut index = 0;
        while index < bytecode.len() {
            let byte = bytecode[index];
            if !is_known_opcode(byte) {
                return Err(FakeError::UnknownOpcode { index, byte });
            }
            let width = match byte {
                OP_BIPUSH | OP_ILOAD | OP_ISTORE | OP_LDC => 2,
                OP_GOTO | OP_IF_ICMPEQ | OP_IF_ICMPGT => 3,
                _ => 1,
            };
            if index + width > bytecode.len() {
                return Err(FakeError::TruncatedProgram { index });
            }
            index += width;
        }
        let mut installed = bytecode.to_vec();
        let len = installed.len();
        for fault in &self.faults {
            if let VmFault::CorruptByte { index, xor } = fault {
                let cell = installed
                    .get_mut(*index)
                    .ok_or(FakeError::CorruptOutOfRange { index: *index, len })?;
                *cell ^= xor;
            }
        }
        self.inner.load(&installed, constants, num_locals);
        self.loads.push(LoadRecord {
            len: installed.len(),
            constants_len: constants.len(),
            num_locals,
        });
        Ok(())
    }

    /// One delegated step.
    pub fn step(&mut self) -> JVMTrace {
        let trace = self.inner.step();
        self.steps_executed += 1;
        trace
    }

    /// Run until halt or the step cap, whichever the faults allow first.
    pub fn run(&mut self, max_steps: usize) -> Vec<JVMTrace> {
        let mut cap = max_steps;
        for fault in &self.faults {
            if let VmFault::TruncateSteps { max } = fault {
                cap = cap.min(*max);
            }
        }
        let mut traces = Vec::new();
        for _ in 0..cap {
            if self.inner.halted {
                break;
            }
            traces.push(self.step());
        }
        traces
    }
}

impl Default for FakeJvm {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{FakeJvm, OP_BIPUSH, OP_IRETURN};
    use crate::JVMSimulator;

    /// `bipush 42; ireturn`: returns 42 and halts.
    fn return_42() -> Vec<u8> {
        vec![OP_BIPUSH, 42, OP_IRETURN]
    }

    #[test]
    fn clean_fake_agrees_with_the_bare_oracle_and_records_the_load() {
        let program = return_42();
        let mut fake = FakeJvm::new();
        fake.load(&program, &[], 0).expect("known opcodes load");
        let fake_traces = fake.run(100);

        let mut bare = JVMSimulator::new();
        bare.load(&program, &[], 0);
        let bare_traces = bare.run(100);

        assert_eq!(fake_traces.len(), bare_traces.len());
        assert_eq!(fake.loads().len(), 1);
        assert_eq!(fake.loads()[0].len, program.len());
        assert_eq!(fake.steps_executed(), bare_traces.len());
    }

    #[test]
    fn unknown_opcode_refuses_and_installs_nothing() {
        let mut fake = FakeJvm::new();
        let err = fake.load(&[0xFF], &[], 0).expect_err("0xFF is no opcode");
        assert!(matches!(
            err,
            super::FakeError::UnknownOpcode {
                index: 0,
                byte: 0xFF
            }
        ));
        assert!(fake.loads().is_empty());
    }

    #[test]
    fn truncated_tail_refuses() {
        let mut fake = FakeJvm::new();
        let err = fake
            .load(&[OP_BIPUSH], &[], 0)
            .expect_err("bipush needs its immediate");
        assert!(matches!(
            err,
            super::FakeError::TruncatedProgram { index: 0 }
        ));
        assert!(fake.loads().is_empty());
    }

    #[test]
    fn refused_load_leaves_no_record() {
        let mut fake = FakeJvm::new();
        fake.script(super::VmFault::RefuseLoad {
            reason: "disk on fire",
        });
        let err = fake
            .load(&return_42(), &[], 0)
            .expect_err("scripted refusal fires");
        assert!(matches!(
            err,
            super::FakeError::LoadRefused {
                reason: "disk on fire"
            }
        ));
        assert!(fake.loads().is_empty());
    }

    #[test]
    fn corrupted_byte_observably_changes_the_run() {
        let program = return_42();
        let mut clean = FakeJvm::new();
        clean.load(&program, &[], 0).expect("clean loads");
        let clean_traces = clean.run(100);

        let mut dirty = FakeJvm::new();
        dirty.script(super::VmFault::CorruptByte {
            index: 1,
            xor: 0xFF,
        });
        dirty
            .load(&program, &[], 0)
            .expect("corruption is not refusal");
        dirty.run(100);

        // Byte 1 is the bipush immediate. Clean pushes 42; corrupted it
        // pushes (42 ^ 0xFF) as a signed byte. Same trace count,
        // observably different result — the fault is not silent.
        assert_eq!(clean.oracle().return_value, Some(42));
        assert_eq!(
            dirty.oracle().return_value,
            Some((42u8 ^ 0xFF) as i8 as i32)
        );
        assert_ne!(clean.oracle().return_value, dirty.oracle().return_value);
        assert_eq!(dirty.loads()[0].len, program.len());
        let _ = clean_traces;
    }

    #[test]
    fn truncated_run_stops_early() {
        let mut fake = FakeJvm::new();
        fake.script(super::VmFault::TruncateSteps { max: 1 });
        fake.load(&return_42(), &[], 0).expect("loads");
        let traces = fake.run(100);
        assert_eq!(traces.len(), 1);
        assert_eq!(fake.steps_executed(), 1);
    }
}
