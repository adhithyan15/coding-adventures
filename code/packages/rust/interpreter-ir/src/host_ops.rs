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
//!
//! # What a write may take (`host_write_byte`)
//!
//! `v` must be an integer at run time; anything else traps `Trap.Type`. An
//! engine whose values carry tags (the VM, BEAM) simply tests the value. An
//! engine with typed registers cannot: it would take whatever bits it finds and
//! call them an integer. So for those engines the question is settled before
//! code generation, by an **allow-list** ([`INTEGER_TYPES`]):
//!
//! | Every definition of `v` is | Static engine |
//! |----------------------------|---------------|
//! | an integer type, or a comparison | writes it |
//! | `f32`, `f64`, `str`, `array<…>` | `Trap.Type` |
//! | anything else: `any`, a reference, an unknown hint, a mix | refuses the module |
//!
//! The list names what is *allowed*, not what is forbidden, so a type this
//! module has never heard of is refused rather than written as raw bits.
//!
//! # No mixing with the old I/O builtins
//!
//! The older builtins (`putchar`, `print_i64`, `getchar`, `input_*`, …) use
//! each engine's ambient streams, with their own buffering and, for input,
//! their own reader. A module that used both would interleave two output
//! streams, or split its input between two readers, differently on each
//! engine. Such a module is refused ([`HostOpFault::MixedWithBuiltinIo`]); the
//! builtins are due to be removed.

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
    /// The module also uses an older I/O builtin or op, which does not share
    /// the host byte streams.
    MixedWithBuiltinIo {
        /// The builtin or op name, such as `putchar`.
        builtin: String,
    },
    /// A static engine cannot prove that the written value is an integer.
    UnprovenWrite {
        /// The declared types of the value's definitions, sorted, without
        /// repeats. Empty if the value has no definition.
        types: Vec<String>,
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
            HostOpFault::MixedWithBuiltinIo { builtin } => write!(
                f,
                "MixedWithBuiltinIo: the module also uses {builtin:?}, which does not share the host byte streams"
            ),
            HostOpFault::UnprovenWrite { types } => write!(
                f,
                "UnprovenWrite: the value is not provably an integer (declared types {types:?}); \
                 an engine with typed registers refuses it"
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

/// The older I/O builtins and ops that bypass the host byte streams. Any name
/// starting with `input_` counts too.
const AMBIENT_IO: &[&str] =
    &["putchar", "print_i64", "write_i64", "print_str", "print_string", "print", "getchar", "io_in", "io_out"];

/// The old I/O name `instr` uses, if it uses one: the builtin of a
/// `call_builtin`, or the op itself.
fn ambient_io_name(instr: &IIRInstr) -> Option<&str> {
    let name = match (instr.op.as_str(), instr.srcs.first()) {
        ("call_builtin", Some(Operand::Var(builtin))) => builtin.as_str(),
        (op, _) => op,
    };
    (AMBIENT_IO.contains(&name) || name.starts_with("input_")).then_some(name)
}

/// Every malformed host byte instruction in `module`, in program order, then
/// every old I/O use that the module mixes with them (once per function and
/// name).
pub fn host_op_errors(module: &IIRModule) -> Vec<HostOpError> {
    let mut errors = Vec::new();
    let mut first_host_op = None;
    for func in &module.functions {
        for instr in &func.instructions {
            let (op, fault) = match instr.op.as_str() {
                HOST_READ_BYTE => (HOST_READ_BYTE, read_byte_end_value(instr).err()),
                HOST_WRITE_BYTE => (HOST_WRITE_BYTE, write_byte_operand(instr).err()),
                _ => continue,
            };
            first_host_op.get_or_insert(op);
            if let Some(fault) = fault {
                errors.push(HostOpError { function: func.name.clone(), op, fault });
            }
        }
    }
    let Some(op) = first_host_op else {
        return errors;
    };
    for func in &module.functions {
        let mut seen: Vec<&str> = Vec::new();
        for name in func.instructions.iter().filter_map(ambient_io_name) {
            if !seen.contains(&name) {
                seen.push(name);
                let fault = HostOpFault::MixedWithBuiltinIo { builtin: name.to_string() };
                errors.push(HostOpError { function: func.name.clone(), op, fault });
            }
        }
    }
    errors
}

/// The IIR types a static engine may write as a byte (still range-checked).
pub const INTEGER_TYPES: &[&str] =
    &["bool", "u4", "u8", "u16", "u32", "u64", "i8", "i16", "i32", "i64"];

/// `true` for an IIR type that is certainly not an integer.
fn is_non_integer_type(ty: &str) -> bool {
    matches!(ty, "f32" | "f64" | "str") || ty.starts_with("array<")
}

/// What can be known about a written value without running the program.
#[derive(Debug, PartialEq, Eq)]
enum StaticClass {
    Integer,
    NonInteger,
    /// Neither can be shown; the payload is the declared types seen.
    Unproven(Vec<String>),
}

/// The types `instr` declares for the value it defines.
///
/// A comparison's hint is its *operand* width, while its result is always a
/// truth value. A `call` is only as good as both its hint and the callee's
/// declared return type.
fn defined_types<'a>(module: &'a IIRModule, instr: &'a IIRInstr) -> Vec<&'a str> {
    if instr.op.starts_with("cmp_") {
        return vec!["bool"];
    }
    let mut types = vec![instr.type_hint.as_str()];
    if let ("call", Some(Operand::Var(callee))) = (instr.op.as_str(), instr.srcs.first()) {
        if let Some(callee) = module.functions.iter().find(|f| &f.name == callee) {
            types.push(callee.return_type.as_str());
        }
    }
    types
}

fn classify(module: &IIRModule, func: &IIRFunction, value: &Operand) -> StaticClass {
    let name = match value {
        Operand::Int(_) | Operand::Bool(_) => return StaticClass::Integer,
        Operand::Float(_) | Operand::Str(_) | Operand::Bytes(_) => return StaticClass::NonInteger,
        Operand::Var(name) => name,
    };
    let mut types: Vec<&str> = func
        .params
        .iter()
        .filter(|(p, _)| p == name)
        .map(|(_, t)| t.as_str())
        .collect();
    for instr in func.instructions.iter().filter(|i| i.dest.as_deref() == Some(name)) {
        types.extend(defined_types(module, instr));
    }
    if !types.is_empty() && types.iter().all(|t| INTEGER_TYPES.contains(t)) {
        StaticClass::Integer
    } else if !types.is_empty() && types.iter().all(|t| is_non_integer_type(t)) {
        StaticClass::NonInteger
    } else {
        types.sort_unstable();
        types.dedup();
        StaticClass::Unproven(types.into_iter().map(str::to_string).collect())
    }
}

/// Every well-formed `host_write_byte`, as (function index, instruction index,
/// class).
fn classified_writes(module: &IIRModule) -> Vec<(usize, usize, StaticClass)> {
    let mut writes = Vec::new();
    for (f, func) in module.functions.iter().enumerate() {
        for (i, instr) in func.instructions.iter().enumerate() {
            if instr.op != HOST_WRITE_BYTE {
                continue;
            }
            if let Ok(value) = write_byte_operand(instr) {
                writes.push((f, i, classify(module, func, value)));
            }
        }
    }
    writes
}

/// The writes an engine with typed registers must refuse: those whose value is
/// neither provably an integer nor provably not one.
pub fn unproven_static_writes(module: &IIRModule) -> Vec<HostOpError> {
    classified_writes(module)
        .into_iter()
        .filter_map(|(f, _, class)| match class {
            StaticClass::Unproven(types) => Some(HostOpError {
                function: module.functions[f].name.clone(),
                op: HOST_WRITE_BYTE,
                fault: HostOpFault::UnprovenWrite { types },
            }),
            StaticClass::Integer | StaticClass::NonInteger => None,
        })
        .collect()
}

/// Rewrite every `host_write_byte` of a provably non-integer value into
/// `trap "Trap.Type"`, the meaning A3 gives it.
///
/// An engine with typed registers has no run-time tag to test, so this is how
/// it lowers the case: the shared lowering layer calls it once (after refusing
/// [`unproven_static_writes`]), and the engine only ever sees integer writes.
/// An engine that *does* carry tags traps the same way at run time.
pub fn trap_static_non_integer_writes(module: &mut IIRModule) {
    for (f, i, class) in classified_writes(module) {
        if class == StaticClass::NonInteger {
            module.functions[f].instructions[i] =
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

    fn main_module(body: Vec<IIRInstr>) -> IIRModule {
        let mut module = IIRModule::new("m", "iir");
        module.add_or_replace(IIRFunction::new("main", vec![], "void", body));
        module
    }

    fn write_var(name: &str) -> IIRInstr {
        IIRInstr::new(HOST_WRITE_BYTE, None, vec![Operand::Var(name.into())], "void")
    }

    fn def(name: &str, ty: &str) -> IIRInstr {
        IIRInstr::new("const", Some(name.into()), vec![Operand::Int(1)], ty)
    }

    #[test]
    fn only_integer_types_are_allowed_on_a_static_engine() {
        for ty in INTEGER_TYPES {
            let module = main_module(vec![def("x", ty), write_var("x")]);
            assert_eq!(unproven_static_writes(&module), [], "{ty}");
        }
        for ty in ["any", "ref<any>", "symbol", "", "int", "u128"] {
            let module = main_module(vec![def("x", ty), write_var("x")]);
            assert_eq!(unproven_static_writes(&module).len(), 1, "{ty}");
        }
        // Mixed definitions, and no definition at all.
        let mixed = main_module(vec![def("x", "i64"), def("x", "f64"), write_var("x")]);
        let errors = unproven_static_writes(&mixed);
        assert_eq!(errors[0].fault, HostOpFault::UnprovenWrite { types: vec!["f64".into(), "i64".into()] });
        assert_eq!(unproven_static_writes(&main_module(vec![write_var("ghost")])).len(), 1);
    }

    #[test]
    fn comparisons_are_truth_values_and_calls_must_agree_with_their_callee() {
        let compare = IIRInstr::new("cmp_lt", Some("x".into()), vec![Operand::Int(1), Operand::Int(2)], "f64");
        assert_eq!(unproven_static_writes(&main_module(vec![compare, write_var("x")])), []);
        let call = IIRInstr::new("call", Some("x".into()), vec![Operand::Var("g".into())], "i64");
        let mut module = main_module(vec![call, write_var("x")]);
        module.add_or_replace(IIRFunction::new("g", vec![], "any", vec![]));
        assert_eq!(unproven_static_writes(&module).len(), 1);
    }

    #[test]
    fn old_io_cannot_be_mixed_with_host_ops() {
        let builtin = |name: &str| {
            IIRInstr::new("call_builtin", None, vec![Operand::Var(name.into()), Operand::Int(1)], "void")
        };
        for name in ["putchar", "print_i64", "write_i64", "print_str", "print", "getchar", "input_more", "input_i64", "input_str"] {
            let module = main_module(vec![def("x", "i64"), write_var("x"), builtin(name), builtin(name)]);
            let errors = host_op_errors(&module);
            assert_eq!(errors.len(), 1, "{name}: {errors:?}");
            assert_eq!(errors[0].fault, HostOpFault::MixedWithBuiltinIo { builtin: name.into() });
            // Without a host op the builtin is still fine.
            assert_eq!(host_op_errors(&main_module(vec![builtin(name)])), [], "{name}");
        }
        // The op form, in another function than the host op.
        let mut module = main_module(vec![read(None, "i64")]);
        let print = IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void");
        module.add_or_replace(IIRFunction::new("g", vec![], "void", vec![print]));
        assert_eq!(host_op_errors(&module)[0].function, "g");
    }
}
