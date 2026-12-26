//! `JITCore` — the top-level JIT compilation and dispatch API.
//!
//! `JITCore` monitors a `VMCore` execution, detects hot functions, compiles
//! them through a registered [`Backend`], and registers native handlers with
//! the VM so subsequent calls bypass the interpreter entirely.
//!
//! # Compilation pipeline
//!
//! ```text
//! IIRFunction (with feedback vectors from VMProfiler)
//!         │
//!         ▼ specialise()
//! Vec<CIRInstr>   (typed, with guards)
//!         │
//!         ▼ CIROptimizer::run()
//! Vec<CIRInstr>   (constant-folded, DCE'd)
//!         │
//!         ▼ backend.compile()
//! Vec<u8>          (backend binary)
//!         │
//!         ▼ backend.run()   (registered as JIT handler in VMCore)
//! Value   (return value)
//! ```
//!
//! # Tiered compilation
//!
//! Three tiers control when a function is compiled:
//!
//! | Tier | Default threshold | Meaning |
//! |---|---|---|
//! | `FullyTyped` | 0 | Compile before the first interpreted call |
//! | `PartiallyTyped` | 10 | Compile after 10 interpreted calls |
//! | `Untyped` | 100 | Compile after 100 interpreted calls |
//!
//! A threshold of `0` means "compile before any interpreted call".
//!
//! # Deoptimisation
//!
//! The JIT handler wrapper tracks `exec_count` via an `Arc<AtomicU64>`.
//! When `deopt_count / exec_count > 0.10` the compiled function is invalidated
//! and the function is marked unspecializable — it runs interpreted forever.
//!
//! # The entry function
//!
//! Compiled handlers fire on `call`, and nothing calls the entry. So
//! [`execute_with_jit`](JITCore::execute_with_jit) and
//! [`execute`](JITCore::execute) hand a compiled entry to the backend
//! themselves (#22950).
//!
//! # Limits
//!
//! Compiled code counts no instructions, pushes no frames and knows nothing of
//! the VM's limits. So while the VM has `max_instructions` set, or a depth or
//! heap limit other than the default, nothing runs compiled: cached code is
//! withdrawn and the report says
//! [`RefusalReason::LimitsNotEnforcedByTier`]. This is temporary, until the
//! compiled tier counts fuel itself (LANG109 NJ09/NJ10).
//!
//! The same holds for a VM in `u8_wrap` mode, unless the backend says it
//! honours it ([`Backend::honours_u8_wrap`]).
//!
//! A function with parameters is compiled only for a backend that says it
//! binds them ([`Backend::binds_params`]).
//!
//! # Only where the two tiers agree
//!
//! The interpreter accepts any values as the entry's arguments; compiled code
//! reads them as the signature declares. So the compiled entry runs only when
//! there is one argument per parameter and each is of the declared kind. A
//! function control can run off the end of is not compiled at all. Nor is one
//! whose `ret`s are not all provably of the declared return kind, because
//! compiled code converts the result to it. Nor is one that repeats a label
//! name, which the interpreter and a backend could resolve differently. Nor is
//! one with an operand of a kind the interpreter does not read in that
//! position (a string where it reads a value, a variable where it reads a
//! string name), because CIR spells both as a name.
//!
//! # Did it run?
//!
//! A program cannot tell which tier ran it, by design. The embedder can:
//! [`report`](JITCore::report) counts, per function, compiled and interpreted
//! entries and records why anything was refused (see [`crate::report`]).
//!
//! # Thread safety
//!
//! Not thread-safe.  Each thread should own its own `JITCore` instance.
//!
//! # Example
//!
//! ```
//! use jit_core::core::JITCore;
//! use jit_core::backend::NullBackend;
//! use vm_core::core::VMCore;
//! use interpreter_ir::{IIRModule, IIRFunction, IIRInstr, Operand};
//!
//! let mut vm = VMCore::new();
//! let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
//!
//! let fn_ = IIRFunction::new(
//!     "main", vec![], "u8",
//!     vec![
//!         IIRInstr::new("const", Some("v".into()), vec![Operand::Int(42)], "u8"),
//!         IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "u8"),
//!     ],
//! );
//! let mut module = IIRModule::new("test", "test");
//! module.add_or_replace(fn_);
//!
//! // Note: NullBackend always returns Null, so the compiled result is Null.
//! let _result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
//! ```

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use interpreter_ir::function::{FunctionTypeStatus, IIRFunction};
use vm_core::core::{check_register_limits, check_str_ceiling, VMCore};
use vm_core::dispatch::JitCall;
use vm_core::value::Value;
use vm_core::errors::VMError;

use crate::backend::{Backend, FunctionContext};
use crate::cache::{JITCache, JITCacheEntry};
use crate::cir::CIRInstr;
use crate::errors::{JITError, UnspecializableError};
use crate::operand_kinds::{
    assigns, is_standard_op, operand_count_mismatch, operand_kind_mismatch, value_reads,
};
use crate::optimizer::CIROptimizer;
use crate::report::{FunctionReport, JitReport, RefusalReason, TierLimit, JIT_REPORT_VERSION};
use crate::specialise::{label_operand, rewritten_builtin, specialise};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Deopt rate above which a function is permanently invalidated.
///
/// Mirrors the Python constant `_DEOPT_RATE_LIMIT = 0.1`.
const DEOPT_RATE_LIMIT: f64 = 0.1;

// ---------------------------------------------------------------------------
// The ledger behind the report
// ---------------------------------------------------------------------------

/// What `JITCore` remembers about one function.
///
/// The counters live here rather than in the cache entry because they must
/// survive the entry: an invalidated function still ran compiled, and the
/// report has to say so.
#[derive(Default)]
struct FunctionLedger {
    /// Shared with the registered handler, which counts each compiled run.
    compiled_entries: Arc<AtomicU64>,
    interpreted_entries: u64,
    interpreted_after_compile: u64,
    deopts: u64,
    compile_time_ns: u64,
    refusal: Option<RefusalReason>,
    /// Why compiled code was passed over for the last entry.
    entry_fallback: Option<RefusalReason>,
    /// Why this function is not promoted yet, from its tier.
    calls_needed: Option<u32>,
    /// The function the cached code was compiled from.
    source: Option<IIRFunction>,
    /// The tier's own limit that stopped a compiled run; shared with the
    /// registered handler.
    limit_hit: Arc<Mutex<Option<TierLimit>>>,
}

/// Would `a` and `b` compile to the same code?
///
/// Compares what the compiler reads as written: the signature and each
/// instruction's op, destination, operands and type hint. Profiling fields
/// (`observed_type`, call counts) change as a program runs and are not part
/// of the source.
fn same_source(a: &IIRFunction, b: &IIRFunction) -> bool {
    // `NaN != NaN`, but the same literal is the same source.
    let same_operand = |x: &Operand, y: &Operand| match (x, y) {
        (Operand::Float(x), Operand::Float(y)) => x.to_bits() == y.to_bits(),
        _ => x == y,
    };
    a.params == b.params
        && a.return_type == b.return_type
        && a.instructions.len() == b.instructions.len()
        && a.instructions.iter().zip(&b.instructions).all(|(x, y)| {
            x.op == y.op
                && x.dest == y.dest
                && x.type_hint == y.type_hint
                && x.srcs.len() == y.srcs.len()
                && x.srcs.iter().zip(&y.srcs).all(|(x, y)| same_operand(x, y))
        })
}

/// The resource limits of a `VMCore`, to tell whether an embedder set any.
#[derive(Clone, Copy, PartialEq)]
struct VmLimits {
    max_instructions: Option<u64>,
    max_frames: usize,
    max_register_slots: usize,
    max_memory_entries: usize,
    max_gc_heap_bytes: usize,
}

impl VmLimits {
    fn of(vm: &VMCore) -> Self {
        VmLimits {
            max_instructions: vm.max_instructions,
            max_frames: vm.max_frames,
            max_register_slots: vm.max_register_slots,
            max_memory_entries: vm.max_memory_entries,
            max_gc_heap_bytes: vm.max_gc_heap_bytes,
        }
    }

    /// The limits in force at a `call`.  Only whether an instruction limit is
    /// set reaches a handler, which is all that matters here: a new VM has
    /// none.
    fn of_call(call: &JitCall<'_>) -> Self {
        VmLimits {
            max_instructions: call.bounded_instructions.then_some(0),
            max_frames: call.max_frames,
            max_register_slots: call.max_register_slots,
            max_memory_entries: call.max_memory_entries,
            max_gc_heap_bytes: call.max_gc_heap_bytes,
        }
    }
}

/// The carrier of a runtime value, as far as the two tiers can tell apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Int,
    Bool,
    Float,
}

/// The kind a declared type calls for.
///
/// ```text
/// u4 u8 u16 u32 u64 i8 i16 i32 i64  →  Int
/// bool                              →  Bool
/// f32 f64                           →  Float
/// anything else                     →  none (nothing can be shown to match)
/// ```
fn declared_kind(ty: &str) -> Option<Kind> {
    match ty {
        "u4" | "u8" | "u16" | "u32" | "u64" | "i8" | "i16" | "i32" | "i64" => Some(Kind::Int),
        "bool" => Some(Kind::Bool),
        "f32" | "f64" => Some(Kind::Float),
        _ => None,
    }
}

/// Is each argument of the kind its parameter declares, one for one?
fn arguments_match(params: &[(String, String)], args: &[Value]) -> bool {
    params.len() == args.len()
        && params.iter().zip(args).all(|((_, ty), arg)| {
            let given = match arg {
                Value::Int(_) => Kind::Int,
                Value::Bool(_) => Kind::Bool,
                Value::Float(_) => Kind::Float,
                _ => return false,
            };
            declared_kind(ty) == Some(given)
        })
}

/// What is known about a variable: nothing yet, one kind, or no single kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Known {
    Nothing,
    One(Kind),
    Unknown,
}

impl Known {
    fn join(self, other: Known) -> Known {
        match (self, other) {
            (Known::Nothing, x) | (x, Known::Nothing) => x,
            (x, y) if x == y => x,
            _ => Known::Unknown,
        }
    }
}

/// What the interpreter would store in `i.dest`, given what is known so far.
/// An op not listed here is `Unknown`, so the function stays interpreted.
fn result_kind(i: &IIRInstr, vars: &HashMap<&str, Known>) -> Known {
    let operand = |n: usize| match i.srcs.get(n) {
        Some(Operand::Int(_)) => Known::One(Kind::Int),
        Some(Operand::Bool(_)) => Known::One(Kind::Bool),
        Some(Operand::Float(_)) => Known::One(Kind::Float),
        Some(Operand::Var(v)) => vars.get(v.as_str()).copied().unwrap_or(Known::Nothing),
        _ => Known::Unknown,
    };
    match i.op.as_str() {
        "const" | "mov" => operand(0),
        "cmp_eq" | "cmp_ne" | "cmp_lt" | "cmp_le" | "cmp_gt" | "cmp_ge" => Known::One(Kind::Bool),
        // Float if typed so or if either side is; otherwise integer.
        "add" | "sub" | "mul" | "div" | "neg" => {
            let sides = if i.op == "neg" { 1 } else { 2 };
            let sides: Vec<Known> = (0..sides).map(operand).collect();
            if matches!(i.type_hint.as_str(), "f32" | "f64")
                || sides.contains(&Known::One(Kind::Float))
            {
                Known::One(Kind::Float)
            } else if sides.contains(&Known::Unknown) {
                Known::Unknown
            } else if sides.contains(&Known::Nothing) {
                Known::Nothing
            } else {
                Known::One(Kind::Int)
            }
        }
        "mod" | "and" | "or" | "xor" | "not" | "shl" | "shr" | "i64_div_floor"
        | "i64_mod_floor" | "i64_add_ovf" | "i64_sub_ovf" | "i64_mul_ovf" | "i64_neg_ovf" => {
            Known::One(Kind::Int)
        }
        "real_to_int_trunc" | "real_to_int_floor" => Known::One(Kind::Int),
        "int_to_real" | "f64_add" | "f64_sub" | "f64_mul" | "f64_div" | "f64_neg"
        | "f64_sqrt" | "f64_sin" | "f64_cos" | "f64_ln" | "f64_exp" | "f64_atan" | "f64_tan"
        | "f64_pow" => Known::One(Kind::Float),
        "cast" => match i.srcs.get(1).and_then(Operand::as_var).unwrap_or(&i.type_hint) {
            "u8" | "u16" | "u32" | "u64" | "i64" => Known::One(Kind::Int),
            "bool" => Known::One(Kind::Bool),
            "str" => Known::Unknown,
            _ => operand(0),
        },
        _ => Known::Unknown,
    }
}

/// Does every `ret` provably return what `f` declares, and will the compiled
/// `ret`s in `cir` hand it back as that?
///
/// The first half is a flow-insensitive fixpoint: a variable has a kind only
/// if every instruction that writes it (and its declared type, for a
/// parameter) gives the same one. The second is needed because the compiled
/// carrier comes from the `ret` mnemonic (`ret_bool` yields a `Bool`), which
/// comes from the instruction's hint rather than the signature.
fn returns_declared_kind(f: &IIRFunction, cir: &[CIRInstr]) -> bool {
    let declared = declared_kind(&f.return_type);
    let mut vars: HashMap<&str, Known> = f
        .params
        .iter()
        .map(|(name, ty)| (name.as_str(), declared_kind(ty).map_or(Known::Unknown, Known::One)))
        .collect();
    // Each variable can only climb Nothing → One → Unknown, so this ends.
    let mut changed = true;
    while changed {
        changed = false;
        for i in &f.instructions {
            let Some(dest) = &i.dest else { continue };
            let new = result_kind(i, &vars);
            let old = vars.get(dest.as_str()).copied().unwrap_or(Known::Nothing);
            if old.join(new) != old {
                vars.insert(dest, old.join(new));
                changed = true;
            }
        }
    }
    let operands_match = f
        .instructions
        .iter()
        .filter(|i| i.op == "ret" && !i.srcs.is_empty())
        .all(|i| {
            // `ret` reads its operand the way `mov` does.
            let mut read = i.clone();
            read.op = "mov".into();
            matches!(result_kind(&read, &vars), Known::One(k) if declared == Some(k))
        });
    let carriers_match = cir.iter().all(|i| {
        let carrier = match i.op.as_str() {
            // `ret x` hinted `void` lowers to a `ret_void` that drops `x`,
            // which the interpreter returns.
            "ret_void" => return i.srcs.is_empty(),
            "ret_bool" => Kind::Bool,
            "ret_f32" | "ret_f64" => Kind::Float,
            op if op.starts_with("ret_") => Kind::Int,
            _ => return true,
        };
        declared == Some(carrier)
    });
    operands_match && carriers_match
}

/// The first label name `f` defines twice, if any.
///
/// ```text
///   jmp L ; label L ; ret 1 ; label L ; ret 2
///           ^ interpreter            ^ a last-one-wins label map
/// ```
///
/// Such a function means one thing to the interpreter (`label_index` takes the
/// first) and may mean another to a backend, so it is not compiled at all,
/// whether or not a branch names the label.
fn duplicate_label(f: &IIRFunction) -> Option<&str> {
    let mut seen = HashSet::new();
    f.instructions
        .iter()
        .filter(|i| i.op == "label")
        .filter_map(|i| i.srcs.first().and_then(Operand::as_var))
        .find(|name| !seen.insert(*name))
}

/// The op of a `label` or branch whose label operand is not a `Var`, if any.
///
/// The interpreter reads a label name only from an `Operand::Var`
/// (`label_index`, and the `jmp` handlers):
///
/// ```text
///   label Str("L")        →  a no-op that defines nothing
///   jmp Str("L")          →  the error "jmp missing label"
///   jmp_if_* c, Str("L")  →  the same error, taken or not
/// ```
///
/// The lift to CIR turns a `Str` into a `Var`, so a backend would read each of
/// these as a real name. Reachability does not matter: such a function is
/// malformed and is not compiled.
fn malformed_label(f: &IIRFunction) -> Option<&str> {
    f.instructions
        .iter()
        .find(|i| {
            label_operand(&i.op)
                .and_then(|at| i.srcs.get(at))
                .is_some_and(|operand| operand.as_var().is_none())
        })
        .map(|i| i.op.as_str())
}

/// Can some path from the entry of `f` run past its last instruction?
///
/// The interpreter returns no value there, which compiled code cannot express.
/// Looking only at the last instruction is not enough: an `if` whose two arms
/// both return leaves a label at the end that nothing reaches, and statements
/// after a `return` are dead code. So follow control from instruction 0:
///
/// ```text
///   ret, ret_void, trap        →  stop
///   jmp L                      →  L
///   jmp_if_true/false c, L     →  L  and  the next instruction
///   anything else              →  the next instruction
///
///   0  jmp_if_false c, L0          reached
///   1  ret a                       reached     stop
///   2  jmp L1                      dead
///   3  label L0                    reached
///   4  ret b                       reached     stop
///   5  label L1                    dead        -> cannot fall off
/// ```
///
/// Both ways of every branch are followed, whatever its condition, and a jump
/// to a label that does not exist counts as falling off.
fn may_fall_off_end(f: &IIRFunction) -> bool {
    let labels = label_positions(f);
    let mut seen = vec![false; f.instructions.len()];
    let mut todo = vec![0];
    while let Some(ip) = todo.pop() {
        if ip >= f.instructions.len() {
            return true;
        }
        if std::mem::replace(&mut seen[ip], true) {
            continue;
        }
        match successors(f, &labels, ip) {
            Some(next) => todo.extend(next.into_iter().flatten()),
            None => return true,
        }
    }
    false
}

/// Where each label of `f` is. The first of a name wins, as in the
/// interpreter's `label_index`.
fn label_positions(f: &IIRFunction) -> HashMap<&str, usize> {
    let mut labels = HashMap::new();
    for (ip, i) in f.instructions.iter().enumerate() {
        if let ("label", Some(name)) = (i.op.as_str(), i.srcs.first().and_then(Operand::as_var)) {
            labels.entry(name).or_insert(ip);
        }
    }
    labels
}

/// Where control can go after instruction `ip`, both ways of a branch whatever
/// its condition. `None` for a jump to a label that does not exist.
fn successors(
    f: &IIRFunction,
    labels: &HashMap<&str, usize>,
    ip: usize,
) -> Option<[Option<usize>; 2]> {
    let i = &f.instructions[ip];
    let target = |n: usize| {
        i.srcs.get(n).and_then(Operand::as_var).and_then(|l| labels.get(l)).copied()
    };
    Some(match i.op.as_str() {
        "ret" | "ret_void" | "trap" => [None, None],
        "jmp" => [Some(target(0)?), None],
        "jmp_if_true" | "jmp_if_false" => [Some(target(1)?), Some(ip + 1)],
        _ => [Some(ip + 1), None],
    })
}

/// The most work [`may_read_undefined`] does past the straight-line prefix, in
/// variables times instructions.
const MAX_READ_CHECK_WORK: usize = 1 << 26;

/// A variable `f` may read before writing it, if any.
///
/// The interpreter fails such a read (`UndefinedVariable`); compiled code has
/// no such state and would read a fresh register, or drop the read with the
/// dead instruction around it. Two checks:
///
/// 1. a read of a name that is no parameter and that no instruction assigns,
///    anywhere, reachable or not;
/// 2. for each other name read, a walk from the entry that stops at every
///    assignment of it: a read the walk still reaches has a path to it on
///    which the name was never written. A name assigned before the first
///    label, branch or return is written on every path, and is not walked.
///
/// ```text
///   0  jmp_if_false c, L          walk for `x`:  0 -> 1 (assigns: stop)
///   1  const x <- 1                              0 -> 2 -> 3 reads x
///   2  label L
///   3  ret x                      -> `x` may be undefined
/// ```
///
/// Both ways of every branch are walked whatever its condition, so this can
/// refuse a function that would never fail; it cannot pass one that would.
///
/// `Err(())` when there is too much to check.
fn may_read_undefined(f: &IIRFunction) -> Result<Option<&str>, ()> {
    let params: HashSet<&str> = f.params.iter().map(|(name, _)| name.as_str()).collect();
    let assigned: HashSet<&str> = f.instructions.iter().filter_map(assigns).collect();
    // Every path runs the straight-line prefix first, in order.
    let mut written = params.clone();
    for i in &f.instructions {
        if matches!(
            i.op.as_str(),
            "label" | "jmp" | "jmp_if_true" | "jmp_if_false" | "ret" | "ret_void" | "trap"
        ) {
            break;
        }
        if let Some(name) = value_reads(i).find(|&name| !written.contains(name)) {
            return Ok(Some(name));
        }
        written.extend(assigns(i));
    }
    let mut names = Vec::new();
    let mut seen_names = HashSet::new();
    for name in f.instructions.iter().flat_map(value_reads) {
        if params.contains(name) || !seen_names.insert(name) {
            continue;
        }
        if !assigned.contains(name) {
            return Ok(Some(name));
        }
        if !written.contains(name) {
            names.push(name);
        }
    }
    if names.len().saturating_mul(f.instructions.len()) > MAX_READ_CHECK_WORK {
        return Err(());
    }
    let labels = label_positions(f);
    Ok(names.into_iter().find(|&name| {
        let mut seen = vec![false; f.instructions.len()];
        let mut todo = vec![0];
        while let Some(ip) = todo.pop() {
            if ip >= f.instructions.len() || std::mem::replace(&mut seen[ip], true) {
                continue;
            }
            // The read comes first: `add i <- i, 1` needs an `i` already.
            if value_reads(&f.instructions[ip]).any(|read| read == name) {
                return true;
            }
            if assigns(&f.instructions[ip]) != Some(name) {
                // A jump to nowhere fails the run: nothing follows it.
                todo.extend(successors(f, &labels, ip).into_iter().flatten().flatten());
            }
        }
        false
    }))
}

/// The first op of `f` that `vm` has its own handler for, if any.
fn language_opcode<'a>(vm: &VMCore, f: &'a IIRFunction) -> Option<&'a str> {
    f.instructions.iter().map(|i| i.op.as_str()).find(|op| vm.has_opcode_handler(op))
}

/// The first instruction of `f`, reachable or not, without the operands the
/// interpreter needs, or with more than it reads.
fn count_refusal(f: &IIRFunction) -> Option<RefusalReason> {
    f.instructions.iter().find_map(|i| {
        operand_count_mismatch(i).map(|(expected, got)| RefusalReason::OperandCountMismatch {
            op: i.op.clone(),
            expected,
            got,
        })
    })
}

/// Why `f`, as written, cannot be compiled to agree with the interpreter,
/// for the reasons that are about single instructions and their operands.
fn instruction_refusal(
    vm: &VMCore,
    f: &IIRFunction,
    min_observations: u32,
) -> Option<RefusalReason> {
    if let Some(op) = language_opcode(vm, f) {
        return Some(RefusalReason::LanguageOpcode { op: op.to_string() });
    }
    // Every instruction is checked, reachable or not.
    for i in &f.instructions {
        let op = || i.op.clone();
        if !is_standard_op(&i.op) {
            return Some(RefusalReason::UnsupportedOp { op: op() });
        }
        // CIR has one spelling for a register and a name, so an operand of the
        // wrong kind can mean something else compiled (see `operand_kinds`).
        if let Some(index) = operand_kind_mismatch(i) {
            return Some(RefusalReason::OperandKindMismatch { op: op(), index });
        }
        if let Some(name) = rewritten_builtin(i, min_observations) {
            return Some(RefusalReason::BuiltinLoweringMismatch { name: name.to_string() });
        }
    }
    match may_read_undefined(f) {
        Ok(name) => name.map(|name| RefusalReason::MayReadUndefined { name: name.to_string() }),
        Err(()) => Some(RefusalReason::RegisterLimit),
    }
}

/// Keep the tier limit the last run stopped at, if it stopped at one.
fn record_limit(backend: &dyn Backend, slot: &Mutex<Option<TierLimit>>) {
    if let Some(limit) = backend.take_limit_hit() {
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(limit);
    }
}

// ---------------------------------------------------------------------------
// JITCore
// ---------------------------------------------------------------------------

/// Generic JIT compilation engine.
///
/// # Parameters (at construction)
///
/// - `backend` — compilation and execution target.
/// - `threshold_fully_typed` — call count to compile `FullyTyped` functions.
///   `0` = before the first call.
/// - `threshold_partial` — call count to compile `PartiallyTyped` functions.
/// - `threshold_untyped` — call count to compile `Untyped` functions.
/// - `min_observations` — minimum profiler observation count before an
///   observed type is trusted for specialisation.
pub struct JITCore {
    backend: Arc<dyn Backend>,
    optimizer: CIROptimizer,
    cache: JITCache,
    unspecializable: HashSet<String>,
    min_observations: u32,
    thresholds: HashMap<FunctionTypeStatus, u32>,
    /// Functions auto-invalidated due to excessive deopt rate.
    ///
    /// Each entry is the function name that was permanently invalidated.
    /// Drain this buffer with [`take_deopt_events`](JITCore::take_deopt_events)
    /// so callers can react to silent deoptimisations — for example by
    /// logging, emitting metrics, or alerting the user.
    deopt_events: Vec<String>,
    /// Per-function diagnostics, read through [`report`](JITCore::report).
    ledger: BTreeMap<String, FunctionLedger>,
    /// A new VM's limits: what "no limit set" looks like.
    default_limits: VmLimits,
}

impl JITCore {
    /// Construct a `JITCore` with default thresholds (0 / 10 / 100).
    ///
    /// The `vm` parameter is accepted but not stored — it is only used if
    /// you call [`execute_with_jit`](JITCore::execute_with_jit), which
    /// mutates the VM's JIT handler table at runtime.
    ///
    /// # Panics
    ///
    /// Does not panic.
    pub fn new(_vm: &mut VMCore, backend: Box<dyn Backend>) -> Self {
        JITCore::with_config(backend, 0, 10, 100, 5)
    }

    /// Construct a `JITCore` with explicit compilation thresholds.
    ///
    /// # Parameters
    ///
    /// - `backend` — implementation of [`Backend`].
    /// - `threshold_fully_typed` — minimum call count before compiling a
    ///   `FullyTyped` function.  `0` = compile before any interpreted call.
    /// - `threshold_partial` — minimum call count before compiling a
    ///   `PartiallyTyped` function.
    /// - `threshold_untyped` — minimum call count before compiling an
    ///   `Untyped` function.
    /// - `min_observations` — minimum profiler observations before trusting
    ///   an observed type for specialisation.
    pub fn with_config(
        backend: Box<dyn Backend>,
        threshold_fully_typed: u32,
        threshold_partial: u32,
        threshold_untyped: u32,
        min_observations: u32,
    ) -> Self {
        let mut thresholds = HashMap::new();
        thresholds.insert(FunctionTypeStatus::FullyTyped, threshold_fully_typed);
        thresholds.insert(FunctionTypeStatus::PartiallyTyped, threshold_partial);
        thresholds.insert(FunctionTypeStatus::Untyped, threshold_untyped);
        JITCore {
            backend: Arc::from(backend),
            optimizer: CIROptimizer::new(),
            cache: JITCache::new(),
            unspecializable: HashSet::new(),
            min_observations,
            thresholds,
            deopt_events: Vec::new(),
            ledger: BTreeMap::new(),
            default_limits: VmLimits::of(&VMCore::new()),
        }
    }

    // ------------------------------------------------------------------
    // Public API
    // ------------------------------------------------------------------

    /// Run `module` under the interpreter with JIT compilation enabled.
    ///
    /// # Three-phase execution
    ///
    /// **Phase 1 — Eager compilation** of all `FullyTyped` functions (before the
    /// first interpreted call).
    ///
    /// **Phase 2 — Execution** of `fn_name`.  If `fn_name` itself was compiled,
    /// its compiled code runs.  Otherwise the interpreter runs it, and every
    /// function it `call`s that was compiled fires its JIT handler.
    ///
    /// A module the interpreter would refuse to load is refused either way.
    ///
    /// **Phase 3 — Hot-function promotion** after Phase 2: any function whose
    /// call count crossed its tier threshold during Phase 2 is compiled now.
    ///
    /// # Returns
    ///
    /// `Ok(Some(Value))` — the return value of `fn_name`, or
    /// `Ok(None)` for void functions.  Errors from the interpreter are
    /// propagated directly.
    pub fn execute_with_jit(
        &mut self,
        vm: &mut VMCore,
        module: &mut IIRModule,
        fn_name: &str,
        args: &[Value],
    ) -> Result<Option<Value>, VMError> {
        self.backend.begin_run();
        // Code compiled from a different function of the same name, or from
        // before a limit was set, must not answer for this run.
        self.observe(vm, module);

        // Phase 1 — compile all FullyTyped functions eagerly.
        let fully_typed_names: Vec<String> = module
            .functions
            .iter()
            .filter(|f| {
                f.type_status == FunctionTypeStatus::FullyTyped
                    && !self.cache.contains(&f.name)
                    && !self.unspecializable.contains(&f.name)
            })
            .map(|f| f.name.clone())
            .collect();

        for name in fully_typed_names {
            if let Some(fn_) = module.get_function(&name) {
                let fn_ = fn_.clone();
                self.compile_fn(vm, &fn_);
            }
        }

        // Phase 2 — execution: compiled if the entry compiled.
        let result = if self.entry_is_compiled(module, fn_name, args) {
            self.run_compiled_entry(vm, module, fn_name, args)?
        } else {
            self.run_interpreted(vm, module, fn_name, args)?
        };

        // Phase 3 — promote functions that turned hot during Phase 2.
        self.promote_hot_functions(vm, module);

        Ok(result)
    }

    /// Manually compile `fn_name` in the given `module`.
    ///
    /// # Returns
    ///
    /// - `Ok(true)` — compiled successfully.
    /// - `Ok(false)` — function not found, or the backend returned `None`.
    ///
    /// # Errors
    ///
    /// [`JITError::Unspecializable`] — if the function has been permanently
    /// invalidated (deopt rate exceeded 10 %).
    pub fn compile(
        &mut self,
        vm: &mut VMCore,
        module: &IIRModule,
        fn_name: &str,
    ) -> Result<bool, JITError> {
        if self.unspecializable.contains(fn_name) {
            return Err(UnspecializableError::new(fn_name).into());
        }
        let fn_ = match module.get_function(fn_name) {
            Some(f) => f.clone(),
            None => return Ok(false),
        };
        Ok(self.compile_fn(vm, &fn_))
    }

    /// Execute `fn_name` using the compiled binary or the interpreter.
    ///
    /// If the function is compiled, the backend runs it directly.
    /// If not, the interpreter runs it and hot functions are promoted.
    pub fn execute(
        &mut self,
        vm: &mut VMCore,
        module: &mut IIRModule,
        fn_name: &str,
        args: &[Value],
    ) -> Result<Option<Value>, VMError> {
        self.backend.begin_run();
        self.observe(vm, module);
        if self.entry_is_compiled(module, fn_name, args) {
            return self.run_compiled_entry(vm, module, fn_name, args);
        }

        let result = self.run_interpreted(vm, module, fn_name, args)?;
        self.promote_hot_functions(vm, module);
        Ok(result)
    }

    /// What ran compiled, what did not, and why.
    ///
    /// Engine-private diagnostics (see [`crate::report`]): nothing a running
    /// program can observe.
    pub fn report(&self) -> JitReport {
        let functions = self
            .ledger
            .iter()
            .map(|(name, l)| {
                let compiled = self.cache.contains(name);
                let invalidated = self.unspecializable.contains(name);
                let refusal = if compiled {
                    None
                } else if invalidated {
                    Some(RefusalReason::Invalidated)
                } else {
                    Some(l.refusal.clone().unwrap_or(RefusalReason::NotPromoted {
                        calls_needed: l.calls_needed,
                    }))
                };
                let report = FunctionReport {
                    function: name.clone(),
                    compiled,
                    compiled_entries: l.compiled_entries.load(Ordering::Relaxed),
                    interpreted_entries: l.interpreted_entries,
                    interpreted_after_compile: l.interpreted_after_compile,
                    deopts: l.deopts,
                    invalidated,
                    compile_time_ns: l.compile_time_ns,
                    refusal,
                    entry_fallback: l.entry_fallback.clone(),
                    limit_hit: *l.limit_hit.lock().unwrap_or_else(|e| e.into_inner()),
                };
                (name.clone(), report)
            })
            .collect();
        JitReport { version: JIT_REPORT_VERSION, functions }
    }

    /// Return `true` if `fn_name` has a cached native binary.
    pub fn is_compiled(&self, fn_name: &str) -> bool {
        self.cache.contains(fn_name)
    }

    /// Return per-function JIT cache statistics.
    ///
    /// Keys in the outer map are function names.  Each inner map has the
    /// keys: `fn_name`, `backend`, `param_count`, `ir_size`, `binary_size`,
    /// `compilation_time_ns`, `exec_count`, `deopt_count`, `deopt_rate`.
    pub fn cache_stats(&self) -> HashMap<String, HashMap<String, String>> {
        self.cache.stats()
    }

    /// Drain and return all deoptimisation events that occurred since the last
    /// call to this method.
    ///
    /// When [`execute`](JITCore::execute) or [`record_deopt`](JITCore::record_deopt)
    /// determines that a function's deopt rate exceeds the 10 % limit, the
    /// function is silently invalidated.  The event is queued here so callers
    /// can react — for example by emitting a log line, incrementing a metrics
    /// counter, or alerting the user.
    ///
    /// Each entry is the **function name** that was permanently invalidated.
    ///
    /// # Example
    ///
    /// ```ignore
    /// // After calling execute() many times:
    /// for name in jit.take_deopt_events() {
    ///     eprintln!("JIT: '{name}' permanently deoptimised — running interpreted");
    /// }
    /// ```
    pub fn take_deopt_events(&mut self) -> Vec<String> {
        std::mem::take(&mut self.deopt_events)
    }

    /// Return the post-optimisation CIR for `fn_name` as a human-readable string.
    ///
    /// Returns an empty string if the function has not been compiled.
    pub fn dump_ir(&self, fn_name: &str) -> String {
        match self.cache.get(fn_name) {
            None => String::new(),
            Some(entry) => entry.ir.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("\n"),
        }
    }

    /// Remove the compiled version of `fn_name` and mark it as unspecializable.
    ///
    /// After this call:
    /// - `is_compiled(fn_name)` returns `false`.
    /// - The JIT will never attempt to re-compile `fn_name`.
    /// - The VM's JIT handler for `fn_name` is removed; interpreted execution
    ///   resumes.
    pub fn invalidate(&mut self, vm: &mut VMCore, fn_name: &str) {
        self.cache.invalidate(fn_name);
        self.unspecializable.insert(fn_name.to_string());
        vm.unregister_jit_handler(fn_name);
        if let Some(ledger) = self.ledger.get_mut(fn_name) {
            ledger.entry_fallback = None;
        }
    }

    /// Increment the deoptimisation counter for `fn_name`.
    ///
    /// Called by the deopt stub when a compiled function falls back to the
    /// interpreter.  If the deopt rate exceeds the limit, the function is
    /// invalidated.
    pub fn record_deopt(&mut self, vm: &mut VMCore, fn_name: &str) {
        if let Some(entry) = self.cache.get(fn_name) {
            entry.inc_deopt();
            self.ledger.entry(fn_name.to_string()).or_default().deopts += 1;
            if entry.exec_count() > 0 && entry.deopt_rate() > DEOPT_RATE_LIMIT {
                let name = entry.fn_name.clone();
                let _ = entry; // release borrow
                // SECURITY (LOW — silent deopt): queue the event before invalidating
                // so callers can observe it via take_deopt_events().
                self.deopt_events.push(name.clone());
                self.invalidate(vm, &name);
            }
        }
    }

    // ------------------------------------------------------------------
    // Internal helpers
    // ------------------------------------------------------------------

    /// Make the ledger cover every function of `module`, and drop cached code
    /// whose function has since changed.
    ///
    /// The cache is keyed by name alone. That was harmless while the entry was
    /// always interpreted; now that a cached entry runs, a second module with
    /// its own `main` must get its own code. Dropping the entry is not a
    /// deoptimisation: the new function may be compiled again at once.
    fn observe(&mut self, vm: &mut VMCore, module: &IIRModule) {
        for f in &module.functions {
            let threshold = self.thresholds.get(&f.type_status).copied();
            let ledger = self.ledger.entry(f.name.clone()).or_default();
            ledger.calls_needed = threshold.filter(|&t| t > 0);
            let stale = self.cache.contains(&f.name)
                && ledger.source.as_ref().is_some_and(|old| !same_source(old, f));
            if stale {
                ledger.source = None;
                ledger.refusal = None;
                ledger.entry_fallback = None;
                self.cache.invalidate(&f.name);
                vm.unregister_jit_handler(&f.name);
            }
        }
        // A handler registered since (or a different VM) may override an op of
        // code already compiled, of any module.
        for (name, ledger) in &mut self.ledger {
            let overridden = ledger.source.as_ref().and_then(|f| language_opcode(vm, f));
            if let Some(op) = overridden.map(str::to_string) {
                ledger.source = None;
                ledger.entry_fallback = None;
                ledger.refusal = Some(RefusalReason::LanguageOpcode { op });
                self.cache.invalidate(name);
                vm.unregister_jit_handler(name);
            }
        }
        let blocked = self.blocked(vm);
        for (name, ledger) in &mut self.ledger {
            if let Some(reason) = &blocked {
                // All of them, not only this module's: a handler registered
                // for any name would run here too.
                if self.cache.contains(name) {
                    ledger.source = None;
                    ledger.entry_fallback = None;
                    self.cache.invalidate(name);
                    vm.unregister_jit_handler(name);
                }
                ledger.refusal = Some(reason.clone());
            } else if matches!(
                ledger.refusal,
                Some(
                    RefusalReason::LimitsNotEnforcedByTier
                        | RefusalReason::VmModeNotSupportedByTier
                )
            ) {
                // The limit or mode is gone: no longer the reason.
                ledger.refusal = None;
            }
        }
        // `register_opcode` removes every handler, and a VM this engine did not
        // compile on has none. What is still cached is still right: put it back.
        let missing: Vec<String> = self
            .ledger
            .keys()
            .filter(|name| self.cache.contains(name) && !vm.is_jit_compiled(name))
            .cloned()
            .collect();
        for name in missing {
            self.register_handler(vm, &name);
        }
    }

    /// Register the compiled code of `fn_name` as its JIT handler on `vm`.
    ///
    /// The handler outlives this run, and `vm` may next be driven directly
    /// (`VMCore::execute`), where nothing calls [`observe`](Self::observe). So
    /// it checks for itself, on every call, that the compiled code may stand in
    /// for the interpreter, and declines if not:
    ///
    /// ```text
    ///   the callee is the function this was compiled from
    ///   one argument per parameter, each of the declared kind
    ///   no VM limit or mode that compiled code ignores
    ///   not both `ret` and `ret_void` when the call has a destination
    /// ```
    ///
    /// It also FAILS CLOSED: right after the run it drains the backend's error
    /// slot (`Backend::take_error`) and returns that failure as `Err`.
    /// vm-core's `call` propagates it with `?`, so an interpreted caller of a
    /// trapping compiled function stops at the call — exactly as if the callee
    /// had been interpreted.  (Returning the run's placeholder `Value::Null`
    /// here instead is the fail-open bug the LANG83 PR1b security review
    /// found.)
    fn register_handler(&mut self, vm: &mut VMCore, fn_name: &str) {
        let Some(entry) = self.cache.get(fn_name) else { return };
        let binary = entry.binary.clone();
        let exec_arc = entry.exec_count_arc();
        let ledger = self.ledger.entry(fn_name.to_string()).or_default();
        let Some(source) = ledger.source.clone() else { return };
        let compiled_entries = Arc::clone(&ledger.compiled_entries);
        let limit_hit = Arc::clone(&ledger.limit_hit);
        let backend = Arc::clone(&self.backend);
        let default_limits = self.default_limits;
        // One writes the destination and the other does not, and a compiled
        // run does not say which it took. (With `ret_void` alone, vm-core
        // writes nothing.)
        let returns = |op| source.instructions.iter().any(|i| i.op == op);
        let mixed_returns = returns("ret") && returns("ret_void");

        vm.register_jit_handler(fn_name, move |call: &JitCall<'_>| {
            if !same_source(&source, call.callee)
                || !arguments_match(&source.params, call.args)
                || VmLimits::of_call(call) != default_limits
                || (call.u8_wrap && !backend.honours_u8_wrap())
                || (call.has_dest && mixed_returns)
            {
                return Ok(None);
            }
            let result = backend.run(&binary, call.args);
            exec_arc.fetch_add(1, Ordering::Relaxed);
            compiled_entries.fetch_add(1, Ordering::Relaxed);
            record_limit(&*backend, &limit_hit);
            match backend.take_error() {
                Some(err) => Err(err),
                None => Ok(Some(result)),
            }
        });
    }

    /// Why nothing may run compiled on `vm` as it is now, if anything.
    fn blocked(&self, vm: &VMCore) -> Option<RefusalReason> {
        if VmLimits::of(vm) != self.default_limits {
            Some(RefusalReason::LimitsNotEnforcedByTier)
        } else if vm.u8_wrap && !self.backend.honours_u8_wrap() {
            Some(RefusalReason::VmModeNotSupportedByTier)
        } else {
            None
        }
    }

    /// Should this entry run on the backend? Records why not, when there is
    /// compiled code that these arguments cannot go to.
    ///
    /// Code cached from another module does not answer for one that does not
    /// define `fn_name`: the interpreter fails such a call. (Where the module
    /// does define it, [`observe`](Self::observe) has already dropped code
    /// compiled from a different function.)
    fn entry_is_compiled(&mut self, module: &IIRModule, fn_name: &str, args: &[Value]) -> bool {
        if module.get_function(fn_name).is_none() || !self.cache.contains(fn_name) {
            return false;
        }
        let ledger = self.ledger.entry(fn_name.to_string()).or_default();
        let matches = ledger
            .source
            .as_ref()
            .is_some_and(|f| arguments_match(&f.params, args));
        ledger.entry_fallback = (!matches).then_some(RefusalReason::EntryArgumentsMismatch);
        matches
    }

    /// Run a compiled entry function on the backend.
    fn run_compiled_entry(
        &mut self,
        vm: &mut VMCore,
        module: &IIRModule,
        fn_name: &str,
        args: &[Value],
    ) -> Result<Option<Value>, VMError> {
        // The interpreter's load-time checks, before any output or side
        // effect: a module it refuses must not run here either.
        check_register_limits(module)?;
        check_str_ceiling(module)?;

        let entry = self.cache.get(fn_name).expect("caller checked the cache");
        let binary = entry.binary.clone();
        // SECURITY (TOCTOU fix): Snapshot the Arc<AtomicU64> counters
        // *before* running the backend.  This eliminates the window where
        // `invalidate()` could remove the cache entry between the run and
        // a second `cache.get()` call, causing exec_count to be silently
        // skipped and inflating the deopt rate.
        let exec_arc = entry.exec_count_arc();
        let deopt_arc = entry.deopt_count_arc();
        let ledger = self.ledger.entry(fn_name.to_string()).or_default();
        let compiled_entries = Arc::clone(&ledger.compiled_entries);
        let limit_hit = Arc::clone(&ledger.limit_hit);

        let result = self.backend.run(&binary, args);
        // Fail closed: a failure the run recorded (LANG83 trap, divide by
        // zero, malformed binary, fuel cap) becomes this call's `Err`.
        let failure = self.backend.take_error();
        record_limit(&*self.backend, &limit_hit);

        compiled_entries.fetch_add(1, Ordering::Relaxed);
        exec_arc.fetch_add(1, Ordering::Relaxed);
        let ec = exec_arc.load(Ordering::Relaxed);
        let dc = deopt_arc.load(Ordering::Relaxed);
        if ec > 0 && (dc as f64 / ec as f64) > DEOPT_RATE_LIMIT {
            // SECURITY (LOW — silent deopt): queue the event so callers can
            // observe the invalidation via take_deopt_events().
            self.deopt_events.push(fn_name.to_string());
            self.invalidate(vm, fn_name);
        }
        match failure {
            Some(err) => Err(err),
            None => Ok(Some(result)),
        }
    }

    /// Run `fn_name` on the interpreter, counting who was entered.
    ///
    /// The VM counts interpreted entries only (a `call` that reaches a JIT
    /// handler is not in `fn_call_counts`), so the difference across the run
    /// is exactly what the interpreter entered. It is recorded even when the
    /// run fails: a trapping program still ran somewhere.
    fn run_interpreted(
        &mut self,
        vm: &mut VMCore,
        module: &mut IIRModule,
        fn_name: &str,
        args: &[Value],
    ) -> Result<Option<Value>, VMError> {
        let before = vm.fn_call_counts().clone();
        let result = vm.execute(module, fn_name, args);
        for (name, &count) in vm.fn_call_counts() {
            let entered = u64::from(count.saturating_sub(before.get(name).copied().unwrap_or(0)));
            if entered == 0 {
                continue;
            }
            let compiled = self.cache.contains(name);
            let ledger = self.ledger.entry(name.clone()).or_default();
            ledger.interpreted_entries += entered;
            if compiled {
                ledger.interpreted_after_compile += entered;
            }
        }
        result
    }

    /// Compile any function that has crossed its tier threshold.
    fn promote_hot_functions(&mut self, vm: &mut VMCore, module: &mut IIRModule) {
        let counts = vm.fn_call_counts().clone();
        let to_compile: Vec<_> = module
            .functions
            .iter()
            .filter(|f| {
                !self.cache.contains(&f.name)
                    && !self.unspecializable.contains(&f.name)
                    && self.thresholds.get(&f.type_status)
                        .is_some_and(|&thresh| {
                            thresh > 0 // FULLY_TYPED compiled eagerly
                                && counts.get(&f.name).copied().unwrap_or(0) >= thresh
                        })
            }).cloned()
            .collect();

        for fn_ in to_compile {
            self.compile_fn(vm, &fn_);
        }
    }

    /// Specialise, optimise, and compile `fn_` via the backend.
    ///
    /// On success:
    /// 1. Stores a [`JITCacheEntry`] in the cache.
    /// 2. Registers a JIT handler with `vm` so subsequent `call fn_name`
    ///    instructions bypass the interpreter.
    ///
    /// Returns `true` on success, `false` on any failure.
    fn compile_fn(&mut self, vm: &mut VMCore, fn_: &IIRFunction) -> bool {
        let t0 = Instant::now();

        // A registered handler or cached entry would run outside the limit,
        // or ignore the VM's mode.
        if let Some(reason) = self.blocked(vm) {
            self.refuse(fn_, reason, t0);
            return false;
        }

        // First, because every later label lookup assumes a label is a `Var`.
        if let Some(op) = malformed_label(fn_) {
            let op = op.to_string();
            self.refuse(fn_, RefusalReason::MalformedLabel { op }, t0);
            return false;
        }

        // Next, because every later label lookup assumes one per name.
        if let Some(name) = duplicate_label(fn_) {
            let name = name.to_string();
            self.refuse(fn_, RefusalReason::DuplicateLabel { name }, t0);
            return false;
        }

        if may_fall_off_end(fn_) {
            self.refuse(fn_, RefusalReason::MayFallOffEnd, t0);
            return false;
        }

        // LANG83 PR5b (security review L2): a raw-byte literal is a string
        // value, and the JIT compiles no string op until PR5d. In any other
        // position it is malformed (`BytesOperand`), and CIR would otherwise
        // read it as a name. Either way the function stays on the interpreter
        // tier, which refuses a malformed module at load.
        if fn_
            .instructions
            .iter()
            .flat_map(|i| i.srcs.iter())
            .any(|op| matches!(op, Operand::Bytes(_)))
        {
            self.refuse(fn_, RefusalReason::RawByteLiteral, t0);
            return false;
        }

        // Before the backend: the specialiser makes up a `const`'s missing
        // operand, and a backend would name a short instruction its own way.
        if let Some(reason) = count_refusal(fn_) {
            self.refuse(fn_, reason, t0);
            return false;
        }

        // Specialise: IIRFunction → Vec<CIRInstr>.
        let raw_cir = specialise(fn_, self.min_observations);

        // Optimise: constant folding + DCE, keeping whatever can fail.
        let opt_cir = self.optimizer.run_keeping_faults(raw_cir);

        // Compile: Vec<CIRInstr> → backend binary.
        //
        // Use `compile_function` (not the bare `compile`) so the backend
        // receives the function's shape — name, parameters in declaration
        // order, and return type.  A backend that compiles a function with
        // parameters needs this to bind the incoming call arguments to the
        // right registers; `GenericCirJit` pre-seeds its register file with
        // the params, and native backends lay out their ABI prologue from it.
        // IR-only backends ignore the context (the trait's default forwards
        // to `compile`), so this is a strict superset of the old call.
        let ctx = FunctionContext {
            name: &fn_.name,
            params: &fn_.params,
            return_type: &fn_.return_type,
        };
        let binary = match self.backend.try_compile_function(&ctx, &opt_cir) {
            Ok(b) => b,
            Err(reason) => {
                self.refuse(fn_, reason, t0);
                return false;
            }
        };

        // After the backend, so that a function it refuses keeps its reason.
        if let Some(reason) = instruction_refusal(vm, fn_, self.min_observations) {
            self.refuse(fn_, reason, t0);
            return false;
        }

        if !returns_declared_kind(fn_, &opt_cir) {
            self.refuse(fn_, RefusalReason::ReturnKindMismatch, t0);
            return false;
        }

        // A backend that ignores its arguments would compute with whatever
        // its registers start as, not with what the caller passed. Last, so
        // that a function refused for another reason keeps that reason.
        if !fn_.params.is_empty() && !self.backend.binds_params() {
            self.refuse(fn_, RefusalReason::ParamsNotBoundByTier, t0);
            return false;
        }

        // SECURITY: `as_nanos()` returns u128; saturate to u64::MAX rather
        // than silently wrapping on absurdly long compilations (clock skew,
        // suspended processes, fuzz inputs).  Wrapping would produce a
        // near-zero value that poisons any heuristics built on compilation time.
        let elapsed_ns: u64 = t0.elapsed().as_nanos()
            .try_into()
            .unwrap_or(u64::MAX);
        let backend_name = self.backend.name().to_string();
        let param_count = fn_.params.len();

        let entry = JITCacheEntry::new(
            &fn_.name,
            binary,
            backend_name,
            param_count,
            opt_cir,
            elapsed_ns,
        );
        self.cache.put(entry);
        let ledger = self.ledger.entry(fn_.name.clone()).or_default();
        ledger.compile_time_ns = ledger.compile_time_ns.saturating_add(elapsed_ns);
        ledger.refusal = None;
        ledger.source = Some(fn_.clone());

        // Register a JIT handler so vm-core bypasses the interpreter.
        self.register_handler(vm, &fn_.name);

        true
    }

    /// Record why `fn_` stays on the interpreter.
    fn refuse(&mut self, fn_: &IIRFunction, reason: RefusalReason, started: Instant) {
        let spent = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        let ledger = self.ledger.entry(fn_.name.clone()).or_default();
        ledger.compile_time_ns = ledger.compile_time_ns.saturating_add(spent);
        ledger.refusal = Some(reason);
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use interpreter_ir::{IIRInstr, IIRFunction, IIRModule, Operand};
    use crate::backend::NullBackend;

    fn simple_module() -> IIRModule {
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "u8",
            vec![
                IIRInstr::new("const", Some("v".into()), vec![Operand::Int(42)], "u8"),
                IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "u8"),
            ],
        );
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(fn_);
        m
    }

    fn jit_and_vm() -> (JITCore, VMCore) {
        let mut vm = VMCore::new();
        let jit = JITCore::new(&mut vm, Box::new(NullBackend));
        (jit, vm)
    }

    #[test]
    fn execute_with_jit_returns_result() {
        let (mut jit, mut vm) = jit_and_vm();
        let mut module = simple_module();
        // NullBackend always returns Null from run(), but the interpreter
        // (Phase 2) runs and returns 42.  After Phase 1, "main" gets a JIT
        // handler registered, which replaces the interpreter result.
        let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
        assert!(result.is_ok());
    }

    #[test]
    fn fully_typed_function_compiled_eagerly() {
        let (mut jit, mut vm) = jit_and_vm();
        let mut module = simple_module();
        jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
        assert!(jit.is_compiled("main"));
    }

    #[test]
    fn compile_manually() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        let ok = jit.compile(&mut vm, &module, "main").unwrap();
        assert!(ok);
        assert!(jit.is_compiled("main"));
    }

    #[test]
    fn compile_missing_function_returns_false() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        let ok = jit.compile(&mut vm, &module, "nonexistent").unwrap();
        assert!(!ok);
    }

    #[test]
    fn compile_unspecializable_function_raises() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        jit.invalidate(&mut vm, "main");
        let result = jit.compile(&mut vm, &module, "main");
        assert!(matches!(result, Err(JITError::Unspecializable(_))));
    }

    #[test]
    fn invalidate_removes_from_cache() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        jit.compile(&mut vm, &module, "main").unwrap();
        assert!(jit.is_compiled("main"));
        jit.invalidate(&mut vm, "main");
        assert!(!jit.is_compiled("main"));
    }

    #[test]
    fn dump_ir_empty_for_uncompiled() {
        let (jit, _vm) = jit_and_vm();
        assert_eq!(jit.dump_ir("main"), "");
    }

    #[test]
    fn dump_ir_nonempty_after_compile() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        jit.compile(&mut vm, &module, "main").unwrap();
        let ir = jit.dump_ir("main");
        // Simple "const + ret" function should produce at least one line.
        assert!(!ir.is_empty());
    }

    #[test]
    fn cache_stats_empty_before_compile() {
        let (jit, _vm) = jit_and_vm();
        assert!(jit.cache_stats().is_empty());
    }

    #[test]
    fn cache_stats_after_compile() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        jit.compile(&mut vm, &module, "main").unwrap();
        let stats = jit.cache_stats();
        assert!(stats.contains_key("main"));
    }

    #[test]
    fn record_deopt_increments_counter() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        jit.compile(&mut vm, &module, "main").unwrap();
        jit.record_deopt(&mut vm, "main");
        let stats = jit.cache_stats();
        let entry_stats = &stats["main"];
        assert_eq!(entry_stats["deopt_count"], "1");
    }

    #[test]
    fn with_config_custom_thresholds() {
        let jit = JITCore::with_config(Box::new(NullBackend), 0, 20, 200, 10);
        assert_eq!(jit.thresholds[&FunctionTypeStatus::PartiallyTyped], 20);
        assert_eq!(jit.thresholds[&FunctionTypeStatus::Untyped], 200);
        assert_eq!(jit.min_observations, 10);
    }

    #[test]
    fn execute_falls_back_to_interpreter_when_not_compiled() {
        // Use NullBackend (compiles successfully) — verify that the JIT
        // handler fires correctly after eager compilation.
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let mut module = simple_module();
        // Phase 1 compiles eagerly for FullyTyped (NullBackend always succeeds).
        let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
        // The JIT handler fires for "main" since it's compiled; NullBackend returns Null.
        // That's expected — just verifying no panic occurs.
        let _ = result;
    }

    #[test]
    fn execute_method_uses_cache() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        jit.compile(&mut vm, &module, "main").unwrap();
        // Now execute via cache path.
        let mut module2 = simple_module();
        let result = jit.execute(&mut vm, &mut module2, "main", &[]).unwrap();
        // NullBackend always returns Null.
        assert_eq!(result, Some(Value::Null));
    }

    #[test]
    fn take_deopt_events_empty_initially() {
        let (mut jit, _vm) = jit_and_vm();
        assert!(jit.take_deopt_events().is_empty());
    }

    #[test]
    fn take_deopt_events_queues_and_drains() {
        // Manually push a deopt event by simulating record_deopt() exceeding
        // the rate limit.  We need exec_count > 0 and deopt_rate > 10%.
        // The easiest way is to call compile(), then pump exec_count and deopt_count
        // via the cache entry directly, then trigger invalidation via record_deopt().
        //
        // Implementation detail: record_deopt() checks entry.deopt_rate() which
        // is deopt_count / exec_count.  We need to seed exec_count first so the
        // rate isn't division-by-zero, then add enough deopt_count to exceed 10%.
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        jit.compile(&mut vm, &module, "main").unwrap();

        // Seed exec_count so ratio math works.
        if let Some(entry) = jit.cache.get("main") {
            for _ in 0..10 {
                entry.inc_exec();
            }
        }

        // Now call record_deopt() enough times to push deopt_rate > 10%.
        // 10 execs + 2 deopts → rate = 0.167 > 0.10.
        jit.record_deopt(&mut vm, "main");
        jit.record_deopt(&mut vm, "main");

        // Function should now be invalidated and event queued.
        let events = jit.take_deopt_events();
        assert!(events.contains(&"main".to_string()), "expected 'main' in deopt events, got {events:?}");
        assert!(!jit.is_compiled("main"), "function should be invalidated after deopt");

        // Events are drained — second call returns empty.
        let events2 = jit.take_deopt_events();
        assert!(events2.is_empty());
    }
}
