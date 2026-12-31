//! A validating, recording, fault-injectable harness around [`CLRSimulator`].
//!
//! Same contract as the JVM fake (`jvm-simulator/src/fake.rs`): the faithful
//! simulator stays the execution oracle, this wrapper never re-implements it,
//! and backends prove what they emit by loading it here. Differences are only
//! where CIL differs from JVM bytecode: a 0xFE two-byte prefix (only `cgt`
//! below it), 4-byte tokens on calls/branches/box, an 8-byte `ldc.i8`, and
//! multi-method programs whose entry index must be in range.

use super::{
    CLRSimulator, CLRTrace, MethodCode, CEQ_BYTE, CGT_BYTE, CLT_BYTE, OP_ADD, OP_AND, OP_BOX,
    OP_BR, OP_BRFALSE, OP_BRFALSE_S, OP_BRTRUE, OP_BRTRUE_S, OP_BR_S, OP_CALL, OP_CONV_I4,
    OP_CONV_I8, OP_DIV, OP_DUP, OP_ISINST, OP_LDARG_0, OP_LDARG_3, OP_LDARG_S, OP_LDC_I4,
    OP_LDC_I4_0, OP_LDC_I4_8, OP_LDC_I4_M1, OP_LDC_I4_S, OP_LDC_I8, OP_LDELEM_REF, OP_LDLOC_0,
    OP_LDLOC_3, OP_LDLOC_S, OP_LDNULL, OP_NEG, OP_NEWARR, OP_NOP, OP_NOT, OP_PREFIX_FE, OP_REM,
    OP_RET, OP_STELEM_REF, OP_STLOC_0, OP_STLOC_3, OP_STLOC_S, OP_UNBOX_ANY, OP_XOR,
};

/// Width in bytes of the instruction starting at `body[index]`, or `None`
/// for a byte no oracle opcode decodes. Mirrors the oracle's own `pc +=`
/// advances exactly, including the two-byte `0xFE` prefix.
fn instr_width(body: &[u8], index: usize) -> Option<usize> {
    let byte = *body.get(index)?;
    if byte == OP_PREFIX_FE {
        return match body.get(index + 1) {
            Some(second) if *second == CEQ_BYTE || *second == CGT_BYTE || *second == CLT_BYTE => {
                Some(2)
            }
            _ => None,
        };
    }
    if byte == OP_NOP
        || (OP_LDARG_0..=OP_LDARG_3).contains(&byte)
        || (OP_LDLOC_0..=OP_LDLOC_3).contains(&byte)
        || (OP_STLOC_0..=OP_STLOC_3).contains(&byte)
        || byte == OP_LDNULL
        || byte == OP_LDC_I4_M1
        || (OP_LDC_I4_0..=OP_LDC_I4_8).contains(&byte)
        || byte == OP_DUP
        || byte == OP_RET
        || (OP_ADD..=OP_DIV).contains(&byte)
        || byte == OP_REM
        || (OP_AND..=OP_XOR).contains(&byte)
        || byte == OP_NEG
        || byte == OP_NOT
        || (OP_CONV_I4..=OP_CONV_I8).contains(&byte)
        || byte == OP_LDELEM_REF
        || byte == OP_STELEM_REF
    {
        return Some(1);
    }
    if byte == OP_LDLOC_S
        || byte == OP_STLOC_S
        || byte == OP_LDARG_S
        || byte == OP_LDC_I4_S
        || byte == OP_BR_S
        || byte == OP_BRFALSE_S
        || byte == OP_BRTRUE_S
    {
        return Some(2);
    }
    if byte == OP_LDC_I4
        || byte == OP_CALL
        || byte == OP_BR
        || byte == OP_BRFALSE
        || byte == OP_BRTRUE
        || byte == OP_BOX
        || byte == OP_NEWARR
        || byte == OP_UNBOX_ANY
        || byte == OP_ISINST
    {
        return Some(5);
    }
    if byte == OP_LDC_I8 {
        return Some(9);
    }
    None
}

/// A scripted boundary fault, applied in script order at load/run time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VmFault {
    /// `load`/`load_program` fails with the reason instead of installing.
    RefuseLoad { reason: &'static str },
    /// XOR one installed byte of the entry method before delegating.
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
    UnknownOpcode {
        method: usize,
        index: usize,
        byte: u8,
    },
    /// A second prefix byte the oracle does not implement.
    UnknownTwoByte {
        method: usize,
        index: usize,
        second: u8,
    },
    /// An instruction's operands run past the method end. Fail-closed:
    /// a truncated method is refused, never executed into the void.
    TruncatedProgram { method: usize, index: usize },
    /// The entry index is past the method table. The oracle would panic
    /// on its assert; the fake refuses before anything is installed.
    EntryOutOfRange { entry: usize, len: usize },
    /// A [`VmFault::CorruptByte`] points past the entry method end.
    CorruptOutOfRange { index: usize, len: usize },
}

impl std::fmt::Display for FakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LoadRefused { reason } => write!(f, "fake CLR refused the load: {reason}"),
            Self::UnknownOpcode {
                method,
                index,
                byte,
            } => write!(
                f,
                "method {method} byte {index} is not a known opcode: 0x{byte:02X}"
            ),
            Self::UnknownTwoByte {
                method,
                index,
                second,
            } => write!(
                f,
                "method {method} byte {index}: unknown 0xFE prefix second byte 0x{second:02X}"
            ),
            Self::TruncatedProgram { method, index } => write!(
                f,
                "method {method} instruction at {index} runs past the method end"
            ),
            Self::EntryOutOfRange { entry, len } => {
                write!(f, "entry {entry} past the {len}-method table")
            }
            Self::CorruptOutOfRange { index, len } => {
                write!(f, "corrupt index {index} past method end {len}")
            }
        }
    }
}

impl std::error::Error for FakeError {}

/// What one accepted load installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadRecord {
    /// Method count in the installed table.
    pub num_methods: usize,
    /// Entry method index.
    pub entry: usize,
    /// Installed body lengths, one per method.
    pub lens: Vec<usize>,
}

/// The harness: validation + recording + faults in front of the oracle.
pub struct FakeClr {
    inner: CLRSimulator,
    faults: Vec<VmFault>,
    loads: Vec<LoadRecord>,
    steps_executed: usize,
}

impl FakeClr {
    /// Wrap a fresh oracle with no faults scripted.
    pub fn new() -> Self {
        Self {
            inner: CLRSimulator::new(),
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

    /// Validate one method body instruction by instruction.
    fn validate_body(&self, method: usize, body: &[u8]) -> Result<(), FakeError> {
        let mut index = 0;
        while index < body.len() {
            match instr_width(body, index) {
                None => {
                    let byte = body[index];
                    if byte == OP_PREFIX_FE {
                        return Err(FakeError::UnknownTwoByte {
                            method,
                            index,
                            second: *body.get(index + 1).unwrap_or(&0),
                        });
                    }
                    return Err(FakeError::UnknownOpcode {
                        method,
                        index,
                        byte,
                    });
                }
                Some(width) => {
                    if index + width > body.len() {
                        return Err(FakeError::TruncatedProgram { method, index });
                    }
                    index += width;
                }
            }
        }
        Ok(())
    }

    /// Validate, apply load-time faults, then install the program.
    pub fn load_program(
        &mut self,
        methods: Vec<MethodCode>,
        entry: usize,
    ) -> Result<(), FakeError> {
        for fault in &self.faults {
            if let VmFault::RefuseLoad { reason } = fault {
                return Err(FakeError::LoadRefused { reason });
            }
        }
        if entry >= methods.len() {
            return Err(FakeError::EntryOutOfRange {
                entry,
                len: methods.len(),
            });
        }
        for (m, method) in methods.iter().enumerate() {
            self.validate_body(m, &method.body)?;
        }
        let mut methods = methods;
        let entry_len = methods[entry].body.len();
        for fault in &self.faults {
            if let VmFault::CorruptByte { index, xor } = fault {
                let body = &mut methods[entry].body;
                let cell = body.get_mut(*index).ok_or(FakeError::CorruptOutOfRange {
                    index: *index,
                    len: entry_len,
                })?;
                *cell ^= xor;
            }
        }
        let lens: Vec<usize> = methods.iter().map(|m| m.body.len()).collect();
        let num_methods = lens.len();
        self.inner.load_program(methods, entry);
        self.loads.push(LoadRecord {
            num_methods,
            entry,
            lens,
        });
        Ok(())
    }

    /// The legacy single-method entry point, validated the same way.
    pub fn load(&mut self, bytecode: &[u8], num_locals: usize) -> Result<(), FakeError> {
        self.load_program(
            vec![MethodCode {
                body: bytecode.to_vec(),
                num_locals,
                num_args: 0,
            }],
            0,
        )
    }

    /// One delegated step.
    pub fn step(&mut self) -> CLRTrace {
        let trace = self.inner.step();
        self.steps_executed += 1;
        trace
    }

    /// Run until halt or the step cap, whichever the faults allow first.
    pub fn run(&mut self, max_steps: usize) -> Vec<CLRTrace> {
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

impl Default for FakeClr {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::FakeClr;
    use crate::{CLRSimulator, CLRTrace, MethodCode, OP_LDC_I4, OP_LDC_I4_S, OP_PREFIX_FE, OP_RET};

    /// One method: `ldc.i4.s 42; ret`. Pushes 42, then halts.
    fn push_42() -> Vec<u8> {
        vec![OP_LDC_I4_S, 42, OP_RET]
    }

    fn descriptions(traces: &[CLRTrace]) -> Vec<String> {
        traces.iter().map(|t| t.description.clone()).collect()
    }

    #[test]
    fn clean_fake_agrees_with_the_bare_oracle_and_records_the_load() {
        let program = push_42();
        let mut fake = FakeClr::new();
        fake.load(&program, 0).expect("known opcodes load");
        let fake_traces = fake.run(100);

        let mut bare = CLRSimulator::new();
        bare.load(&program, 0);
        let bare_traces = bare.run(100);

        assert_eq!(descriptions(&fake_traces), descriptions(&bare_traces));
        assert_eq!(fake.loads().len(), 1);
        assert_eq!(fake.loads()[0].lens, vec![program.len()]);
        assert_eq!(fake.loads()[0].entry, 0);
        assert_eq!(fake.steps_executed(), bare_traces.len());
    }

    #[test]
    fn unknown_opcode_refuses_and_installs_nothing() {
        let mut fake = FakeClr::new();
        let err = fake.load(&[0xFF], 0).expect_err("0xFF is no opcode");
        assert!(matches!(
            err,
            super::FakeError::UnknownOpcode {
                method: 0,
                index: 0,
                byte: 0xFF
            }
        ));
        assert!(fake.loads().is_empty());
    }

    #[test]
    fn unknown_two_byte_refuses() {
        let mut fake = FakeClr::new();
        let err = fake
            .load(&[OP_PREFIX_FE, 0xFF], 0)
            .expect_err("0xFE 0xFF is unimplemented");
        assert!(matches!(
            err,
            super::FakeError::UnknownTwoByte {
                method: 0,
                index: 0,
                second: 0xFF
            }
        ));
        assert!(fake.loads().is_empty());
    }

    #[test]
    fn truncated_tail_refuses() {
        let mut fake = FakeClr::new();
        let err = fake
            .load(&[OP_LDC_I4], 0)
            .expect_err("ldc.i4 needs four operand bytes");
        assert!(matches!(
            err,
            super::FakeError::TruncatedProgram {
                method: 0,
                index: 0
            }
        ));
        assert!(fake.loads().is_empty());
    }

    #[test]
    fn entry_past_the_table_refuses() {
        let mut fake = FakeClr::new();
        let err = fake
            .load_program(
                vec![MethodCode {
                    body: push_42(),
                    num_locals: 0,
                    num_args: 0,
                }],
                3,
            )
            .expect_err("entry 3 past a 1-method table");
        assert!(matches!(
            err,
            super::FakeError::EntryOutOfRange { entry: 3, len: 1 }
        ));
        assert!(fake.loads().is_empty());
    }

    #[test]
    fn corrupted_immediate_observably_changes_the_run() {
        let program = push_42();
        let mut clean = FakeClr::new();
        clean.load(&program, 0).expect("clean loads");
        let clean_traces = clean.run(100);

        let mut dirty = FakeClr::new();
        dirty.script(super::VmFault::CorruptByte {
            index: 1,
            xor: 0xFF,
        });
        dirty.load(&program, 0).expect("corruption is not refusal");
        let dirty_traces = dirty.run(100);

        // Same shape (ldc + ret), different pushed value — the fault is
        // not silent.
        assert_eq!(clean_traces.len(), dirty_traces.len());
        assert_ne!(descriptions(&clean_traces), descriptions(&dirty_traces));
        assert!(descriptions(&clean_traces)[0].contains("42"));
        assert!(fake_loads_one(&dirty));
    }

    fn fake_loads_one(fake: &FakeClr) -> bool {
        fake.loads().len() == 1
    }

    #[test]
    fn truncated_run_stops_early() {
        let mut fake = FakeClr::new();
        fake.script(super::VmFault::TruncateSteps { max: 1 });
        fake.load(&push_42(), 0).expect("loads");
        let traces = fake.run(100);
        assert_eq!(traces.len(), 1);
        assert_eq!(fake.steps_executed(), 1);
    }
}
