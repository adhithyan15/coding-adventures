//! The two **host byte ops** of LANG83 Amendment A3 — `host_read_byte` and
//! `host_write_byte` — and the one set of static rules every engine applies to
//! them.
//!
//! A *host call* is a call that leaves the program. These two are the whole
//! byte-stream interface: everything richer (printing a number, reading a
//! line) is meant to be written above them, in portable IIR.
//!
//! | IIR | Meaning |
//! |-----|---------|
//! | `dest <- host_read_byte` | the next input byte, `0..=255`, or `-1` at end of input |
//! | `dest <- host_read_byte eof` | the same, but `eof` (an integer literal) at end of input |
//! | `host_write_byte v` | append the byte `v` to the output; traps outside `0..=255` |
//!
//! # Why the rules live here
//!
//! Eight engines lower these ops. If each decided for itself which forms are
//! well formed, they would drift — which is exactly the failure that made the
//! ops necessary. So the shape of an instruction is decided once, by
//! [`read_byte_end_value`] and [`write_byte_operand`], and every lowering asks.
//!
//! # The type-hint rule (`host_read_byte`)
//!
//! The hint on the `dest` must hold every value the call can produce, so that
//! a read can never trap under the narrow-range rule:
//!
//! | Form | Values | Allowed hints |
//! |------|--------|---------------|
//! | no operand | `-1..=255` | `i16`, `i32`, `i64` |
//! | `eof` operand | `0..=255` and `eof` | `u8`, `u16`, `u32`, `i16`, `i32`, `i64` whose range holds `eof` |
//!
//! So `u8` needs the operand form (`u8` cannot hold `-1`), and `u4` is never
//! allowed (it cannot hold a byte).

use crate::exception_kind::TRAP_TYPE;
use crate::function::IIRFunction;
use crate::instr::{IIRInstr, Operand};
use crate::module::IIRModule;

/// The mnemonic of the read op.
pub const HOST_READ_BYTE: &str = "host_read_byte";
/// The mnemonic of the write op.
pub const HOST_WRITE_BYTE: &str = "host_write_byte";
/// What `host_read_byte` with no operand yields at end of input.
pub const END_OF_INPUT: i64 = -1;

/// Why a host byte instruction is malformed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostOpFault {
    /// `host_read_byte` without a `dest`.
    MissingDest,
    /// `host_write_byte` with a `dest`.
    UnexpectedDest,
    /// The wrong operands; the payload says what was expected.
    BadOperands(&'static str),
    /// The `dest` hint cannot hold every possible result.
    BadTypeHint {
        /// The offending hint.
        hint: String,
        /// The end-of-input operand, if there was one.
        eof: Option<i64>,
    },
}

/// A malformed host byte instruction, and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostOpError {
    /// The enclosing function.
    pub function: String,
    /// The op's mnemonic.
    pub op: &'static str,
    /// What is wrong with it.
    pub fault: HostOpFault,
}

impl std::fmt::Display for HostOpFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HostOpFault::MissingDest => f.write_str("requires a dest"),
            HostOpFault::UnexpectedDest => f.write_str("must not have a dest"),
            HostOpFault::BadOperands(want) => write!(f, "expects {want}"),
            HostOpFault::BadTypeHint { hint, eof: None } => write!(
                f,
                "BadTypeHint: {hint:?} cannot hold -1..=255 (use i16, i32, i64, or give an end-of-input operand)"
            ),
            HostOpFault::BadTypeHint { hint, eof: Some(eof) } => write!(
                f,
                "BadTypeHint: {hint:?} cannot hold 0..=255 and the end-of-input value {eof}"
            ),
        }
    }
}

impl std::fmt::Display for HostOpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "function {:?}: {} {}", self.function, self.op, self.fault)
    }
}

impl std::error::Error for HostOpError {}

/// The inclusive range of an integer hint a read's `dest` may carry.
fn hint_range(hint: &str) -> Option<(i64, i64)> {
    Some(match hint {
        "u8" => (0, i64::from(u8::MAX)),
        "u16" => (0, i64::from(u16::MAX)),
        "u32" => (0, i64::from(u32::MAX)),
        "i16" => (i64::from(i16::MIN), i64::from(i16::MAX)),
        "i32" => (i64::from(i32::MIN), i64::from(i32::MAX)),
        "i64" => (i64::MIN, i64::MAX),
        _ => return None,
    })
}

/// Check a `host_read_byte` and return the value it yields at end of input
/// (the operand, or [`END_OF_INPUT`]).
///
/// ```
/// use interpreter_ir::host_ops::read_byte_end_value;
/// use interpreter_ir::{IIRInstr, Operand};
///
/// let plain = IIRInstr::new("host_read_byte", Some("c".into()), vec![], "i64");
/// assert_eq!(read_byte_end_value(&plain), Ok(-1));
///
/// // Brainfuck's `,`: a u8 cell, zero at end of input.
/// let cell = IIRInstr::new("host_read_byte", Some("c".into()), vec![Operand::Int(0)], "u8");
/// assert_eq!(read_byte_end_value(&cell), Ok(0));
///
/// // u8 cannot hold -1, so the plain form refuses it.
/// let bad = IIRInstr::new("host_read_byte", Some("c".into()), vec![], "u8");
/// assert!(read_byte_end_value(&bad).is_err());
/// ```
pub fn read_byte_end_value(instr: &IIRInstr) -> Result<i64, HostOpFault> {
    if instr.dest.is_none() {
        return Err(HostOpFault::MissingDest);
    }
    let eof = match instr.srcs.as_slice() {
        [] => None,
        [Operand::Int(n)] => Some(*n),
        _ => return Err(HostOpFault::BadOperands("no operand, or one integer literal")),
    };
    let bad_hint = || HostOpFault::BadTypeHint { hint: instr.type_hint.clone(), eof };
    let (lo, hi) = hint_range(&instr.type_hint).ok_or_else(bad_hint)?;
    let end = eof.unwrap_or(END_OF_INPUT);
    if lo <= end.min(0) && hi >= end.max(255) {
        Ok(end)
    } else {
        Err(bad_hint())
    }
}

/// Check a `host_write_byte` and return its one value operand.
pub fn write_byte_operand(instr: &IIRInstr) -> Result<&Operand, HostOpFault> {
    if instr.dest.is_some() {
        return Err(HostOpFault::UnexpectedDest);
    }
    match instr.srcs.as_slice() {
        [value] => Ok(value),
        _ => Err(HostOpFault::BadOperands("exactly one value operand")),
    }
}

/// Every malformed host byte instruction in `module`, in program order.
pub fn host_op_errors(module: &IIRModule) -> Vec<HostOpError> {
    let mut errors = Vec::new();
    for func in &module.functions {
        for instr in &func.instructions {
            let (op, fault) = match instr.op.as_str() {
                HOST_READ_BYTE => (HOST_READ_BYTE, read_byte_end_value(instr).err()),
                HOST_WRITE_BYTE => (HOST_WRITE_BYTE, write_byte_operand(instr).err()),
                _ => continue,
            };
            if let Some(fault) = fault {
                errors.push(HostOpError { function: func.name.clone(), op, fault });
            }
        }
    }
    errors
}

/// `true` for an IIR type that is certainly not an integer.
fn is_non_integer_type(ty: &str) -> bool {
    matches!(ty, "f32" | "f64" | "str") || ty.starts_with("array<")
}

/// `true` if `value` can be seen, without running the program, to be a
/// non-integer: a float or string literal, or a variable every one of whose
/// definitions has a non-integer type.
fn is_statically_non_integer(func: &IIRFunction, value: &Operand) -> bool {
    match value {
        Operand::Float(_) | Operand::Str(_) | Operand::Bytes(_) => true,
        Operand::Int(_) | Operand::Bool(_) => false,
        Operand::Var(name) => {
            let mut types = func
                .params
                .iter()
                .filter(|(p, _)| p == name)
                .map(|(_, t)| t.as_str())
                .chain(
                    func.instructions
                        .iter()
                        .filter(|i| i.dest.as_deref() == Some(name))
                        .map(|i| i.type_hint.as_str()),
                )
                .peekable();
            types.peek().is_some() && types.all(is_non_integer_type)
        }
    }
}

/// Rewrite every `host_write_byte` of a statically non-integer value into
/// `trap "Trap.Type"`, the meaning A3 gives it.
///
/// An engine with typed registers has no run-time tag to test, so this is how
/// it lowers the case: the shared lowering layer calls it once, and the engine
/// only ever sees integer writes. An engine that *does* carry tags (the VM)
/// traps the same way at run time and needs no rewrite.
pub fn trap_static_non_integer_writes(module: &mut IIRModule) {
    for func in &mut module.functions {
        let bad: Vec<usize> = func
            .instructions
            .iter()
            .enumerate()
            .filter(|(_, i)| i.op == HOST_WRITE_BYTE)
            .filter(|(_, i)| write_byte_operand(i).is_ok_and(|v| is_statically_non_integer(func, v)))
            .map(|(idx, _)| idx)
            .collect();
        for idx in bad {
            func.instructions[idx] =
                IIRInstr::new("trap", None, vec![Operand::Str(TRAP_TYPE.into())], "void");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(eof: Option<i64>, hint: &str) -> IIRInstr {
        IIRInstr::new(HOST_READ_BYTE, Some("c".into()), eof.map(Operand::Int).into_iter().collect(), hint)
    }

    #[test]
    fn plain_reads_need_a_signed_hint_of_at_least_16_bits() {
        for hint in ["i16", "i32", "i64"] {
            assert_eq!(read_byte_end_value(&read(None, hint)), Ok(-1), "{hint}");
        }
        for hint in ["u4", "u8", "i8", "u16", "u32", "u64", "bool", "any", "str", "f64"] {
            assert!(read_byte_end_value(&read(None, hint)).is_err(), "{hint}");
        }
    }

    #[test]
    fn eof_reads_need_a_hint_that_holds_bytes_and_the_operand() {
        for hint in ["u8", "u16", "u32", "i16", "i32", "i64"] {
            assert_eq!(read_byte_end_value(&read(Some(0), hint)), Ok(0), "{hint}");
        }
        assert_eq!(read_byte_end_value(&read(Some(255), "u8")), Ok(255));
        assert_eq!(read_byte_end_value(&read(Some(256), "u16")), Ok(256));
        assert_eq!(read_byte_end_value(&read(Some(-1), "i16")), Ok(-1));
        for (eof, hint) in [(256, "u8"), (-1, "u8"), (-1, "u32"), (40_000, "i16"), (0, "u4"), (0, "i8"), (0, "u64")] {
            assert!(read_byte_end_value(&read(Some(eof), hint)).is_err(), "{eof} {hint}");
        }
    }

    #[test]
    fn operand_and_dest_shapes_are_checked() {
        let no_dest = IIRInstr::new(HOST_READ_BYTE, None, vec![], "i64");
        assert_eq!(read_byte_end_value(&no_dest), Err(HostOpFault::MissingDest));
        let var = IIRInstr::new(HOST_READ_BYTE, Some("c".into()), vec![Operand::Var("e".into())], "i64");
        assert!(matches!(read_byte_end_value(&var), Err(HostOpFault::BadOperands(_))));
        let with_dest = IIRInstr::new(HOST_WRITE_BYTE, Some("x".into()), vec![Operand::Int(1)], "void");
        assert_eq!(write_byte_operand(&with_dest), Err(HostOpFault::UnexpectedDest));
        let empty = IIRInstr::new(HOST_WRITE_BYTE, None, vec![], "void");
        assert!(write_byte_operand(&empty).is_err());
    }

    #[test]
    fn errors_are_collected_and_static_non_integers_become_traps() {
        let mut module = IIRModule::new("m", "iir");
        module.add_or_replace(IIRFunction::new(
            "f",
            vec![("p".into(), "f64".into())],
            "void",
            vec![
                IIRInstr::new("const", Some("x".into()), vec![Operand::Float(1.5)], "f64"),
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(1)], "i64"),
                IIRInstr::new(HOST_WRITE_BYTE, None, vec![Operand::Var("x".into())], "void"),
                IIRInstr::new(HOST_WRITE_BYTE, None, vec![Operand::Var("p".into())], "void"),
                IIRInstr::new(HOST_WRITE_BYTE, None, vec![Operand::Var("n".into())], "void"),
                read(None, "u8"),
            ],
        ));
        let errors = host_op_errors(&module);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].to_string().contains("BadTypeHint"), "{}", errors[0]);
        trap_static_non_integer_writes(&mut module);
        let ops: Vec<&str> = module.functions[0].instructions.iter().map(|i| i.op.as_str()).collect();
        assert_eq!(ops, ["const", "const", "trap", "trap", "host_write_byte", "host_read_byte"]);
    }
}
