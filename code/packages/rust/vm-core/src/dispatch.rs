//! Dispatch loop and standard opcode handlers for vm-core.
//!
//! # Borrow-checker architecture
//!
//! Rust requires that we hold only **one** mutable borrow of a value at a time.
//! The dispatch loop needs two things simultaneously:
//!
//! 1. A mutable reference to the execution state (frame stack, module functions,
//!    memory, counters).
//! 2. The opcode handler to call — which may itself mutate the execution state.
//!
//! The solution is to split the dispatch context into two structs:
//!
//! - [`DispatchCtx`] — all **mutable** execution state.
//! - Separate `&HashMap` parameters for read-only lookups (`extra_opcodes`,
//!   `jit_handlers`) that are passed to the dispatch loop directly.
//!
//! Handler functions take `(ctx: &mut DispatchCtx, instr: &IIRInstr)` — they
//! access the current frame through `ctx.frames.last_mut()`.  This is safe
//! because `frames` and the other fields are disjoint fields of `DispatchCtx`,
//! and handlers release each field borrow before borrowing another.
//!
//! # Opcode table
//!
//! Standard opcodes are dispatched via a `match` (the compiler emits a jump
//! table at `-O2`).  Language-specific opcodes go into the `extra_opcodes`
//! parameter, which shadows the standard table.
//!
//! # u8_wrap
//!
//! When `ctx.u8_wrap` is `true` (Tetrad 8-bit mode), every arithmetic result
//! is masked with `& 0xFF`.  The mask is applied inside each arithmetic handler,
//! not in the dispatch loop.

use std::cmp::Ordering;
use std::collections::HashMap;
use interpreter_ir::instr::{IIRInstr, Operand};
use crate::compiled::{Activation, CompiledFunction, CompiledStep};
use crate::errors::VMError;
use crate::frame::VMFrame;
use crate::value::Value;

// ---------------------------------------------------------------------------
// DispatchCtx — mutable execution state
// ---------------------------------------------------------------------------

/// All mutable state the dispatch loop needs in one place.
///
/// `extra_opcodes` and `jit_handlers` are intentionally **not** here — they
/// are passed as separate `&HashMap` parameters to avoid borrow conflicts when
/// calling handlers.
///
/// This struct is `pub` because it appears in the [`OpcodeHandler`] signature,
/// which language frontends pass to [`crate::core::VMCore::register_opcode`].
pub struct DispatchCtx<'a> {
    pub frames: &'a mut Vec<VMFrame>,
    pub module_fns: &'a mut Vec<interpreter_ir::function::IIRFunction>,
    /// The host byte capabilities `host_read_byte` / `host_write_byte` use.
    pub host: &'a mut crate::host::HostIo,
    pub memory: &'a mut HashMap<i64, Value>,
    /// Module-level globals (LANG-FULL E6), keyed by name. `global_store`/
    /// `global_load` read+write here. See [`crate::core::VMCore`].
    pub globals: &'a mut HashMap<String, Value>,
    /// Heap of bounds-checked arrays (LANG-FULL E5). Indexed by the array
    /// *handle* (`alloc_array`'s 0-based result). See [`crate::core::VMCore`].
    pub arrays: &'a mut Vec<Vec<Value>>,
    /// The shared GC engine `gc_alloc`'d objects live on. See
    /// [`crate::core::VMCore`]'s `heap` field.
    pub heap: &'a mut gc_core::FlatHeap,
    /// **(AOT00-T10)** The tagged kind id `handle_gc_alloc` allocates its default
    /// 16-byte shape under. See [`crate::core::VMCore`]'s `pair_kind` field for the
    /// full soundness argument. Plain `Copy`, like `u8_wrap`/`max_frames` below.
    pub pair_kind: u16,
    /// Live count of `gc_alloc`'d objects — the aggregate-cap input
    /// `handle_gc_alloc` enforces against `max_memory_entries`. See
    /// [`crate::core::VMCore`]'s `gc_object_count` field for why this exists.
    pub gc_object_count: &'a mut usize,
    pub builtins: &'a crate::builtins::BuiltinRegistry,
    /// Resumable compiled functions (see [`crate::compiled`]). A call to one
    /// pushes an ordinary frame that the compiled code runs in.
    pub compiled_fns: &'a HashMap<String, CompiledFunction>,
    pub u8_wrap: bool,
    pub max_frames: usize,
    /// VM-wide register-slot budget, summed over every live frame
    /// (`VMCore::max_register_slots`).  `handle_call` hands each callee
    /// frame what the frames beneath it already hold, so the frame can
    /// enforce the budget itself whenever it grows.
    pub max_register_slots: usize,
    /// Maximum number of distinct memory-address entries before `store_mem` /
    /// `io_out` return `VMError::Custom`.  Guards against unbounded HashMap
    /// growth from looping IIR programs.
    pub max_memory_entries: usize,
    /// Aggregate live-byte ceiling `handle_gc_alloc` enforces against
    /// `FlatHeap::live_bytes`, alongside `max_memory_entries`'s object-count
    /// cap. See [`crate::core::VMCore`]'s field of the same name.
    pub max_gc_heap_bytes: usize,
    /// Optional hard cap on total instructions dispatched.  `None` = unlimited
    /// (safe for trusted code); `Some(N)` returns `VMError::Custom` after N
    /// instructions (sandbox / untrusted-IIR mode).
    pub max_instructions: Option<u64>,
    /// The module's string ceiling in bytes (LANG83 PR5a): the executing
    /// module's [`IIRModule::str_ceiling`](interpreter_ir::IIRModule::str_ceiling).
    /// `str_concat` traps `Trap.Overflow` rather than build a longer string.
    pub str_max_bytes: usize,
    pub fn_call_counts: &'a mut HashMap<String, u32>,
    pub metrics_instrs: &'a mut u64,
    pub metrics_jit_hits: &'a mut u64,
    // ── LANG17: branch + loop metrics ────────────────────────────────────────
    /// Per-function, per-instruction-index branch taken/not-taken counts.
    ///
    /// Keyed `branch_stats[fn_name][ip]`.  Only conditional branches
    /// (`jmp_if_true`, `jmp_if_false`) write here.
    pub branch_stats: &'a mut HashMap<String, HashMap<usize, crate::branch_stats::BranchStats>>,
    /// Per-function, per-source-ip back-edge (loop iteration) counts.
    ///
    /// Keyed `loop_back_edge_counts[fn_name][source_ip]`.  Incremented
    /// whenever a jump (conditional or unconditional) targets an earlier
    /// instruction index.
    pub loop_back_edge_counts: &'a mut HashMap<String, HashMap<usize, u64>>,
    /// Optional per-instruction trace accumulator (LANG17 execute_traced path).
    ///
    /// `None` on the normal `execute()` path — zero overhead.  `Some` on
    /// `execute_traced()`, where each instruction appends a `VMTrace`.
    pub tracer: Option<&'a mut Vec<crate::trace::VMTrace>>,
}

/// A compiled JIT handler: resolved arguments in, the function's result out.
///
/// The handler is **fallible**.  A compiled function can fail exactly the way
/// an interpreted one can — a LANG83 `trap`, an `i64_div_floor` overflow, a
/// divide-by-zero, a malformed binary — and the failure must stop the whole
/// program, not just the callee.  Returning `Result` lets [`handle_call`]
/// propagate the error with `?`, so the interpreted caller of a JIT-compiled
/// function stops at the same instruction it would have stopped at had the
/// callee been interpreted.
///
/// ```text
///  interpreted caller          JIT handler
///  ------------------          -----------
///  call f a b      ──args──▶   backend.run(...)
///                  ◀─Err────   trap: Trap.Overflow
///  (stops here: the error propagates out of execute — the next
///   instruction never runs)
/// ```
///
/// An earlier design returned a plain `Value` and left the error in a side
/// slot that nobody on the call path read: the caller got `Value::Null` and
/// kept running ("fail open").  The `Result` makes that impossible to forget.
///
/// One `Err` is not a failure: [`VMError::CompiledHandlerDeclined`], returned
/// before the handler runs anything, sends that call to the interpreter.
pub type JitHandler =
    Box<dyn Fn(&mut CompiledContext<'_>, &[Value]) -> Result<Value, VMError> + Send + Sync>;

/// What a compiled function borrows from the VM for the length of one call.
///
/// A compiled function and an interpreted one are two halves of one program,
/// so they must see **one** input stream, one end-of-input flag, one output
/// sink and one set of globals. Rather than give the compiled tier its own
/// copies (which would split the input between two readers), the VM lends
/// its own, only while the call runs:
///
/// ```text
///   VMCore { host, globals }
///      │  &mut, for one call
///      ▼
///   CompiledContext ──▶ compiled code: host_read_byte / host_write_byte,
///                                      global_load / global_store
/// ```
///
/// It carries no authority the program did not already have: [`HostIo`]
/// offers only read, write and flush on the capabilities the application
/// injected (none means [`HostError::Denied`]), and no way to replace them.
///
/// [`HostIo`]: crate::host::HostIo
/// [`HostError::Denied`]: crate::host::HostError::Denied
pub struct CompiledContext<'a> {
    /// The VM's host byte streams, with the run's end-of-input state.
    pub host: &'a mut crate::host::HostIo,
    /// The VM's module-level globals.
    pub globals: &'a mut HashMap<String, Value>,
    /// The step and register accounting of a [resumable](crate::compiled)
    /// activation; `None` for a whole-function handler.
    pub(crate) meter: Option<Meter<'a>>,
}

/// What [`CompiledContext::step`] counts against.
pub(crate) struct Meter<'a> {
    instrs: &'a mut u64,
    limit: Option<u64>,
    /// The activation's own frame, for its register slots.
    frame: &'a mut VMFrame,
    /// Set when an instruction count passed an automatic safepoint; the loop
    /// runs it once the activation yields.
    safepoint_due: &'a mut bool,
}

impl CompiledContext<'_> {
    /// Account for one IIR instruction run by compiled code, exactly as the
    /// dispatch loop accounts for an interpreted one.
    ///
    /// `dest` is the instruction's destination, when this is the first time
    /// the activation writes it: the interpreter creates a register for it,
    /// which counts against the register-slot budget.
    ///
    /// Outside a resumable activation there is nothing to count.
    ///
    /// # Errors
    ///
    /// The register limit or budget, or the step limit (`max_instructions`),
    /// with the interpreter's own errors.
    pub fn step(&mut self, dest: Option<&str>) -> Result<(), VMError> {
        let Some(meter) = self.meter.as_mut() else { return Ok(()) };
        if let Some(dest) = dest {
            meter.frame.register_index(dest)?;
        }
        *meter.instrs += 1;
        if meter.instrs.is_multiple_of(AUTO_SAFEPOINT_INTERVAL) {
            *meter.safepoint_due = true;
        }
        check_step_limit(*meter.instrs, meter.limit)
    }
}

/// Enforce the per-execution instruction budget (sandbox / untrusted-IIR
/// mode). An IIR program with an unconditional backward jump runs forever
/// without this guard. `None` means unlimited (suitable for trusted code).
fn check_step_limit(instrs: u64, limit: Option<u64>) -> Result<(), VMError> {
    match limit {
        Some(limit) if instrs >= limit => Err(VMError::Custom(format!(
            "execution step limit {limit} exceeded — possible infinite loop"
        ))),
        _ => Ok(()),
    }
}

/// Registry mapping a function name to its compiled JIT handler.
///
/// Factored into a named alias (rather than repeating the boxed-closure type at
/// every use site) both for readability and to satisfy `clippy::type_complexity`.
pub type JitHandlerMap = HashMap<String, JitHandler>;

/// Signature for a language-specific opcode extension handler.
///
/// `jit_handlers` is passed separately so the handler can look up compiled
/// functions without borrowing through `DispatchCtx`.
pub type OpcodeHandler = Box<
    dyn Fn(
            &mut DispatchCtx<'_>,
            &JitHandlerMap,
            &IIRInstr,
        ) -> Result<Option<Value>, VMError>
        + Send
        + Sync,
>;

// ---------------------------------------------------------------------------
// Operand resolution helpers
// ---------------------------------------------------------------------------

fn resolve_operand(frame: &VMFrame, operand: &Operand) -> Result<Value, VMError> {
    match operand {
        Operand::Var(name) => frame
            .resolve(name)
            .cloned()
            .ok_or_else(|| VMError::UndefinedVariable(name.clone())),
        Operand::Int(n)   => Ok(Value::Int(*n)),
        Operand::Float(f) => Ok(Value::Float(*f)),
        Operand::Bool(b)  => Ok(Value::Bool(*b)),
        Operand::Str(s)   => Ok(Value::str(s)),
        // LANG83 PR5b: a raw-byte literal is a string of exactly its bytes.
        Operand::Bytes(b) => Ok(Value::str(b)),
    }
}

fn resolve_src(frame: &VMFrame, srcs: &[Operand], idx: usize) -> Result<Value, VMError> {
    srcs.get(idx)
        .ok_or_else(|| VMError::Custom(format!("missing operand at index {idx}")))
        .and_then(|op| resolve_operand(frame, op))
}

// ---------------------------------------------------------------------------
// Arithmetic helpers
// ---------------------------------------------------------------------------

/// Mask an integer result to the width named by an instruction's `type_hint`,
/// then apply the legacy whole-module `u8_wrap` flag.
///
/// This is the register-arithmetic analogue of the byte-tape wrap (`store_byte`
/// masks `& 0xFF`): a `u8`-typed `add` of `200 + 100` yields `44`, a `u4` op
/// wraps mod-16, and `~x` on a `u8` flips only its 8 low bits.  Widths follow
/// the same table as [`handle_cast`] (`u4`→`0xF`, `u8`→`0xFF`, `u16`→`0xFFFF`,
/// `u32`→`0xFFFF_FFFF`); any other hint (`i64`, `u64`, `any`, …) is left at full
/// machine width.  Signed narrow types (`i8`/`i16`/`i32`) are intentionally NOT
/// masked here — correct two's-complement wrap needs sign-extension, which the
/// `cast` op provides; the LANG-FULL frontends use the unsigned widths.
///
/// `u8_wrap` is the existing Brainfuck cell flag (the BF frontend widens its
/// cell hint to `i64`, so its wrap comes from the flag, not the hint); applying
/// it last keeps that behaviour intact while the hint mask handles typed
/// register arithmetic.
#[inline]
fn mask_result(v: i64, type_hint: &str, u8_wrap: bool) -> Value {
    let v = match type_hint {
        "u4" => v & 0xF,
        "u8" => v & 0xFF,
        "u16" => v & 0xFFFF,
        "u32" => v & 0xFFFF_FFFF,
        _ => v,
    };
    Value::Int(if u8_wrap { v & 0xFF } else { v })
}

fn int_srcs(
    frame: &VMFrame,
    srcs: &[Operand],
) -> Result<(i64, i64), VMError> {
    let a = resolve_src(frame, srcs, 0)?
        .as_i64()
        .ok_or_else(|| VMError::Custom("arithmetic on non-integer".into()))?;
    let b = resolve_src(frame, srcs, 1)?
        .as_i64()
        .ok_or_else(|| VMError::Custom("arithmetic on non-integer".into()))?;
    Ok((a, b))
}

/// Decide whether a binary op should run on the **float** track and, if so,
/// return its two operands as `f64`.
///
/// The IIR is type-hint driven: a `real` (f64) arithmetic op from a frontend
/// such as ALGOL 60 carries `type_hint == "f64"` and `Operand::Float` literals
/// (or variables already holding a `Value::Float`).  We take the float path
/// when *either* signal is present — the hint, or a float operand — so a typed
/// op is correct even if a literal was folded, and an untyped op over float
/// values still does the sensible thing.  An integer operand on the float path
/// is widened (`i as f64`) so a future mixed expression degrades gracefully;
/// the ALGOL v1 frontend never mixes (it rejects int/real mixing), so in
/// practice both operands are already floats.
///
/// Returns `Ok(None)` to signal "use the integer path" (the common case for
/// every existing i64/u8/… program — zero behaviour change there).
fn float_srcs(
    frame: &VMFrame,
    srcs: &[Operand],
    type_hint: &str,
) -> Result<Option<(f64, f64)>, VMError> {
    let a = resolve_src(frame, srcs, 0)?;
    let b = resolve_src(frame, srcs, 1)?;
    let is_float = matches!(type_hint, "f64" | "f32")
        || matches!(a, Value::Float(_))
        || matches!(b, Value::Float(_));
    if !is_float {
        return Ok(None);
    }
    let widen = |v: &Value| -> Option<f64> {
        v.as_f64().or_else(|| v.as_i64().map(|n| n as f64))
    };
    let af = widen(&a).ok_or_else(|| VMError::Custom("float arithmetic on non-number".into()))?;
    let bf = widen(&b).ok_or_else(|| VMError::Custom("float arithmetic on non-number".into()))?;
    Ok(Some((af, bf)))
}

// ---------------------------------------------------------------------------
// Standard opcode handlers
//
// Handler signature: fn(&mut DispatchCtx, &IIRInstr) -> Result<Option<Value>, VMError>
//
// Handlers access the current frame via `ctx.frames.last_mut()`.
// Handlers that call functions also use ctx.module_fns.
// These are DISJOINT fields of DispatchCtx — the borrow checker allows it.
// ---------------------------------------------------------------------------

fn handle_const(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let value = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("empty frame stack".into()))?;
        resolve_src(frame, &instr.srcs, 0)?
    };
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

macro_rules! binary_arith_handler {
    ($name:ident, $op:tt) => {
        fn $name(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
            // Float track first: an f64-typed op (or one over float operands)
            // computes in `f64` and yields a `Value::Float` — never width-masked.
            let result = {
                let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
                if let Some((a, b)) = float_srcs(frame, &instr.srcs, &instr.type_hint)? {
                    Value::Float(a $op b)
                } else {
                    let (a, b) = int_srcs(frame, &instr.srcs)?;
                    mask_result(a $op b, &instr.type_hint, ctx.u8_wrap)
                }
            };
            if let Some(dest) = &instr.dest {
                ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
            }
            Ok(Some(result))
        }
    };
}

binary_arith_handler!(handle_add, +);
binary_arith_handler!(handle_sub, -);
binary_arith_handler!(handle_mul, *);

fn handle_div(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    // Float division follows IEEE-754: `x / 0.0` is `±inf`/`NaN`, never an
    // error — this matches the LLVM/WASM/JVM `fdiv` the other backends emit, so
    // a real-division program agrees across every backend. Only *integer*
    // division traps on a zero divisor.
    let result = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        if let Some((a, b)) = float_srcs(frame, &instr.srcs, &instr.type_hint)? {
            Value::Float(a / b)
        } else {
            let (a, b) = int_srcs(frame, &instr.srcs)?;
            if b == 0 { return Err(VMError::DivisionByZero); }
            // `i64::MIN / -1` overflows; Rust's `/` panics on it (in every build
            // profile), which took the whole host process down. The legacy `div`
            // has backend-dependent edges (LANG83 "Legacy edge behaviour"), so
            // the VM picks the JVM / generic-JIT answer — two's-complement wrap
            // (`MIN`) — rather than inventing a trap. `i64_div_floor` is the op
            // with a *defined* trap.
            mask_result(a.wrapping_div(b), &instr.type_hint, ctx.u8_wrap)
        }
    };
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

fn handle_mod(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (a, b) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        int_srcs(frame, &instr.srcs)?
    };
    if b == 0 { return Err(VMError::DivisionByZero); }
    // `i64::MIN % -1` is mathematically 0 but panics with Rust's `%`;
    // `wrapping_rem` returns the 0.
    let result = mask_result(a.wrapping_rem(b), &instr.type_hint, ctx.u8_wrap);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

// LANG83 PR1b — floor division and `trap` -----------------------------------
//
// `i64_div_floor` / `i64_mod_floor` are Python's `//` and `%` (and Ruby's `/`
// and `%`): the quotient rounds toward −∞ and the remainder takes the
// divisor's sign. Unlike the legacy `div`/`mod`, their edges are *defined*:
//
// | a        | b  | i64_div_floor     | i64_mod_floor     |
// |----------|----|-------------------|-------------------|
// |  7       |  2 |  3                |  1                |
// | -7       |  2 | -4                |  1                |
// |  7       | -2 | -4                | -1                |
// | -7       | -2 |  3                | -1                |
// | any      |  0 | trap Trap.DivZero | trap Trap.DivZero |
// | i64::MIN | -1 | trap Trap.Overflow|  0                |
//
// The floor fix-up from the truncating pair is the classic one: if the
// remainder is non-zero and its sign differs from the divisor's
// (`(r ^ b) < 0`), step the quotient down by one and move the remainder
// into the divisor's sign by adding `b`.

/// The trap a VM raises for a registered kind.
fn trap(kind: &str) -> VMError {
    VMError::Trap { kind: kind.to_string() }
}

/// Floor quotient and remainder of `a / b` with LANG83's defined edges.
/// `Err` carries the trap kind. `MIN / -1` returns `Ok((MIN, 0))` — the
/// caller decides whether the quotient overflowed (div) or not (mod).
fn floor_divmod(a: i64, b: i64) -> Result<(i64, i64), VMError> {
    if b == 0 {
        return Err(trap(interpreter_ir::exception_kind::TRAP_DIV_ZERO));
    }
    // wrapping_* only matter for MIN / -1, whose remainder is exactly 0.
    let (q, r) = (a.wrapping_div(b), a.wrapping_rem(b));
    if r != 0 && (r ^ b) < 0 {
        Ok((q - 1, r + b))
    } else {
        Ok((q, r))
    }
}

/// `i64_div_floor dest <- a, b` — floor division (LANG83 PR1b).
fn handle_i64_div_floor(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (a, b) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        int_srcs(frame, &instr.srcs)?
    };
    if a == i64::MIN && b == -1 {
        return Err(trap(interpreter_ir::exception_kind::TRAP_OVERFLOW));
    }
    let result = Value::Int(floor_divmod(a, b)?.0);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

/// `i64_mod_floor dest <- a, b` — floor modulo (LANG83 PR1b); `MIN mod -1` is 0.
fn handle_i64_mod_floor(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (a, b) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        int_srcs(frame, &instr.srcs)?
    };
    let result = Value::Int(floor_divmod(a, b)?.1);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

/// `trap "<kind>"` — terminate the program with a LANG83 trap.
///
/// The kind must be in the closed table (`exception_kind::is_trap_kind`, the
/// seven built-in `Trap.*` leaves; LANG83 PR7d retired language kinds);
/// anything else is malformed IR and reported as such rather than as a trap.
/// Every VM output builtin flushes as it writes, so "flush, then trap" holds
/// with nothing to do here.
fn handle_trap(_ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    match instr.srcs.first() {
        Some(Operand::Str(kind)) if interpreter_ir::exception_kind::is_trap_kind(kind) => {
            Err(trap(kind))
        }
        other => Err(VMError::Custom(format!(
            "trap: srcs[0] must be a registered trap kind (Operand::Str), got {other:?}"
        ))),
    }
}

// LANG83 PR4 — overflow-checked arithmetic ----------------------------------
//
// `i64_add_ovf` / `i64_sub_ovf` / `i64_mul_ovf` / `i64_neg_ovf` produce the
// *exact* result, or trap `Trap.Overflow` when it does not fit in an i64.
// Rust's `checked_*` family answers exactly that question — `None` means the
// mathematically exact result is outside `[i64::MIN, i64::MAX]`:
//
// | expression                | checked result | VM outcome            |
// |---------------------------|----------------|-----------------------|
// | `MAX + 0`, `MIN + MAX`    | `Some(..)`     | the value             |
// | `MAX + 1`, `MIN + -1`     | `None`         | trap `Trap.Overflow`  |
// | `MIN - 1`, `MAX - -1`     | `None`         | trap `Trap.Overflow`  |
// | `MIN * -1`, `2^32 * 2^31` | `None`         | trap `Trap.Overflow`  |
// | `-2^32 * 2^31` (= MIN)    | `Some(MIN)`    | `MIN`                 |
// | `-MIN`                    | `None`         | trap `Trap.Overflow`  |
//
// Unlike the legacy `add`/`sub`/`mul`/`neg`, these never consult the type hint
// for narrow-width masking: they are defined on i64 and nothing else.

/// Shared body of the four checked ops: compute with `f`, trap on `None`.
fn checked_i64_op(
    ctx: &mut DispatchCtx,
    instr: &IIRInstr,
    unary: bool,
    f: fn(i64, i64) -> Option<i64>,
) -> Result<Option<Value>, VMError> {
    let (a, b) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        if unary {
            let a = resolve_src(frame, &instr.srcs, 0)?
                .as_i64()
                .ok_or_else(|| VMError::Custom("arithmetic on non-integer".into()))?;
            (a, 0)
        } else {
            int_srcs(frame, &instr.srcs)?
        }
    };
    let result = Value::Int(f(a, b).ok_or_else(|| trap(interpreter_ir::exception_kind::TRAP_OVERFLOW))?);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

/// `i64_add_ovf dest <- a, b` (LANG83 PR4).
fn handle_i64_add_ovf(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    checked_i64_op(ctx, instr, false, i64::checked_add)
}

/// `i64_sub_ovf dest <- a, b` (LANG83 PR4).
fn handle_i64_sub_ovf(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    checked_i64_op(ctx, instr, false, i64::checked_sub)
}

/// `i64_mul_ovf dest <- a, b` (LANG83 PR4).
fn handle_i64_mul_ovf(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    checked_i64_op(ctx, instr, false, i64::checked_mul)
}

/// `i64_neg_ovf dest <- a` (LANG83 PR4): only `-MIN` overflows.
fn handle_i64_neg_ovf(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    checked_i64_op(ctx, instr, true, |a, _| a.checked_neg())
}

fn handle_neg(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let result = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let v = resolve_src(frame, &instr.srcs, 0)?;
        // Negating a float (or an f64-typed op) stays in `f64`; integer neg is
        // width-masked as before.
        if instr.type_hint == "f64" || instr.type_hint == "f32" || matches!(v, Value::Float(_)) {
            let f = v.as_f64().or_else(|| v.as_i64().map(|n| n as f64))
                .ok_or_else(|| VMError::Custom("neg on non-number".into()))?;
            Value::Float(-f)
        } else {
            let a = v.as_i64()
                .ok_or_else(|| VMError::Custom("neg on non-integer".into()))?;
            mask_result(-a, &instr.type_hint, ctx.u8_wrap)
        }
    };
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

// Bitwise -------------------------------------------------------------------

macro_rules! binary_bitwise_handler {
    ($name:ident, $op:tt) => {
        fn $name(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
            let (a, b) = {
                let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
                int_srcs(frame, &instr.srcs)?
            };
            // Mask to the result width so a narrow-typed bitwise op stays in
            // range (`&`/`|`/`^` of in-range operands can't grow, but a typed
            // result is kept canonical for downstream width-sensitive ops).
            let result = mask_result(a $op b, &instr.type_hint, ctx.u8_wrap);
            if let Some(dest) = &instr.dest {
                ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
            }
            Ok(Some(result))
        }
    };
}

binary_bitwise_handler!(handle_and, &);
binary_bitwise_handler!(handle_or,  |);
binary_bitwise_handler!(handle_xor, ^);

fn handle_not(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let a = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        resolve_src(frame, &instr.srcs, 0)?
            .as_i64()
            .ok_or_else(|| VMError::Custom("not on non-integer".into()))?
    };
    // Bitwise NOT is the op that most needs the width mask: `~x` on a `u8`
    // must flip exactly 8 bits (`~0 == 255`, not `-1`).
    let result = mask_result(!a, &instr.type_hint, ctx.u8_wrap);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

fn handle_shl(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (a, n) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        (resolve_src(frame, &instr.srcs, 0)?.as_i64().unwrap_or(0),
         resolve_src(frame, &instr.srcs, 1)?.as_i64().unwrap_or(0))
    };
    // Clamp to 0..63 to prevent a panic in debug mode.  Rust panics on
    // `i64 << n` when n >= 64, and `n as u32` wraps negative n to a huge value.
    let shift = n.clamp(0, 63) as u32;
    // A left shift can push bits past the result width — mask them off so
    // `1u8 << 7` stays `128` and `1u8 << 8` wraps to `0`.
    let result = mask_result(a << shift, &instr.type_hint, ctx.u8_wrap);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

fn handle_shr(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (a, n) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        (resolve_src(frame, &instr.srcs, 0)?.as_i64().unwrap_or(0),
         resolve_src(frame, &instr.srcs, 1)?.as_i64().unwrap_or(0))
    };
    // Same clamp as shl — prevents panic for out-of-range shift amounts.
    let shift = n.clamp(0, 63) as u32;
    // A right shift never grows the value, but mask for consistency so the
    // result stays canonical for its width.
    let result = mask_result(a >> shift, &instr.type_hint, ctx.u8_wrap);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

// Comparisons ---------------------------------------------------------------

macro_rules! int_cmp_handler {
    ($name:ident, $op:tt) => {
        fn $name(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
            // Ordered comparison takes the float track on an f64-typed op (or
            // over float operands), so `real` relational tests (`r < 5.0`) work;
            // otherwise it compares as i64 exactly as before. (`cmp_eq`/`cmp_ne`
            // are handled separately via `Value`'s `PartialEq`, which already
            // compares floats.)
            let result = {
                let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
                if let Some((a, b)) = float_srcs(frame, &instr.srcs, &instr.type_hint)? {
                    Value::Bool(a $op b)
                } else {
                    let (a, b) = int_srcs(frame, &instr.srcs)?;
                    Value::Bool(a $op b)
                }
            };
            if let Some(dest) = &instr.dest {
                ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
            }
            Ok(Some(result))
        }
    };
}

fn handle_cmp_eq(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (a, b) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        (resolve_src(frame, &instr.srcs, 0)?, resolve_src(frame, &instr.srcs, 1)?)
    };
    let result = Value::Bool(a == b);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

fn handle_cmp_ne(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (a, b) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        (resolve_src(frame, &instr.srcs, 0)?, resolve_src(frame, &instr.srcs, 1)?)
    };
    let result = Value::Bool(a != b);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

int_cmp_handler!(handle_cmp_lt, <);
int_cmp_handler!(handle_cmp_le, <=);
int_cmp_handler!(handle_cmp_gt, >);
int_cmp_handler!(handle_cmp_ge, >=);

// Control flow --------------------------------------------------------------

fn handle_label(_ctx: &mut DispatchCtx, _instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    // Labels are no-ops at runtime; they exist only for branch resolution.
    Ok(None)
}

fn find_label_ip(
    fns: &[interpreter_ir::function::IIRFunction],
    fn_name: &str,
    label: &str,
) -> Result<usize, VMError> {
    let fn_ = fns.iter().find(|f| f.name == fn_name)
        .ok_or_else(|| VMError::Custom(format!("function {fn_name:?} not found")))?;
    fn_.label_index(label)
        .ok_or_else(|| VMError::UndefinedLabel {
            label: label.to_string(),
            function: fn_name.to_string(),
        })
}

fn handle_jmp(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (fn_name, label, source_ip) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let label = instr.srcs.first()
            .and_then(|s| s.as_var())
            .ok_or_else(|| VMError::Custom("jmp missing label".into()))?
            .to_string();
        // source_ip is frame.ip - 1 because the dispatch loop already advanced it.
        (frame.fn_name.clone(), label, frame.ip.saturating_sub(1))
    };
    let target = find_label_ip(ctx.module_fns, &fn_name, &label)?;
    // Back-edge detection: unconditional jump to an earlier instruction.
    if target < source_ip {
        ctx.loop_back_edge_counts
            .entry(fn_name)
            .or_default()
            .entry(source_ip)
            .and_modify(|c| *c += 1)
            .or_insert(1);
    }
    ctx.frames.last_mut().unwrap().ip = target;
    Ok(None)
}

fn handle_jmp_if_true(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (fn_name, cond, label, source_ip) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let cond = resolve_src(frame, &instr.srcs, 0)?;
        let label = instr.srcs.get(1)
            .and_then(|s| s.as_var())
            .ok_or_else(|| VMError::Custom("jmp_if_true missing label".into()))?
            .to_string();
        (frame.fn_name.clone(), cond, label, frame.ip.saturating_sub(1))
    };
    let taken = cond.is_truthy();
    // Record branch stats (always-on, O(1) per branch).
    ctx.branch_stats
        .entry(fn_name.clone())
        .or_default()
        .entry(source_ip)
        .or_default()
        .bump(taken);
    if taken {
        let target = find_label_ip(ctx.module_fns, &fn_name, &label)?;
        // Back-edge: taken conditional branch to earlier instruction = loop.
        if target < source_ip {
            ctx.loop_back_edge_counts
                .entry(fn_name)
                .or_default()
                .entry(source_ip)
                .and_modify(|c| *c += 1)
                .or_insert(1);
        }
        ctx.frames.last_mut().unwrap().ip = target;
    }
    Ok(None)
}

fn handle_jmp_if_false(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (fn_name, cond, label, source_ip) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let cond = resolve_src(frame, &instr.srcs, 0)?;
        let label = instr.srcs.get(1)
            .and_then(|s| s.as_var())
            .ok_or_else(|| VMError::Custom("jmp_if_false missing label".into()))?
            .to_string();
        (frame.fn_name.clone(), cond, label, frame.ip.saturating_sub(1))
    };
    let taken = !cond.is_truthy();
    // Record branch stats.
    ctx.branch_stats
        .entry(fn_name.clone())
        .or_default()
        .entry(source_ip)
        .or_default()
        .bump(taken);
    if taken {
        let target = find_label_ip(ctx.module_fns, &fn_name, &label)?;
        // Back-edge: taken conditional branch to earlier instruction = loop.
        if target < source_ip {
            ctx.loop_back_edge_counts
                .entry(fn_name)
                .or_default()
                .entry(source_ip)
                .and_modify(|c| *c += 1)
                .or_insert(1);
        }
        ctx.frames.last_mut().unwrap().ip = target;
    }
    Ok(None)
}

fn handle_ret(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (value, return_dest) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let value = if instr.srcs.is_empty() {
            Value::Null
        } else {
            resolve_src(frame, &instr.srcs, 0)?
        };
        (value, frame.return_dest)
    };
    ctx.frames.pop();
    deliver(ctx, return_dest, &value)?;
    Ok(Some(value))
}

/// Hand a returned value to the caller, now the top frame.
fn deliver(ctx: &mut DispatchCtx, return_dest: Option<usize>, value: &Value) -> Result<(), VMError> {
    if let (Some(dest_idx), Some(caller)) = (return_dest, ctx.frames.last_mut()) {
        // `call` allocated this slot before pushing the callee (see
        // `register_index`), so this never grows the caller — `store_index`
        // is the bounds-safe write, and the one place growth is checked.
        caller.store_index(dest_idx, value.clone())?;
        // A compiled caller keeps its own registers; it is given the value
        // when it is resumed.
        if caller.compiled.is_some() {
            caller.inbox = Some(value.clone());
        }
    }
    Ok(())
}

fn handle_ret_void(ctx: &mut DispatchCtx, _instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    ctx.frames.pop();
    Ok(Some(Value::Null))
}

// Memory --------------------------------------------------------------------

/// Maximum register index.  A negative or huge register index from a
/// user-supplied IIR program must be rejected — `(-1i64) as usize` wraps to
/// `usize::MAX`, making the subsequent `resize(idx + 1, …)` wrap back to 0
/// and then the index access panics.
///
/// It is the last index of a full frame (65,535), tied to
/// `VMFrame::MAX_FRAME_REGISTERS` so the by-index and by-name views of the
/// register file share one limit.
const MAX_REGISTER_IDX: usize = VMFrame::MAX_FRAME_REGISTERS - 1;

/// `mov dest = src` — copy `src`'s value to the named slot `dest`.
///
/// Mirrors the AOT pipeline's `mov_<ty>` typed CIR opcode and the
/// `call_builtin "_move"` form emitted by some frontends.  Frontends
/// that emit `mov` directly (e.g. `dartmouth-basic-iir-compiler`,
/// `oct-iir-compiler`) need this entry point at the interpreted layer
/// too, otherwise the JIT pipeline rejects them with
/// `UnknownOpcode("mov")` before the JIT ever gets a chance to
/// specialise the program.
fn handle_mov(ctx: &mut DispatchCtx<'_>, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let value = {
        let frame = ctx.frames.last()
            .ok_or_else(|| VMError::Custom("no frame".into()))?;
        resolve_src(frame, &instr.srcs, 0)?
    };
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

fn handle_load_reg(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let value = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let raw = resolve_src(frame, &instr.srcs, 0)?.as_i64().unwrap_or(0);
        if raw < 0 || raw as usize > MAX_REGISTER_IDX {
            return Err(VMError::Custom(format!("invalid register index: {raw}")));
        }
        frame.registers.get(raw as usize).cloned().unwrap_or(Value::Null)
    };
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

fn handle_store_reg(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (idx, value) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let raw = resolve_src(frame, &instr.srcs, 0)?.as_i64().unwrap_or(0);
        if raw < 0 || raw as usize > MAX_REGISTER_IDX {
            return Err(VMError::Custom(format!("invalid register index: {raw}")));
        }
        let value = resolve_src(frame, &instr.srcs, 1)?;
        (raw as usize, value)
    };
    // `store_index` grows the file to reach `idx` only within the frame's
    // share of the VM-wide register-slot budget: an index the frame never
    // names still costs memory, and a recursive `store_reg 65535` would
    // otherwise pin 65,536 slots in every frame of the stack.
    ctx.frames.last_mut().unwrap().store_index(idx, value)?;
    Ok(None)
}

fn handle_load_mem(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let addr = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        resolve_src(frame, &instr.srcs, 0)?.as_i64().unwrap_or(0)
    };
    let value = ctx.memory.get(&addr).cloned().unwrap_or(Value::Int(0));
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

fn handle_store_mem(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (addr, value) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let addr = resolve_src(frame, &instr.srcs, 0)?.as_i64().unwrap_or(0);
        let value = resolve_src(frame, &instr.srcs, 1)?;
        (addr, value)
    };
    // Enforce the memory entry cap.  A loop calling store_mem with different
    // addresses can grow the HashMap without bound, eventually OOM-killing the
    // process.  Reject new addresses once the cap is reached.
    if !ctx.memory.contains_key(&addr) && ctx.memory.len() >= ctx.max_memory_entries {
        return Err(VMError::Custom(format!(
            "memory entry limit {} exceeded", ctx.max_memory_entries
        )));
    }
    ctx.memory.insert(addr, value);
    Ok(None)
}

// Module globals (LANG-FULL E6) ---------------------------------------------
//
// `global_load("g") -> %dest` reads the module global named `g`; `global_store
// ("g", %v)` writes it. The name is an `Operand::Str` literal (NOT a register —
// it must never be looked up in the frame), mirroring how the code-gen backends
// carry it. A global that was never stored reads as `Int(0)`, matching the
// zero-initialised `_twig_globals` slots / static fields the other backends use.

/// Extract the string-literal global name at `srcs[idx]`.
fn global_name(instr: &IIRInstr, idx: usize) -> Result<String, VMError> {
    match instr.srcs.get(idx) {
        Some(Operand::Str(s)) => Ok(s.clone()),
        other => Err(VMError::Custom(format!(
            "global op expected a string name at srcs[{idx}], got {other:?}"
        ))),
    }
}

fn handle_global_load(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let name = global_name(instr, 0)?;
    let value = ctx.globals.get(&name).cloned().unwrap_or(Value::Int(0));
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

fn handle_global_store(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let name = global_name(instr, 0)?;
    let value = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        resolve_src(frame, &instr.srcs, 1)?
    };
    ctx.globals.insert(name, value);
    Ok(None)
}

// Strings (LANG-FULL E4) -----------------------------------------------------
//
// A VM string is `Value::Str(Arc<[u8]>)`: bytes, with no encoding (LANG83
// PR5b; it was a UTF-8 `String`). `str_len` returns the byte count and
// `str_index` one unsigned byte; `str_slice` may cut anywhere in range, so
// `str_slice "é", 1, 2` is the lone byte `A9`. Backends are free to use native
// managed strings or length-prefixed buffers, but this is the reference
// behaviour they must match.
//
// LANG83 PR5a: every string failure is a registered trap, never an untyped
// `VMError::Custom`:
//
// | op           | traps when                              | kind            |
// |--------------|-----------------------------------------|-----------------|
// | `str_index`  | not `0 <= i < len`                      | `Trap.Bounds`   |
// | `str_slice`  | not `0 <= a <= b <= len`                | `Trap.Bounds`   |
// | `str_concat` | `len a > ceiling - len b`               | `Trap.Overflow` |
//
// The bounds are checked on the full `i64` (no cast happens before the
// compare), and the ceiling is the module's `str_ceiling()`, carried in
// `DispatchCtx::str_max_bytes`.

/// `true` when `0 <= i < len`, evaluated on the full `i64` (LANG83 PR5a).
///
/// Comparing through `u64` would accept nothing extra, but writing the two
/// halves out keeps the rule readable: a negative index is out of range, and
/// so is any index at or past the length.
fn str_index_in_range(i: i64, len: usize) -> bool {
    i >= 0 && (i as u64) < len as u64
}

/// `true` when `0 <= a <= b <= len` (LANG83 PR5a), on the full `i64`.
fn str_slice_in_range(a: i64, b: i64, len: usize) -> bool {
    a >= 0 && a <= b && (b as u64) <= len as u64
}

/// `true` when `str_concat` of strings of `la` and `lb` bytes would exceed
/// `ceiling`. Written `la > ceiling - lb` so it cannot overflow; an operand
/// already over the ceiling (impossible for validated IR) also reports `true`.
fn str_concat_exceeds(la: usize, lb: usize, ceiling: usize) -> bool {
    lb > ceiling || la > ceiling - lb
}

/// The string operand at `srcs[idx]`: its bytes, shared (an `Arc` clone, not
/// a copy of the bytes).
fn string_src(frame: &VMFrame, srcs: &[Operand], idx: usize, op: &str) -> Result<std::sync::Arc<[u8]>, VMError> {
    match resolve_src(frame, srcs, idx)? {
        Value::Str(s) => Ok(s),
        other => Err(VMError::TypeError {
            expected: "str".into(),
            actual: other.iir_type_name().into(),
            context: op.into(),
        }),
    }
}

fn handle_str_const(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    // A `Str` literal (its UTF-8) or a raw-byte `Bytes` literal (LANG83
    // PR5b): either way the string is exactly those bytes.
    let bytes = instr.srcs.first()
        .and_then(Operand::as_lit_bytes)
        .ok_or_else(|| VMError::Custom(
            "str_const expects srcs[0] to be a string literal (Operand::Str or Operand::Bytes)".into(),
        ))?;
    let value = Value::str(bytes);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

fn handle_str_len(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let len = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        string_src(frame, &instr.srcs, 0, "str_len")?.len() as i64
    };
    let value = Value::Int(len);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

fn handle_str_index(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let byte = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let s = string_src(frame, &instr.srcs, 0, "str_index")?;
        let idx_value = resolve_src(frame, &instr.srcs, 1)?;
        let idx = idx_value
            .as_i64()
            .ok_or_else(|| VMError::TypeError {
                expected: "i64".into(),
                actual: idx_value.iir_type_name().into(),
                context: "str_index".into(),
            })?;
        if !str_index_in_range(idx, s.len()) {
            return Err(trap(interpreter_ir::exception_kind::TRAP_BOUNDS));
        }
        s[idx as usize] as i64
    };
    let value = Value::Int(byte);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

fn handle_str_concat(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let value = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let a = string_src(frame, &instr.srcs, 0, "str_concat")?;
        let b = string_src(frame, &instr.srcs, 1, "str_concat")?;
        // Checked before the allocation, so an over-long result never exists.
        if str_concat_exceeds(a.len(), b.len(), ctx.str_max_bytes) {
            return Err(trap(interpreter_ir::exception_kind::TRAP_OVERFLOW));
        }
        // A fresh string: the operands are shared and never mutated.
        let mut joined = Vec::with_capacity(a.len() + b.len());
        joined.extend_from_slice(&a);
        joined.extend_from_slice(&b);
        Value::str(joined)
    };
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

fn handle_str_slice(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let value = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let s = string_src(frame, &instr.srcs, 0, "str_slice")?;
        let start_value = resolve_src(frame, &instr.srcs, 1)?;
        let end_value = resolve_src(frame, &instr.srcs, 2)?;
        let start = start_value.as_i64().ok_or_else(|| VMError::TypeError {
            expected: "i64".into(),
            actual: start_value.iir_type_name().into(),
            context: "str_slice".into(),
        })?;
        let end = end_value.as_i64().ok_or_else(|| VMError::TypeError {
            expected: "i64".into(),
            actual: end_value.iir_type_name().into(),
            context: "str_slice".into(),
        })?;
        if !str_slice_in_range(start, end, s.len()) {
            return Err(trap(interpreter_ir::exception_kind::TRAP_BOUNDS));
        }
        // LANG83 PR5b: any in-range slice is a string. There used to be a
        // UTF-8 check here ("range does not preserve UTF-8 boundaries"), which
        // refused `str_slice "é", 1, 2` — the byte `A9` the contract defines.
        Value::str(&s[start as usize..end as usize])
    };
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

fn handle_str_eq(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let same = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let a = string_src(frame, &instr.srcs, 0, "str_eq")?;
        let b = string_src(frame, &instr.srcs, 1, "str_eq")?;
        a == b
    };
    let value = Value::Int(if same { 1 } else { 0 });
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

fn handle_str_cmp(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let ordering = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let a = string_src(frame, &instr.srcs, 0, "str_cmp")?;
        let b = string_src(frame, &instr.srcs, 1, "str_cmp")?;
        a.cmp(&b)
    };
    let value = Value::Int(match ordering {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    });
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

// Host byte I/O (LANG83 A3) ------------------------------------------------

/// `dest <- host_read_byte [eof]` — the next input byte, or the end value.
fn handle_host_read_byte(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let end = interpreter_ir::host_ops::read_byte_end_value(instr)
        .map_err(|fault| VMError::Custom(format!("host_read_byte {fault}")))?;
    let byte = ctx.host.read_byte().map_err(VMError::Host)?;
    let value = Value::Int(byte.map_or(end, i64::from));
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().ok_or_else(|| VMError::Custom("no frame".into()))?.assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

/// `host_write_byte v` — one byte out. A non-integer traps `Trap.Type` and an
/// integer outside `0..=255` traps `Trap.Overflow`: nothing is truncated.
fn handle_host_write_byte(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    use interpreter_ir::exception_kind::{TRAP_OVERFLOW, TRAP_TYPE};
    let operand = interpreter_ir::host_ops::write_byte_operand(instr)
        .map_err(|fault| VMError::Custom(format!("host_write_byte {fault}")))?;
    let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
    let value = resolve_operand(frame, operand)?;
    // A `bool` is the integer 0/1 here, as it is in every compiled engine.
    let n = match value {
        Value::Int(n) => n,
        Value::Bool(b) => i64::from(b),
        _ => return Err(trap(TRAP_TYPE)),
    };
    let byte = u8::try_from(n).map_err(|_| trap(TRAP_OVERFLOW))?;
    ctx.host.write_byte(byte).map_err(VMError::Host)?;
    Ok(None)
}

// Byte-tape memory (the shared-IIR byte buffer) ----------------------------
//
// `alloc_bytes` / `load_byte` / `store_byte` are the lowered byte-tape ops that
// `lang-aot::lower_brainfuck_for_aot` rewrites Brainfuck's tape into — the same
// ops every code-gen backend grew (LLVM `@calloc`+`getelementptr`, wasm linear
// memory, JVM `byte[]`, CLR `unsigned int8[]`). The VM implements them over its
// existing flat `memory` address space (the same `HashMap<i64, Value>` that
// `load_mem`/`store_mem` use): a tape cell is the entry at `base + idx`, default
// `Int(0)` (Brainfuck's zero-cell convention). Byte width lives only at the tape
// boundary — `store_byte` masks the value to 8 bits (the cell wrap-around
// `255 + 1 == 0`), `load_byte` returns the masked cell — so the surrounding
// arithmetic stays plain machine-word `Int`. Generic: any frontend that emits
// these ops runs unchanged.

/// `alloc_bytes dest <- size` — allocate a byte tape and bind `dest` to its base
/// address. The base is `0`: each function allocates exactly one tape (the BF
/// frontend emits a single `alloc_bytes`), and the cells live as sparse entries
/// in `memory` keyed by `base + idx`, so nothing is pre-filled — an untouched
/// cell reads `0`. `size` is advisory; the sparse map grows on demand, bounded by
/// `max_memory_entries` (the `store_byte` cap below).
fn handle_alloc_bytes(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let base = Value::Int(0);
    if let Some(dest) = &instr.dest {
        ctx.frames
            .last_mut()
            .ok_or_else(|| VMError::Custom("no frame".into()))?
            .assign(dest, base.clone())?;
    }
    Ok(Some(base))
}

/// `load_byte dest <- base, idx` — read one tape cell, unsigned (0..=255). Reads
/// `memory[base + idx]` (default `Int(0)`) and masks to a byte. The VM analog of
/// wasm `i32.load8_u` / CLR `ldelem.u1` / JVM `baload`+mask / LLVM `load i8`+`zext`.
fn handle_load_byte(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let addr = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let base = resolve_src(frame, &instr.srcs, 0)?.as_i64().unwrap_or(0);
        let idx = resolve_src(frame, &instr.srcs, 1)?.as_i64().unwrap_or(0);
        base.wrapping_add(idx)
    };
    let cell = ctx.memory.get(&addr).and_then(|v| v.as_i64()).unwrap_or(0) & 0xFF;
    let value = Value::Int(cell);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

/// `store_byte base, idx, val` (no dest) — write the low byte of `val` into
/// `memory[base + idx]`. The mask to 8 bits is Brainfuck's cell wrap-around. The
/// VM analog of wasm `i32.store8` / CLR `stelem.i1` / JVM `bastore` / LLVM
/// `trunc i8`+`store`. Reuses `store_mem`'s memory-entry cap.
fn handle_store_byte(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (addr, value) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let base = resolve_src(frame, &instr.srcs, 0)?.as_i64().unwrap_or(0);
        let idx = resolve_src(frame, &instr.srcs, 1)?.as_i64().unwrap_or(0);
        let val = resolve_src(frame, &instr.srcs, 2)?.as_i64().unwrap_or(0) & 0xFF;
        (base.wrapping_add(idx), Value::Int(val))
    };
    // Same cap as `store_mem`: a loop storing to distinct cells could otherwise
    // grow the HashMap without bound and OOM the process.
    if !ctx.memory.contains_key(&addr) && ctx.memory.len() >= ctx.max_memory_entries {
        return Err(VMError::Custom(format!(
            "memory entry limit {} exceeded", ctx.max_memory_entries
        )));
    }
    ctx.memory.insert(addr, value);
    Ok(None)
}

// Arrays (LANG-FULL E5) ------------------------------------------------------
//
// A bounded, indexable aggregate. `alloc_array count` allocates a fresh
// `count`-element array (default-initialised by element type) and binds its
// *handle* — the 0-based index into `ctx.arrays` — to `dest` as an `Int`.
// `array_get`/`array_set` are **bounds-checked**: an out-of-range (or negative)
// index is a `VMError` (the interpreter's analogue of the managed runtimes'
// `IndexOutOfBoundsException` and the native backends' trap). This is the
// representation-agnostic IIR array's reference implementation; see
// `code/specs/lang-full-e5-arrays.md`.

/// `alloc_array dest <- count : array<T>` — allocate a `count`-element array,
/// each element the default for `T` (`f64` → `0.0`, everything else → `0`).
fn handle_alloc_array(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let count = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        resolve_src(frame, &instr.srcs, 0)?.as_i64()
            .ok_or_else(|| VMError::Custom("alloc_array count must be an integer".into()))?
    };
    if count < 0 {
        return Err(VMError::Custom(format!("alloc_array negative count {count}")));
    }
    // Make `max_memory_entries` a true **aggregate** ceiling for array storage,
    // so neither a single huge `alloc_array i64::MAX` nor a loop allocating many
    // arrays can OOM the process. We bound (a) the number of arrays (so an
    // `alloc_array 0` spam loop can't grow the outer Vec unbounded) and (b) the
    // running total of elements across every live array. The sum walks at most
    // `arrays.len()` entries, itself bounded by the cap. (Parallels the byte-tape's
    // `max_memory_entries` guard, generalised across allocations.)
    if ctx.arrays.len() >= ctx.max_memory_entries {
        return Err(VMError::Custom(format!(
            "array count exceeds the {} allocation cap", ctx.max_memory_entries
        )));
    }
    let live_elems: usize = ctx.arrays.iter().map(|a| a.len()).sum();
    if live_elems.saturating_add(count as usize) > ctx.max_memory_entries {
        return Err(VMError::Custom(format!(
            "array length {count} would exceed the {} total-element cap (live: {live_elems})",
            ctx.max_memory_entries
        )));
    }
    // The element default: `f64` arrays zero to `0.0`; integer/other to `Int(0)`.
    let elem = interpreter_ir::opcodes::array_elem_type(&instr.type_hint);
    let default = if elem.as_deref() == Some("f64") || elem.as_deref() == Some("f32") {
        Value::Float(0.0)
    } else {
        Value::Int(0)
    };
    reserve_nil_handle(ctx);
    let handle = ctx.arrays.len() as i64;
    ctx.arrays.push(vec![default; count as usize]);
    let value = Value::Int(handle);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

/// Reserve heap handle `0` as a permanent empty sentinel, so no live object or
/// array is ever handle `0`. The E6d nil sentinel is `const Int(0) : ref<LispyPair>`
/// → `Value::Int(0)`; reserving handle `0` makes it distinguishable from every real
/// cons cell (which now gets a handle ≥ 1), so `is_null` can test `x == Int(0)`
/// exactly. Idempotent — a no-op once index `0` exists. Called from every
/// allocation path (`alloc`, `alloc_array`); a program that allocates nothing pays
/// nothing, and the wasted index-0 `Vec` is empty (no element-cap cost).
fn reserve_nil_handle(ctx: &mut DispatchCtx) {
    if ctx.arrays.is_empty() {
        ctx.arrays.push(Vec::new());
    }
}

/// `is_null d <- x` — `d = (x is nil)`. The E6d list terminator (`null?`,
/// empty list) is the `const Int(0) : ref<LispyPair>` sentinel emitted by the
/// frontend, which `handle_const` yields as plain `Value::Int(0)` (it ignores
/// `type_hint`); every real cons cell is a `Value::HeapRef` from
/// `handle_gc_alloc`, a distinct enum variant, so `x == Int(0)` already
/// separates the two correctly. Nil stored into a field via `gc_field_store`
/// and read back via `gc_field_load` also round-trips as `Value::Int(0)` —
/// the tag-based decode (see [`FIELD_TAG_MASK`]) reads its tag as `000`
/// (plain int), never `111` (heap ref), regardless of the load's type hint.
///
/// The `Value::HeapRef(r) if r.is_null()` arm below is therefore defensive,
/// not currently reachable through any path `dispatch.rs` itself exercises
/// (nothing here ever constructs or stores a null `HeapRef` — `gc_alloc`
/// fails outright rather than returning one) — kept so `is_null` stays
/// correct even if a future caller (a hand-built IIR module, a different
/// frontend) ever produces one directly.
///
/// `Value::Null` — the dynamic nil `dyn_nil` produces (#18470) — is null too.
/// The `Int(0)` arm stays for the frontends that still spell nil
/// `const 0 : ref<LispyPair>`, which is why a Lisp-family module run on this
/// VM asks `dyn_is_nil` instead: there `(null? 0)` must be `#f`, and only the
/// kind-aware test can say so (`iir-builtin-lowering::vm_lisp`).
fn handle_is_null(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let x = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        resolve_src(frame, &instr.srcs, 0)?
    };
    let is_null = match &x {
        Value::Int(0) | Value::Null => true,
        Value::HeapRef(r) => r.is_null(),
        _ => false,
    };
    let result = Value::Bool(is_null);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

/// `box d <- s` / `unbox d <- s` — the **identity** on the generic VM.
///
/// The tagged (native/LLVM: `n<<3`) and structural (WASM/JVM/CLR: `ref.i31` /
/// `Integer`) backends carry a boxed and an unboxed representation of a dynamic
/// value and convert between them; vm-core's `Value` is *already* the dynamic
/// value (an `Int` is the integer, no separate boxed form), so both ops are a
/// register copy — exactly as on the Twig interpreter. E6d union constructors
/// (`emit_union_def`) emit `box` on the tag + fields so `match`'s later read
/// round-trips on the tagged backends; that op reaches the generic VM too, where
/// it is a no-op copy.
fn handle_box(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let v = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        resolve_src(frame, &instr.srcs, 0)?
    };
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, v.clone())?;
    }
    Ok(Some(v))
}

// ---------------------------------------------------------------------------
// GC-managed heap objects — `alloc` / `field_load` / `field_store` / `is_null`
// / `gc_alloc` / `gc_field_load` / `gc_field_store` / `safepoint` / `gc_collect`
// ---------------------------------------------------------------------------
//
// `alloc`/`field_store`/`field_load` are what Twig's compiler actually emits
// for E6d records/unions/closures/cons cells (`twig-ir-compiler`,
// `iir-builtin-lowering::heap`) — they route directly to `handle_gc_alloc`/
// `handle_gc_field_store`/`handle_gc_field_load` below, allocating on the
// same shared `FlatHeap` engine (`ctx.heap`) the native-AOT backends use via
// `gc-core-capi`, just linked directly as a Rust dependency. Only
// `alloc_array`/`array_get`/`array_set` (E5 arrays) still live on the plain,
// never-collected `ctx.arrays` bump arena — a deliberate, separate heap, not
// an oversight (arrays have no analogous "real" collector to reuse yet).
//
// A `gc_alloc`'d object's fields are raw 64-bit words — no NaN-boxing at the
// `FlatHeap` level. A word is either a nested `Value::HeapRef`'s raw address
// or a plain `Value::Int`, disambiguated by a 3-bit tag carried in the word
// itself (see `FIELD_TAG_MASK`'s doc comment) rather than `instr.type_hint`
// — a dynamically-typed lisp field (`ref<any>`) can hold either at the same
// position, so the hint alone can't tell them apart. `Value::Float`/`Bool`/
// `Str` have no representation in this tag scheme and are rejected — no
// Twig lowering pass stores one directly into a record/union/closure field
// on any backend today, so this is pre-existing unsupported territory, not
// a regression.
//
// **(AOT00-T10) Objects here are allocated under a TAGGED kind, not kind 0.**
// A field here holds a *tagged word*, not always a boxed reference (the
// comment above this one explains the tag scheme) — a raw `Value::Int` is a
// completely legitimate thing to store in, say, a cons cell's car/cdr. This
// was investigated and found to make a naive `{0,8}`-style *boxed* kind
// registration (mirroring native-AOT's `__dyn_pair_new`, via `register_kind`)
// UNSOUND during AOT00-T9 PR-5 follow-up scouting: marking tolerates a
// look-alike int fine (`mark_word` tag-strips and validates against
// `find_header` — safe over-approximation), but *compaction* does not —
// `fixup_ref_fields`'s `forwarded()` rewrites a precise field's bits whenever
// they match a key in the `forward` map of relocated addresses, with no way
// under boxed mode to tell "this word is really a reference" from "this word
// is really an int that coincidentally matches" (see lessons.md "vm-core kind
// registration soundness note" for the full original trace).
//
// AOT00-T10 closes this properly instead of routing around it: `gc-core`
// gained a second, **tagged** field-encoding mode
// (`FlatHeap::register_tagged_kind`) that trusts a slot's own low 3 bits
// exactly — a reference *iff* the tag equals `NAN_BOX_REF_TAG`, provably not
// one otherwise — which is exactly the ground truth `handle_gc_field_store`
// already computes for every store. `VMCore::new()` registers `pair_kind`
// against this mode for the default 2-field shape (see that field's own doc);
// `handle_gc_alloc` below uses it whenever `bytes == 16`. This makes
// `gc_alloc`'d pairs genuinely **movable** for the first time:
// `classify_mobility`'s `movable = precise ∧ ¬pinned ∧ kind≠0` rule no longer
// pins them, so `collect_compacting`/`collect_minor_compacting` (AOT00-T9
// PR-5's pacing) actually relocate them, not just degrade to non-moving.
// One shared `gc-core` mechanism serves both native-AOT's boxed kinds and
// vm-core's tagged ones — see `code/specs/AOT00-T10-tagged-field-kinds.md`.

/// `gc_alloc [<size_bytes>] -> dest` — allocate a GC-managed heap object on
/// the shared `FlatHeap` collector, returning a `Value::HeapRef`. Also the
/// handler for the `alloc` opcode string Twig's compiler actually emits
/// (every `alloc` emission site in `twig-ir-compiler`/`iir-builtin-lowering`
/// passes zero operands with `type_hint = "ref<LispyPair>"`, i.e. always the
/// no-operand/16-byte default below — a like-for-like swap from the old
/// never-collected `ctx.arrays`-backed allocator).
///
/// `srcs[0]` is an optional compile-time byte count; defaults to 16 (two
/// 8-byte words, matching the native backends' default pair size). Traced,
/// reclaimed, and — once a `safepoint` runs a compacting cycle — relocated
/// by the real collector. **(AOT00-T10)** The default 16-byte shape is traced
/// *precisely* (via `ctx.pair_kind`, a tagged kind — see `VMCore::pair_kind`'s
/// own doc) and is genuinely movable; any other `bytes` value falls back to
/// kind 0 (conservative, always sound, just not movable).
fn handle_gc_alloc(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let bytes = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        match instr.srcs.first() {
            Some(_) => resolve_src(frame, &instr.srcs, 0)?.as_i64().ok_or_else(|| {
                VMError::Custom("gc_alloc size must be an integer".into())
            })?,
            None => 16,
        }
    };
    if bytes <= 0 {
        return Err(VMError::Custom(format!("gc_alloc size must be positive, got {bytes}")));
    }
    // Two aggregate ceilings, mirroring the two `handle_alloc`/`handle_alloc_array`
    // used to enforce against `ctx.arrays.len()`/total element count:
    //
    // 1. Live *object count* — so `gc_field_load`/`gc_field_store`'s bounds
    //    check (`FlatHeap::payload_size_at_base`, O(live object count)) can't be
    //    driven arbitrarily high: without this cap, N allocations followed
    //    by M field accesses against the oldest one would cost O(N*M)
    //    wall-clock time while an instruction budget (`max_instructions`)
    //    only charges O(N+M) — a quadratic blowup a security review flagged.
    //    See `VMCore::gc_object_count`'s doc comment for the full argument.
    // 2. Live *byte total* — a security review of this reroute found that,
    //    unlike `handle_alloc`'s old total-word ceiling, nothing bounded a
    //    *single* allocation's `bytes` operand: a handful of allocations
    //    each requesting gigabytes would pass the count cap outright.
    //    `max_memory_entries` is a count, not naturally a byte quantity (its
    //    default, 1_000_000, would make an unscaled reuse either far too
    //    small or an arbitrary multiple), so this is its own dedicated field
    //    — see `VMCore::max_gc_heap_bytes`.
    if *ctx.gc_object_count >= ctx.max_memory_entries {
        return Err(VMError::Custom(format!(
            "gc_alloc count exceeds the {} live-object cap", ctx.max_memory_entries
        )));
    }
    let live_bytes = ctx.heap.live_bytes();
    if live_bytes.saturating_add(bytes as usize) > ctx.max_gc_heap_bytes {
        return Err(VMError::Custom(format!(
            "gc_alloc of {bytes} bytes would exceed the {}-byte total cap (live: {live_bytes})",
            ctx.max_gc_heap_bytes
        )));
    }
    // (AOT00-T10) `ctx.pair_kind` is only sound for exactly the 2-field {0,8} shape
    // it was registered against (see `VMCore::pair_kind`'s own doc) — every current
    // `alloc`/`gc_alloc` emission site passes zero operands (always the 16-byte
    // default below), but this op's own `bytes` operand is still general-purpose,
    // so any other size falls back to kind 0: unconditionally sound (`FlatHeap`'s
    // "unregistered kind falls back to conservative" invariant), just less precise.
    let kind = if bytes == 16 { ctx.pair_kind } else { 0 };
    let ptr = ctx.heap.alloc(bytes as usize, kind);
    if ptr.is_null() {
        return Err(VMError::Custom("gc_alloc: allocation failed".into()));
    }
    *ctx.gc_object_count += 1;
    let value = Value::HeapRef(gc_core::HeapRef::new(ptr as usize));
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

/// A dynamically-typed Twig lisp field (`ref<any>` — a cons cell's car/cdr,
/// which can hold either a nested pair or a plain integer depending on
/// runtime data) cannot be decoded from `instr.type_hint` alone: the hint
/// reflects the *static* field type, which for a genuinely polymorphic field
/// is exactly "could be anything" — not evidence of what a specific word
/// actually holds. So the raw word itself carries a 3-bit tag in its low
/// bits, decided at store time from the real `Value` and read back at load
/// time regardless of what the load's type_hint says — the same shape
/// `iir-builtin-lowering::dyn_repr`'s NaN-boxing convention uses for the
/// native/LLVM backends (`n << 3` for an int, low bits `111` for a pointer).
/// `FlatHeap::alloc` guarantees a 16-byte-aligned payload — 4 low bits free —
/// so a `HeapRef`'s address always has its low 3 bits clear, making tag
/// `0b111` unambiguous.
///
/// **(AOT00-T10)** This is the *exact* tag convention `gc_core::FlatHeap::
/// register_tagged_kind` trusts — `VMCore::new()` registers `pair_kind`
/// against it (see that field's own doc), so these local constants are
/// derived from `gc_core`'s own canonical `NAN_BOX_*` constants rather than
/// independent literals: one tag convention, defined once, not two that
/// could silently drift apart.
const FIELD_TAG_BITS: u32 = gc_core::NAN_BOX_TAG_BITS;
const FIELD_TAG_MASK: i64 = gc_core::NAN_BOX_TAG_MASK as i64;
const FIELD_TAG_HEAP_REF: i64 = gc_core::NAN_BOX_REF_TAG as i64;

// ── The scalar field words besides integers (#18470) ─────────────────────────
//
// A field used to hold only an `Int` (tag `000`) or a `HeapRef` (tag `111`), so
// `(cons #t '())`, a list of symbols and a closure capturing `#f` all stopped
// with "unsupported value kind", and nil — which was `Int(0)` — came back from a
// field as the integer 0. The dynamic kinds now get the words the tagged-word
// backends already give them (LANG83 PR7f `dyn_tag`; LANG85 §1.1), so one value
// has one spelling whether it sits in a register or in a cell:
//
// | `Value`       | field word            | tag   | `dyn_tag` |
// |---------------|-----------------------|-------|-----------|
// | `Int(n)`      | `n << 3`              | `000` | 0         |
// | `Null` (nil)  | `1`                   | `001` | 1         |
// | `Symbol(id)`  | `(id << 32) \| 0b010` | `010` | 2         |
// | `Bool(false)` | `3`                   | `011` | 3         |
// | `Bool(true)`  | `5`                   | `101` | 5         |
// | `HeapRef(p)`  | `p \| 0b111`          | `111` | 7         |
//
// None of the new words has tag `111`, so `gc-core`'s tagged kind still sees
// exactly the `HeapRef`s as references: the collector's view is unchanged.
// `Float` and `Str` still have no word (they would need a boxed cell of their
// own) and are still refused.
const FIELD_WORD_NIL: i64 = 0b001;
const FIELD_WORD_FALSE: i64 = 0b011;
const FIELD_WORD_TRUE: i64 = 0b101;
const FIELD_TAG_SYMBOL: i64 = 0b010;

/// Encode a symbol id as its field word: the id in the high 32 bits, tag `010`.
fn symbol_field_word(id: u32) -> i64 {
    (((id as u64) << 32) as i64) | FIELD_TAG_SYMBOL
}

/// Decode one stored field word back into the [`Value`] it was written from —
/// the inverse of [`handle_gc_field_store`]'s encoding table above.
///
/// A word no store produces (tag `100` or `110`, or a nil / boolean / symbol
/// tag on bits that are not exactly that value's word) is refused rather than
/// guessed at: the only way to build one is to write the payload behind the
/// VM's back.
fn decode_field_word(word: i64) -> Result<Value, VMError> {
    let value = match word & FIELD_TAG_MASK {
        0b000 => Value::Int(word >> FIELD_TAG_BITS),
        FIELD_TAG_HEAP_REF => Value::HeapRef(gc_core::HeapRef::new((word & !FIELD_TAG_MASK) as usize)),
        _ if word == FIELD_WORD_NIL => Value::Null,
        _ if word == FIELD_WORD_FALSE => Value::Bool(false),
        _ if word == FIELD_WORD_TRUE => Value::Bool(true),
        _ if word & 0xFFFF_FFFF == FIELD_TAG_SYMBOL => Value::Symbol(((word as u64) >> 32) as u32),
        tag => {
            return Err(VMError::Custom(format!(
                "gc_field_load: malformed field word (tag {tag:#05b}) — no store writes this shape"
            )))
        }
    };
    Ok(value)
}

/// Validate a `gc_field_load`/`gc_field_store` access and return the byte
/// offset of word `idx` within `obj`'s payload.
///
/// Both handlers go through here, so the rule lives in one place: the access
/// `obj + idx*8 .. obj + idx*8 + 8` is allowed only if it lies wholly inside
/// the live heap block that **starts at** `obj`.
///
/// Why "starts at" matters (issue #18471). `FlatHeap` finds a block from an
/// address by asking which block's payload range contains it, and that range
/// includes every interior address and the one-past-the-end address too — a
/// conservative collector must keep an object alive through *any* pointer
/// into it. So `payload_size(obj)` for an interior `obj` returns the size of
/// the whole block, not the bytes left from `obj` to the end:
///
/// ```text
///   32-byte block at P:   [ w0 | w1 | w2 | w3 ]
///                           P    P+8  P+16 P+24  P+32
///
///   obj = P      payload_size = 32   idx 0..=3 → P .. P+32        ✓
///   obj = P+16   payload_size = 32   idx 0..=3 → P+16 .. P+48     ✗ 16 bytes past the end
///   obj = P+32   payload_size = 32   idx 0..=3 → P+32 .. P+64     ✗ entirely past the end
/// ```
///
/// `FlatHeap::payload_size_at_base` answers only for the exact base, and
/// `None` for everything else — null, a non-heap address, a freed block, an
/// interior address, one-past-the-end — so a single check here rejects all of
/// them before any memory is touched. No IIR op produces a non-base `HeapRef`
/// today, but a host can pass any `Value::HeapRef` it likes through
/// `VMCore::execute`'s arguments, and a future op could do pointer
/// arithmetic; neither may turn into a heap read or write out of bounds.
///
/// The checks run in this order; the first that fails decides the trap:
///
/// | step | condition                                  | trap on failure            |
/// |------|--------------------------------------------|----------------------------|
/// | 1    | `idx >= 0` and `idx` fits in a `usize`     | negative / too-large index |
/// | 2    | `obj` is exactly a live block's base       | not the base address       |
/// | 3    | `idx*8 + 8 <= size`                        | out of bounds              |
///
/// The not-a-base trap deliberately does **not** print `obj`'s address: VM
/// errors can reach whoever supplied the program or the host arguments, and a
/// heap address is exactly the kind of layout detail that helps an attacker
/// aim a later bug. The op name and the reason are enough to debug with.
///
/// Cost: one O(live objects) walk of the block list, the same as the
/// `payload_size` lookup it replaces (and bounded the same way, by
/// `max_memory_entries` — see `handle_gc_alloc`).
fn checked_field_offset(
    heap: &gc_core::FlatHeap,
    op: &str,
    obj: gc_core::HeapRef,
    idx: i64,
) -> Result<usize, VMError> {
    if idx < 0 {
        return Err(VMError::Custom(format!("{op}: negative index {idx}")));
    }
    // `idx as usize` would silently truncate on a 32-bit target (wasm32, for
    // one): `idx = 1 << 32` would become word 0 and pass the bounds check as a
    // different field than the program asked for. `try_from` refuses instead.
    // On 64-bit targets every non-negative `i64` fits, so this never fires there.
    let idx_words = usize::try_from(idx).map_err(|_| {
        VMError::Custom(format!("{op}: index {idx} does not fit in this target's address width"))
    })?;
    let size = heap.payload_size_at_base(obj.addr()).ok_or_else(|| {
        VMError::Custom(format!(
            "{op}: HeapRef is not the base address of a live heap object \
             (null, freed, foreign, or pointing inside or past the end of an object)"
        ))
    })?;
    let byte_off = idx_words.saturating_mul(8);
    if byte_off.saturating_add(8) > size {
        return Err(VMError::Custom(format!(
            "{op}: index {idx} out of bounds for a {size}-byte object"
        )));
    }
    Ok(byte_off)
}

/// `gc_field_load dest <- obj, idx` — read the `idx`-th 8-byte word from a
/// `gc_alloc`'d object's payload.
///
/// Bounds-checked against the object's *actual* allocated size, resolved by
/// [`checked_field_offset`] (see there for the full argument). Three checks,
/// in order, all before any memory is touched:
///
/// 1. `idx` must be non-negative and fit in a `usize`.
/// 2. `obj` must be **exactly the base address** of a live `FlatHeap` block
///    (`FlatHeap::payload_size_at_base`). Null, a garbage address, a freed
///    block, an address *inside* a block and the address one past a block's
///    end all trap here.
/// 3. Word `idx` must fit: `idx*8 + 8 <= size`.
///
/// Check 2 is what makes check 3 mean anything (issue #18471): `size` is
/// measured from the block's base, so it bounds `obj + idx*8` only when `obj`
/// *is* that base.
///
/// Decoded purely from the word's own tag bits (see [`FIELD_TAG_MASK`]),
/// never from `instr.type_hint` — a field's *declared* type ("ref<any>")
/// doesn't reveal what a specific stored word actually is. Tag `111` →
/// `HeapRef` (address = word with the tag bits cleared); tag `000` → `Int`
/// (value = word arithmetic-shifted right, restoring the sign); the words
/// `1`, `3`, `5` and tag `010` → nil, `#f`, `#t` and a symbol
/// ([`decode_field_word`], #18470). A freshly `gc_alloc`'d object is
/// zero-initialized, which decodes as `Int(0)` — the same default `alloc`'s
/// old `ctx.arrays`-backed implementation used. Must mirror
/// [`handle_gc_field_store`]'s encoding exactly.
fn handle_gc_field_load(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (obj, idx) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let o = resolve_src(frame, &instr.srcs, 0)?.as_heap_ref()
            .ok_or_else(|| VMError::Custom("gc_field_load: obj must be a heap ref".into()))?;
        let i = resolve_src(frame, &instr.srcs, 1)?.as_i64()
            .ok_or_else(|| VMError::Custom("gc_field_load: index must be an integer".into()))?;
        (o, i)
    };
    let byte_off = checked_field_offset(ctx.heap, "gc_field_load", obj, idx)?;
    // SAFETY: `checked_field_offset` proved `obj` is the base of a live block
    // whose payload is at least `byte_off + 8` bytes long, so this read stays
    // within the allocation `ctx.heap.alloc` returned for `obj`.
    let word = unsafe { std::ptr::read_unaligned((obj.addr() + byte_off) as *const i64) };
    let value = decode_field_word(word)?;
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

/// `gc_field_store obj, idx, val` (no dest) — write the `idx`-th 8-byte word
/// of a `gc_alloc`'d object's payload.
///
/// `val` must be `Value::HeapRef` (tagged `111`, stores the address with the
/// generational write barrier run, [`gc_core::FlatHeap::write_barrier`] — the
/// object graph must stay barrier-correct for `collect_minor` to be sound)
/// or `Value::Int` (tagged `000`, shifted left 3 bits — see
/// [`FIELD_TAG_MASK`]'s doc comment for why a stored word needs a tag at
/// all). Shifting costs 3 bits of integer range (values outside
/// `[i64::MIN >> 3, i64::MAX >> 3]` are rejected rather than silently
/// truncated) — the same tradeoff `dyn_repr`'s NaN-boxing already accepts
/// for the native backends' lisp integers, so this is parity, not a new
/// limitation. `Value::Null`, `Value::Bool` and `Value::Symbol` are stored as
/// their tagged words (`1`, `3` / `5`, `(id << 32) | 010`; #18470), so a
/// list of booleans or symbols, and a closure that captures `#f`, work.
/// `Value::Float`/`Value::Str` are rejected: neither fits this tag scheme
/// without its own boxed heap allocation.
fn handle_gc_field_store(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (obj, idx, val) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let o = resolve_src(frame, &instr.srcs, 0)?.as_heap_ref()
            .ok_or_else(|| VMError::Custom("gc_field_store: obj must be a heap ref".into()))?;
        let i = resolve_src(frame, &instr.srcs, 1)?.as_i64()
            .ok_or_else(|| VMError::Custom("gc_field_store: index must be an integer".into()))?;
        let v = resolve_src(frame, &instr.srcs, 2)?;
        (o, i, v)
    };
    let byte_off = checked_field_offset(ctx.heap, "gc_field_store", obj, idx)?;
    let word: i64 = match &val {
        Value::HeapRef(r) => {
            // `FlatHeap::alloc` guarantees a 16-byte-aligned payload, so a real
            // address's low 3 bits are always clear and OR-ing in the tag never
            // loses address bits (`HeapRef::NULL`, address 0, satisfies this
            // trivially too). A real runtime check, not `debug_assert!` — this
            // is a cross-crate invariant vm-core takes on faith from gc-core;
            // a future gc-core change weakening it must fail loudly here, not
            // silently corrupt an address in release builds where a
            // debug-only assert would have compiled out.
            if r.addr() & (FIELD_TAG_MASK as usize) != 0 {
                return Err(VMError::Custom(format!(
                    "gc_field_store: HeapRef address {:#x} is not tag-aligned \
                     (FlatHeap's 16-byte alignment guarantee must hold)",
                    r.addr()
                )));
            }
            (r.addr() as i64) | FIELD_TAG_HEAP_REF
        }
        Value::Int(n) => {
            let shifted = n.wrapping_shl(FIELD_TAG_BITS);
            if shifted >> FIELD_TAG_BITS != *n {
                return Err(VMError::Custom(format!(
                    "gc_field_store: integer {n} out of range for a dynamically-typed \
                     GC field (fits values in [{}, {}])",
                    i64::MIN >> FIELD_TAG_BITS, i64::MAX >> FIELD_TAG_BITS
                )));
            }
            shifted
        }
        // #18470: the dynamic scalars get their tagged-word spellings (the
        // table above `decode_field_word`), so nil, the booleans and symbols
        // round-trip through a cell as themselves.
        Value::Null => FIELD_WORD_NIL,
        Value::Bool(false) => FIELD_WORD_FALSE,
        Value::Bool(true) => FIELD_WORD_TRUE,
        Value::Symbol(id) => symbol_field_word(*id),
        other => return Err(VMError::Custom(format!(
            "gc_field_store: unsupported value kind {other:?} — only heap refs, \
             integers, nil, booleans and symbols can be stored in a raw GC field"
        ))),
    };
    let field_addr = obj.addr() + byte_off;
    // (AOT00-T10) A `pair_kind`-tagged object's soundness depends entirely on this
    // tag convention holding for every word ever written to it — a mismatch here
    // is exactly the kind of type confusion `register_tagged_kind` trusts never
    // happens. Catch a regression the moment it's introduced (a future edit to the
    // match arms above that stops applying the tag correctly) rather than letting
    // it surface later as silent corruption during a compacting collection.
    debug_assert_eq!(
        word & FIELD_TAG_MASK == FIELD_TAG_HEAP_REF,
        matches!(val, Value::HeapRef(_)),
        "gc_field_store: tagged word must carry FIELD_TAG_HEAP_REF iff the stored \
         value is a HeapRef — a mismatch here means a future GC compaction could \
         misinterpret a scalar as a movable pointer, or fail to relocate a real one"
    );
    // SAFETY: `checked_field_offset` proved `obj` is the base of a live block
    // whose payload is at least `byte_off + 8` bytes long.
    unsafe {
        std::ptr::write_unaligned(field_addr as *mut i64, word);
    }
    if let Value::HeapRef(child) = &val {
        // SAFETY: `obj.addr()` is the *base* payload address of the live
        // object we just wrote into (`checked_field_offset` refused anything
        // else), so the 32 bytes before it really are its header, which is
        // what `write_barrier` reads. It never dereferences `child`.
        unsafe {
            ctx.heap.write_barrier(obj.addr(), child.addr());
        }
    }
    Ok(None)
}

/// Push the interior-address root slot for `v` into `roots`, if `v` is a
/// `Value::HeapRef`. The pushed address is `v`'s own storage location's
/// interior word — `HeapRef::as_mut_ptr` — so a compacting collection's
/// root-slot rewrite updates `v` itself in place.
fn push_heap_ref_root(v: &mut Value, roots: &mut Vec<usize>) {
    if let Value::HeapRef(r) = v {
        roots.push(r.as_mut_ptr() as usize);
    }
}

/// [`push_heap_ref_root`] over a slice — one frame's register file, or one
/// array's elements.
fn push_heap_ref_roots(values: &mut [Value], roots: &mut Vec<usize>) {
    for v in values.iter_mut() {
        push_heap_ref_root(v, roots);
    }
}

/// Build vm-core's own **precise** root set — every live `Value::HeapRef`
/// vm-core itself can see: every register across every active frame, every
/// global, every `memory` slot, and every array element.
///
/// No conservative stack scan, unlike the native-AOT `gc-core-capi` path: an
/// interpreter already knows exactly where every reference lives, so there
/// is nothing to scan conservatively.
fn build_roots(ctx: &mut DispatchCtx) -> Vec<usize> {
    let mut roots: Vec<usize> = Vec::new();
    for frame in ctx.frames.iter_mut() {
        push_heap_ref_roots(&mut frame.registers, &mut roots);
    }
    for v in ctx.globals.values_mut() {
        push_heap_ref_root(v, &mut roots);
    }
    for v in ctx.memory.values_mut() {
        push_heap_ref_root(v, &mut roots);
    }
    for arr in ctx.arrays.iter_mut() {
        push_heap_ref_roots(arr, &mut roots);
    }
    roots
}

/// Run one **non-moving** `collect_mixed` cycle on `ctx.heap`, unconditionally,
/// rooted at [`build_roots`]. The explicit-request path (`gc_collect`); see
/// [`run_safepoint`] for the paced, possibly-compacting alternative.
fn collect_now(ctx: &mut DispatchCtx) {
    let roots = build_roots(ctx);
    // SAFETY: every collected address is the interior field of a live
    // Value::HeapRef owned by frames/globals/memory/arrays, all reachable
    // through `ctx` for the duration of this call, so they stay valid and
    // exclusively-writable across the collection.
    let stats = unsafe { ctx.heap.collect_mixed(&roots, &[]) };
    // Keep gc_object_count (the aggregate-cap input for handle_gc_alloc)
    // accurate: a relocated survivor under a future compacting collect is
    // not `freed`, so it correctly stays counted; only genuinely-dead
    // objects decrement it.
    *ctx.gc_object_count = ctx.gc_object_count.saturating_sub(stats.freed);
}

/// Collect on `ctx.heap` only if its threshold says a collection is due —
/// the **paced** policy the explicit `safepoint` opcode and the dispatch
/// loop's periodic automatic check (`AUTO_SAFEPOINT_INTERVAL`) both use, so
/// a long-running loop with no explicit `safepoint` still gets collected
/// under allocation pressure without collecting on every single tick.
///
/// When due, further upgrades to a **minor** (young-generation-only) cycle
/// whenever `ctx.heap.should_collect_minor()` says the survival-ratio signal
/// warrants it — itself further upgraded to a **moving** minor cycle
/// (`collect_minor_compacting`) whenever `ctx.heap.should_compact_minor()`
/// also fires (AOT00-T9 §5, PR-5) — or a **compacting** cycle whenever
/// `ctx.heap.should_compact()` says fragmentation warrants it — the same
/// shared policy `gc-core-capi`'s `__gc_safepoint` consults (minor scope
/// checked first, matching `AdaptivePolicy`'s own priority order for that
/// choice; moving-vs-plain decided independently within whichever scope
/// won, per `should_compact_minor`'s own doc for why that's not another
/// rung of the same priority ladder), so the two automatic-collection call
/// sites can't drift apart. `VMCore::new()` attests `set_auto_minor(true)`
/// once at construction (vm-core's `handle_gc_field_store` calls the
/// generational write barrier on every store, so `should_collect_minor` is
/// sound to honor here — see that attestation's own doc comment; the same
/// attestation flag now also gates the moving-minor branch, which carries a
/// *strictly stronger* barrier-fidelity requirement per
/// `collect_minor_compacting`'s own Safety doc — vm-core's every-store
/// coverage meets that bar too, since it barriers unconditionally, not just
/// "most" stores). `collect_compacting`'s root-slot rewrite (see
/// `gc_core::HeapRef::as_mut_ptr`) transparently updates every
/// `Value::HeapRef` in `build_roots`' root set in place, so vm-core needs no
/// fixup logic of its own beyond passing the same roots;
/// `collect_minor_compacting` shares that same root-rewrite mechanism (the
/// moving-minor analogue), and `collect_minor_mixed` never relocates, so no
/// rewrite applies there either.
fn run_safepoint(ctx: &mut DispatchCtx) {
    if !ctx.heap.should_collect() {
        return;
    }
    let roots = build_roots(ctx);
    // SAFETY: same argument as `collect_now` — every address is the interior
    // field of a live Value::HeapRef reachable through `ctx` for the
    // duration of this call.
    let stats = unsafe {
        if ctx.heap.should_collect_minor() {
            if ctx.heap.should_compact_minor() {
                ctx.heap.collect_minor_compacting(&roots, &[])
            } else {
                ctx.heap.collect_minor_mixed(&roots, &[])
            }
        } else if ctx.heap.should_compact() {
            ctx.heap.collect_compacting(&roots, &[])
        } else {
            ctx.heap.collect_mixed(&roots, &[])
        }
    };
    // See collect_now's identical comment: only genuinely-dead objects
    // decrement the aggregate-cap counter; a compacted survivor stays counted.
    *ctx.gc_object_count = ctx.gc_object_count.saturating_sub(stats.freed);
}

/// `safepoint` (no operands, no dest) — a **paced** collection point: only
/// collects if `ctx.heap` is over threshold. See [`run_safepoint`].
fn handle_safepoint(ctx: &mut DispatchCtx, _instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    run_safepoint(ctx);
    Ok(None)
}

/// `gc_collect` (no operands, no dest) — an **unconditional** collection,
/// regardless of `ctx.heap`'s threshold. The explicit-request counterpart to
/// the paced `safepoint` op, mirroring `gc-core-capi`'s own split between
/// its paced `__gc_safepoint` and its unconditional `__gc_collect_precise` /
/// `__gc_collect_compacting` builtins — a program (or a test) that wants a
/// guaranteed collection point calls this instead of allocating enough
/// garbage to cross the threshold incidentally.
fn handle_gc_collect(ctx: &mut DispatchCtx, _instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    collect_now(ctx);
    Ok(None)
}

/// `array_len dest <- arr` — the element count of array `arr`.
fn handle_array_len(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let handle = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        resolve_src(frame, &instr.srcs, 0)?.as_i64()
            .ok_or_else(|| VMError::Custom("array_len: arr handle must be an integer".into()))?
    };
    let arr = array_ref(ctx, handle)?;
    let value = Value::Int(arr.len() as i64);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

/// `array_get dest <- arr, idx` — bounds-checked load `dest = arr[idx]`.
fn handle_array_get(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (handle, idx) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let h = resolve_src(frame, &instr.srcs, 0)?.as_i64()
            .ok_or_else(|| VMError::Custom("array_get: arr handle must be an integer".into()))?;
        let i = resolve_src(frame, &instr.srcs, 1)?.as_i64()
            .ok_or_else(|| VMError::Custom("array_get: index must be an integer".into()))?;
        (h, i)
    };
    let arr = array_ref(ctx, handle)?;
    let value = bounds_checked(arr, idx, "array_get")?.clone();
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

/// `array_set arr, idx, val` (no dest) — bounds-checked store `arr[idx] = val`.
fn handle_array_set(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (handle, idx, val) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let h = resolve_src(frame, &instr.srcs, 0)?.as_i64()
            .ok_or_else(|| VMError::Custom("array_set: arr handle must be an integer".into()))?;
        let i = resolve_src(frame, &instr.srcs, 1)?.as_i64()
            .ok_or_else(|| VMError::Custom("array_set: index must be an integer".into()))?;
        let v = resolve_src(frame, &instr.srcs, 2)?;
        (h, i, v)
    };
    // Bounds-check before mutating.
    {
        let arr = array_ref(ctx, handle)?;
        bounds_checked(arr, idx, "array_set")?;
    }
    ctx.arrays[handle as usize][idx as usize] = val;
    Ok(None)
}

/// Resolve an array handle to its backing `Vec`, or a clean error.
fn array_ref<'c>(ctx: &'c DispatchCtx, handle: i64) -> Result<&'c Vec<Value>, VMError> {
    if handle < 0 {
        return Err(VMError::Custom(format!("invalid array handle {handle}")));
    }
    ctx.arrays.get(handle as usize)
        .ok_or_else(|| VMError::Custom(format!("invalid array handle {handle}")))
}

/// Range-check `idx` against `arr` and return the element reference, or a trap.
fn bounds_checked<'c>(arr: &'c [Value], idx: i64, op: &str) -> Result<&'c Value, VMError> {
    if idx < 0 || idx as usize >= arr.len() {
        return Err(VMError::Custom(format!(
            "{op}: index {idx} out of bounds for array of length {}", arr.len()
        )));
    }
    Ok(&arr[idx as usize])
}

// Function calls ------------------------------------------------------------

/// Handle a `call fn_name arg1 arg2 …` instruction.
///
/// JIT handlers in the `jit_handlers` map take priority over interpreted
/// execution.  The `jit_handlers` map is passed as a separate reference so
/// we can call the handler while also mutating `ctx`.
fn handle_call(
    ctx: &mut DispatchCtx,
    jit_handlers: &JitHandlerMap,
    instr: &IIRInstr,
) -> Result<Option<Value>, VMError> {
    // Step 1: Extract everything we need from the current frame BEFORE any other
    // borrows.  This releases the frame borrow so we can mutate ctx later.
    let (fn_name, args, dest_name) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let fn_name = instr.srcs.first()
            .and_then(|s| s.as_var())
            .ok_or_else(|| VMError::Custom("call missing function name".into()))?
            .to_string();
        let args: Vec<Value> = instr.srcs[1..].iter()
            .map(|s| resolve_operand(frame, s))
            .collect::<Result<_, _>>()?;
        let dest_name = instr.dest.clone();
        (fn_name, args, dest_name)
    }; // frame borrow released here

    perform_call(ctx, jit_handlers, fn_name, args, dest_name)
}

/// The call itself, shared by an interpreted `call` and a compiled frame's
/// [`CompiledStep::Call`], so both tiers make calls identically.
fn perform_call(
    ctx: &mut DispatchCtx,
    jit_handlers: &JitHandlerMap,
    fn_name: String,
    args: Vec<Value>,
    dest_name: Option<String>,
) -> Result<Option<Value>, VMError> {
    // Step 2: JIT handler takes priority.
    if let Some(handler) = jit_handlers.get(&fn_name) {
        // jit_handlers borrow is a SEPARATE reference — no conflict with ctx.
        //
        // The handler is fallible: a compiled callee that traps (or divides by
        // zero, or runs out of fuel) returns `Err`, and `?` stops the caller
        // right here — the destination is never assigned and the caller's next
        // instruction never runs.  This is the fail-closed contract.
        let mut cx = CompiledContext { host: ctx.host, globals: ctx.globals, meter: None };
        match handler(&mut cx, &args) {
            // Nothing ran: this call's arguments are not ones the compiled
            // code can carry, so it takes the interpreter path below.
            Err(VMError::CompiledHandlerDeclined) => {}
            result => {
                *ctx.metrics_jit_hits += 1;
                let result = result?;
                if let Some(dest) = &dest_name {
                    let caller = ctx.frames.last_mut().unwrap();
                    caller.assign(dest, result.clone())?;
                    if caller.compiled.is_some() {
                        caller.inbox = Some(result.clone());
                    }
                }
                return Ok(Some(result));
            }
        }
    }

    // Step 3: Interpreter path.
    let callee_idx = ctx.module_fns.iter().position(|f| f.name == fn_name)
        .ok_or_else(|| VMError::UnknownOpcode(format!("function {fn_name:?}")))?;

    if ctx.frames.len() >= ctx.max_frames {
        return Err(VMError::FrameOverflow { depth: ctx.max_frames, callee: fn_name.clone() });
    }

    // Step 4: Determine the return-value register slot in the CALLER frame.
    // We need to look up / allocate it in the caller frame before pushing
    // the callee frame.  `register_index` applies the frame register limit
    // and the register-slot budget, the same as `assign` — this slot is a
    // register like any other — and grows the caller's file to cover it
    // *now*: once the callee is pushed the caller must not grow (the budget
    // accounting below assumes only the top frame does).
    let ret_dest: Option<usize> = match dest_name.as_ref() {
        Some(dest_name) => Some(ctx.frames.last_mut().unwrap().register_index(dest_name)?),
        None => None,
    };

    // Step 5: Build and push the callee frame.  `for_call` gives every
    // parameter its own slot (or refuses a function with more parameters than
    // a frame holds), so the positional argument writes stay in bounds.
    //
    // The callee's share of the register-slot budget is what the caller's
    // stack has left:
    //
    //   slots_below(callee) = caller.stack_slots()   (caller and everything beneath)
    //   callee may hold     ≤ max_register_slots − slots_below(callee)
    let slots_below = ctx.frames.last().map_or(0, VMFrame::stack_slots);
    let callee = &ctx.module_fns[callee_idx];
    let n_params = callee.params.len();
    let mut callee_frame =
        VMFrame::for_call(callee, ret_dest, slots_below, ctx.max_register_slots)?;
    // A compiled callee takes the same frame, after the same checks; one
    // that declines these arguments is interpreted in it.
    callee_frame.compiled =
        ctx.compiled_fns.get(&fn_name).and_then(|f| f(&args, ctx.globals));
    if callee_frame.compiled.is_some() {
        *ctx.metrics_jit_hits += 1;
    }
    for (i, val) in args.into_iter().enumerate().take(n_params) {
        callee_frame.registers[i] = val;
    }

    // Use saturating_add to prevent wrap-around that would make a hot function
    // appear cold again (defeating JIT tier-promotion logic).
    ctx.module_fns[callee_idx].call_count =
        ctx.module_fns[callee_idx].call_count.saturating_add(1);
    let count = ctx.fn_call_counts.entry(fn_name).or_insert(0);
    *count = count.saturating_add(1);
    ctx.frames.push(callee_frame);

    Ok(None) // result stored when callee executes `ret`
}

fn handle_call_builtin(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (name, args) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let name = instr.srcs.first()
            .and_then(|s| s.as_var())
            .ok_or_else(|| VMError::Custom("call_builtin missing name".into()))?
            .to_string();
        let args: Vec<Value> = instr.srcs[1..].iter()
            .map(|s| resolve_operand(frame, s))
            .collect::<Result<_, _>>()?;
        (name, args)
    };
    // builtins is &BuiltinRegistry (immutable), ctx.frames is the only mutable borrow — fine.
    let result = ctx.builtins.call(&name, &args)?;
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

// I/O -----------------------------------------------------------------------

fn handle_io_in(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let port = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        resolve_src(frame, &instr.srcs, 0)?.as_i64().unwrap_or(0)
    };
    let value = ctx.memory.get(&port).cloned().unwrap_or(Value::Int(0));
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, value.clone())?;
    }
    Ok(Some(value))
}

fn handle_io_out(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (port, value) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let port = resolve_src(frame, &instr.srcs, 0)?.as_i64().unwrap_or(0);
        let value = resolve_src(frame, &instr.srcs, 1)?;
        (port, value)
    };
    // Apply the same memory-entry cap as store_mem.
    if !ctx.memory.contains_key(&port) && ctx.memory.len() >= ctx.max_memory_entries {
        return Err(VMError::Custom(format!(
            "memory entry limit {} exceeded", ctx.max_memory_entries
        )));
    }
    ctx.memory.insert(port, value);
    Ok(None)
}

// Coercions -----------------------------------------------------------------

fn handle_cast(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (value, target) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let value = resolve_src(frame, &instr.srcs, 0)?;
        let target = instr.srcs.get(1)
            .and_then(|s| s.as_var())
            .unwrap_or(instr.type_hint.as_str())
            .to_string();
        (value, target)
    };
    let result = match target.as_str() {
        "u8"       => Value::Int(value.as_i64().unwrap_or(0) & 0xFF),
        "u16"      => Value::Int(value.as_i64().unwrap_or(0) & 0xFFFF),
        "u32"      => Value::Int(value.as_i64().unwrap_or(0) & 0xFFFF_FFFF),
        "u64"|"i64" => Value::Int(value.as_i64().unwrap_or(0)),
        "bool"     => Value::Bool(value.is_truthy()),
        "str"      => Value::str(value.to_string()),
        _          => value,
    };
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

fn handle_type_assert(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (fn_name, value, expected) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let value = resolve_src(frame, &instr.srcs, 0)?;
        let expected = instr.srcs.get(1)
            .and_then(|s| s.as_var())
            .unwrap_or(instr.type_hint.as_str())
            .to_string();
        (frame.fn_name.clone(), value, expected)
    };
    let actual = value.iir_type_name();
    if actual != expected {
        Err(VMError::TypeError {
            expected,
            actual: actual.to_string(),
            context: fn_name,
        })
    } else {
        Ok(None)
    }
}

// ---------------------------------------------------------------------------
// E8 — numeric conversions (`integer` ↔ `real`)
//
// E3 gave the VM f64 *arithmetic*; these are the convert opcodes that sit next
// to it (see `code/specs/lang-full-e8-numeric-conversions.md`).  Every backend
// has a one-instruction equivalent (`sitofp`/`fptosi`/`floor`, `i2d`/`d2l`,
// `conv.r8`/`conv.i8`, `cvtsi2sd`/`cvttsd2si`/`roundsd`, `scvtf`/`fcvtzs`/
// `frintm`); this is the VM's reference semantics they must agree with.
// ---------------------------------------------------------------------------

/// Convert an already-rounded integral `f64` to `i64`, trapping (fail-closed,
/// like the array-bounds and divide-by-zero traps) on a non-finite operand or
/// one outside the `i64` range — never a silent wrap or garbage integer.  The
/// caller passes a value that has *already* been `trunc()`'d or `floor()`'d, so
/// `t` is integral; this only range-checks and casts.
///
/// The failure is LANG83's typed `Trap.ConvRange` (stable id 4), the same
/// `VMError::Trap` shape `Trap.DivZero` and `Trap.Overflow` use, so a program
/// observes one registered kind on every backend:
///
/// | `t`                     | result                      |
/// |-------------------------|-----------------------------|
/// | NaN, +∞, −∞             | `Err(Trap.ConvRange)`       |
/// | `t < -2⁶³` or `t ≥ 2⁶³` | `Err(Trap.ConvRange)`       |
/// | otherwise               | `Ok(t as i64)` (exact)      |
///
/// The bounds are written so the rejection is **exact**: `i64::MIN as f64` is
/// exactly −2⁶³, but `i64::MAX` (2⁶³−1) is not representable as an `f64`, so
/// `i64::MAX as f64` rounds *up* to 2⁶³.  Comparing against `-(i64::MIN as f64)`
/// (= +2⁶³) therefore rejects 2⁶³ and above; the largest accepted value is the
/// greatest integral `f64` strictly below 2⁶³.  (`t as i64` for an in-range
/// integral `t` is exact — Rust's saturating cast never fires here.)
pub fn real_to_i64_checked(t: f64) -> Result<i64, VMError> {
    // `!(lo <= t < hi)` rather than two ordered rejections: every comparison
    // with NaN is false, so NaN fails the range test with ±∞ and needs no
    // separate `is_finite` branch.
    let in_range = t >= i64::MIN as f64 && t < -(i64::MIN as f64);
    if !in_range {
        return Err(trap(interpreter_ir::exception_kind::TRAP_CONV_RANGE));
    }
    Ok(t as i64)
}

/// `int_to_real` — widen an `i64` to `f64` (IEEE-754 round-to-nearest-even;
/// exact for |x| < 2⁵³).
fn handle_int_to_real(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let n = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        resolve_src(frame, &instr.srcs, 0)?
            .as_i64()
            .ok_or_else(|| VMError::Custom("int_to_real: operand is not an integer".into()))?
    };
    let result = Value::Float(n as f64);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

/// `real_to_int_trunc` — round a `real` toward **zero** (C / most BASIC
/// `INT()`): `2.7 → 2`, `-2.7 → -2`.  Traps on NaN/±∞/out-of-range.
fn handle_real_to_int_trunc(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let f = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        resolve_src(frame, &instr.srcs, 0)?
            .as_f64()
            .ok_or_else(|| VMError::Custom("real_to_int_trunc: operand is not a real".into()))?
    };
    let result = Value::Int(real_to_i64_checked(f.trunc())?);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

/// `real_to_int_floor` — round a `real` toward **−∞** (ALGOL `entier`):
/// `2.7 → 2`, `-2.7 → -3`.  Traps on NaN/±∞/out-of-range.
fn handle_real_to_int_floor(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let f = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        resolve_src(frame, &instr.srcs, 0)?
            .as_f64()
            .ok_or_else(|| VMError::Custom("real_to_int_floor: operand is not a real".into()))?
    };
    let result = Value::Int(real_to_i64_checked(f.floor())?);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

/// `f64_sqrt` — IEEE-754 square root.  The operand must be a `Value::Float`
/// (the ALGOL `real` model).  Returns `Value::Float(sqrt(x))`.  NaN
/// propagates naturally; negative operands produce NaN per IEEE-754.
fn handle_f64_sqrt(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let f = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        resolve_src(frame, &instr.srcs, 0)?
            .as_f64()
            .ok_or_else(|| VMError::Custom("f64_sqrt: operand is not a real".into()))?
    };
    let result = Value::Float(f.sqrt());
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

/// Generic helper for the AL8 transcendental ops `f64_sin`/`f64_cos`/`f64_ln`/`f64_exp`.
/// Each takes one `Value::Float` operand, applies `f`, and stores the result.
fn handle_f64_transcendental(
    ctx: &mut DispatchCtx,
    instr: &IIRInstr,
    op_name: &str,
    f: fn(f64) -> f64,
) -> Result<Option<Value>, VMError> {
    let x = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        resolve_src(frame, &instr.srcs, 0)?
            .as_f64()
            .ok_or_else(|| VMError::Custom(format!("{op_name}: operand is not a real")))?
    };
    let result = Value::Float(f(x));
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

/// `f64_pow` — IEEE-754 `pow(base, exp)`.  Both operands must be `Value::Float`.
/// Maps to Rust `f64::powf`.  NaN / ±inf propagate per IEEE-754 (same as libm `pow`).
fn handle_f64_pow(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let (base, exp_) = {
        let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let b = resolve_src(frame, &instr.srcs, 0)?
            .as_f64()
            .ok_or_else(|| VMError::Custom("f64_pow: srcs[0] is not a real".into()))?;
        let e = resolve_src(frame, &instr.srcs, 1)?
            .as_f64()
            .ok_or_else(|| VMError::Custom("f64_pow: srcs[1] is not a real".into()))?;
        (b, e)
    };
    let result = Value::Float(base.powf(exp_));
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

// ---------------------------------------------------------------------------
// LANG83 PR6c — non-trapping IEEE-754 f64 arithmetic and the sign bit
// ---------------------------------------------------------------------------
//
// Rust's `f64` operators ARE IEEE-754 binary64 with round-to-nearest-even, so
// each op is one Rust operator: `1.0 / 0.0` is `inf`, `0.0 / 0.0` is NaN,
// `-1.0 * 0.0` is `-0.0`, and nothing panics or traps. Operands must be
// `Value::Float` (the same strict check as `f64_sqrt`): an integer reaching an
// `f64` op is malformed IR, not something to coerce silently.

/// Read `srcs[i]` of an `f64` op as a float, or fail with a typed error.
fn f64_operand(ctx: &DispatchCtx, instr: &IIRInstr, i: usize) -> Result<f64, VMError> {
    let frame = ctx.frames.last().ok_or_else(|| VMError::Custom("no frame".into()))?;
    resolve_src(frame, &instr.srcs, i)?
        .as_f64()
        .ok_or_else(|| VMError::Custom(format!("{}: srcs[{i}] is not a real", instr.op)))
}

/// `f64_add` / `f64_sub` / `f64_mul` / `f64_div` — `a <op> b` per IEEE-754.
/// Both operands are read before `dest` is written, so `x = f64_add x, x` is
/// safe.
fn handle_f64_ieee_binop(
    ctx: &mut DispatchCtx,
    instr: &IIRInstr,
    op: fn(f64, f64) -> f64,
) -> Result<Option<Value>, VMError> {
    let a = f64_operand(ctx, instr, 0)?;
    let b = f64_operand(ctx, instr, 1)?;
    let result = Value::Float(op(a, b));
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

fn handle_f64_add(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    handle_f64_ieee_binop(ctx, instr, |a, b| a + b)
}
fn handle_f64_sub(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    handle_f64_ieee_binop(ctx, instr, |a, b| a - b)
}
fn handle_f64_mul(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    handle_f64_ieee_binop(ctx, instr, |a, b| a * b)
}
fn handle_f64_div(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    handle_f64_ieee_binop(ctx, instr, |a, b| a / b)
}

/// `f64_neg` — flips the sign bit only (Rust's unary `-` on `f64`), so
/// `f64_neg 0.0` is `-0.0`, which `0.0 - x` would not give.
fn handle_f64_neg(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let x = f64_operand(ctx, instr, 0)?;
    let result = Value::Float(-x);
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

/// `f64_signbit` — the sign bit as `Value::Int` 0/1: `1` for `-0.0`, `-inf`
/// and every negative value, `0` for `0.0`, `+inf` and every positive value.
fn handle_f64_signbit(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    let x = f64_operand(ctx, instr, 0)?;
    let result = Value::Int(i64::from(x.is_sign_negative()));
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

// ---------------------------------------------------------------------------
// LANG83 PR7b — the language-neutral float primitives
// ---------------------------------------------------------------------------
//
// Three integer queries on one `f64` operand, the digits every float writer
// computes before it chooses a layout (see `crate::float_format`):
//
//   f64_class x    0 ±0 | 1 finite non-zero | 2 ±Infinity | 3 NaN
//   f64_digits x   D, the shortest round-trip significand of |x| (class 1)
//   f64_exp10 x    e10, the exponent of D's leading digit (class 1)
//
// Each is pure and never traps; classes 0, 2 and 3 have no digits and give
// 0 from the last two. The operand must be a `Value::Float`, the same strict
// check as every other `f64` op.

/// Shared body of the three PR7b handlers: `dest = Int(query(x))`.
fn handle_f64_query(ctx: &mut DispatchCtx, instr: &IIRInstr, query: fn(f64) -> i64) -> Result<Option<Value>, VMError> {
    let x = f64_operand(ctx, instr, 0)?;
    let result = Value::Int(query(x));
    if let Some(dest) = &instr.dest {
        ctx.frames.last_mut().unwrap().assign(dest, result.clone())?;
    }
    Ok(Some(result))
}

/// `f64_class` — Rust's `f64::classify`, numbered 0/1/2/3.
fn handle_f64_class(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    handle_f64_query(ctx, instr, crate::float_format::f64_class)
}

/// `f64_digits` — the shortest round-trip significand `D` (0 unless class 1).
fn handle_f64_digits(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    handle_f64_query(ctx, instr, crate::float_format::f64_digits)
}

/// `f64_exp10` — the exponent `e10` of `D`'s leading digit (0 unless class 1).
fn handle_f64_exp10(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    handle_f64_query(ctx, instr, crate::float_format::f64_exp10)
}

fn handle_f64_sin(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    handle_f64_transcendental(ctx, instr, "f64_sin", f64::sin)
}
fn handle_f64_cos(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    handle_f64_transcendental(ctx, instr, "f64_cos", f64::cos)
}
fn handle_f64_ln(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    handle_f64_transcendental(ctx, instr, "f64_ln", f64::ln)
}
fn handle_f64_exp(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    handle_f64_transcendental(ctx, instr, "f64_exp", f64::exp)
}
fn handle_f64_atan(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    handle_f64_transcendental(ctx, instr, "f64_atan", f64::atan)
}
fn handle_f64_tan(ctx: &mut DispatchCtx, instr: &IIRInstr) -> Result<Option<Value>, VMError> {
    handle_f64_transcendental(ctx, instr, "f64_tan", f64::tan)
}


// ---------------------------------------------------------------------------
// Standard opcode dispatch table
// ---------------------------------------------------------------------------

type StdHandlerFn = fn(&mut DispatchCtx<'_>, &IIRInstr) -> Result<Option<Value>, VMError>;

pub(crate) fn lookup_standard(op: &str) -> Option<StdHandlerFn> {
    match op {
        "const"        => Some(handle_const),
        "mov"          => Some(handle_mov),
        "add"          => Some(handle_add),
        "sub"          => Some(handle_sub),
        "mul"          => Some(handle_mul),
        "div"          => Some(handle_div),
        "mod"          => Some(handle_mod),
        "neg"          => Some(handle_neg),
        "i64_div_floor" => Some(handle_i64_div_floor),
        "i64_mod_floor" => Some(handle_i64_mod_floor),
        "i64_add_ovf"  => Some(handle_i64_add_ovf),
        "i64_sub_ovf"  => Some(handle_i64_sub_ovf),
        "i64_mul_ovf"  => Some(handle_i64_mul_ovf),
        "i64_neg_ovf"  => Some(handle_i64_neg_ovf),
        "trap"         => Some(handle_trap),
        "and"          => Some(handle_and),
        "or"           => Some(handle_or),
        "xor"          => Some(handle_xor),
        "not"          => Some(handle_not),
        "shl"          => Some(handle_shl),
        "shr"          => Some(handle_shr),
        "cmp_eq"       => Some(handle_cmp_eq),
        "cmp_ne"       => Some(handle_cmp_ne),
        "cmp_lt"       => Some(handle_cmp_lt),
        "cmp_le"       => Some(handle_cmp_le),
        "cmp_gt"       => Some(handle_cmp_gt),
        "cmp_ge"       => Some(handle_cmp_ge),
        "label"        => Some(handle_label),
        "jmp"          => Some(handle_jmp),
        "jmp_if_true"  => Some(handle_jmp_if_true),
        "jmp_if_false" => Some(handle_jmp_if_false),
        "ret"          => Some(handle_ret),
        "ret_void"     => Some(handle_ret_void),
        "load_reg"     => Some(handle_load_reg),
        "store_reg"    => Some(handle_store_reg),
        "load_mem"     => Some(handle_load_mem),
        "store_mem"    => Some(handle_store_mem),
        "alloc_bytes"  => Some(handle_alloc_bytes),
        "load_byte"    => Some(handle_load_byte),
        "store_byte"   => Some(handle_store_byte),
        "global_load"  => Some(handle_global_load),
        "global_store" => Some(handle_global_store),
        "str_const"    => Some(handle_str_const),
        "str_len"      => Some(handle_str_len),
        "str_index"    => Some(handle_str_index),
        "str_concat"   => Some(handle_str_concat),
        "str_slice"    => Some(handle_str_slice),
        "str_eq"       => Some(handle_str_eq),
        "str_cmp"      => Some(handle_str_cmp),
        "host_read_byte"  => Some(handle_host_read_byte),
        "host_write_byte" => Some(handle_host_write_byte),
        "alloc_array"  => Some(handle_alloc_array),
        "array_len"    => Some(handle_array_len),
        "array_get"    => Some(handle_array_get),
        "array_set"    => Some(handle_array_set),
        // E6d heap objects (records/unions/closures) — a cons cell is a 2-word
        // object on the shared, real FlatHeap collector (see the module
        // comment above handle_gc_alloc); `field_*` share `gc_field_*`'s
        // handle+index model verbatim.
        "alloc"        => Some(handle_gc_alloc),
        "field_store"  => Some(handle_gc_field_store),
        "field_load"   => Some(handle_gc_field_load),
        "is_null"      => Some(handle_is_null),
        // Direct GC-op aliases (`gc_alloc`/`gc_field_load`/`gc_field_store`
        // are the same handlers `alloc`/`field_store`/`field_load` route to
        // above; kept as distinct opcode strings for IIR that wants to name
        // the GC ops explicitly, e.g. hand-built test/smoke-test modules).
        "gc_alloc"        => Some(handle_gc_alloc),
        "gc_field_load"   => Some(handle_gc_field_load),
        "gc_field_store"  => Some(handle_gc_field_store),
        "safepoint"       => Some(handle_safepoint),
        "gc_collect"      => Some(handle_gc_collect),
        // Dynamic-value box/unbox are the identity on the VM (a `Value` is already
        // the dynamic value); union `match` emits `box` on tags/fields.
        "box"          => Some(handle_box),
        "unbox"        => Some(handle_box),
        "call_builtin" => Some(handle_call_builtin),
        "io_in"        => Some(handle_io_in),
        "io_out"       => Some(handle_io_out),
        "cast"         => Some(handle_cast),
        "type_assert"  => Some(handle_type_assert),
        "int_to_real"       => Some(handle_int_to_real),
        "real_to_int_trunc" => Some(handle_real_to_int_trunc),
        "real_to_int_floor" => Some(handle_real_to_int_floor),
        "f64_sqrt"          => Some(handle_f64_sqrt),
        "f64_sin"           => Some(handle_f64_sin),
        "f64_cos"           => Some(handle_f64_cos),
        "f64_ln"            => Some(handle_f64_ln),
        "f64_exp"           => Some(handle_f64_exp),
        "f64_atan"          => Some(handle_f64_atan),
        "f64_tan"           => Some(handle_f64_tan),
        "f64_pow"           => Some(handle_f64_pow),
        // LANG83 PR6c.
        "f64_add"           => Some(handle_f64_add),
        "f64_sub"           => Some(handle_f64_sub),
        "f64_mul"           => Some(handle_f64_mul),
        "f64_div"           => Some(handle_f64_div),
        "f64_neg"           => Some(handle_f64_neg),
        "f64_signbit"       => Some(handle_f64_signbit),
        // LANG83 PR7b.
        "f64_class"         => Some(handle_f64_class),
        "f64_digits"        => Some(handle_f64_digits),
        "f64_exp10"         => Some(handle_f64_exp10),
        // `call` is handled specially (needs jit_handlers) — see dispatch loop.
        _              => None,
    }
}

// ---------------------------------------------------------------------------
// Main dispatch loop
// ---------------------------------------------------------------------------

/// How often (in dispatched instructions) the dispatch loop checks
/// `ctx.heap` for an automatic GC safepoint, independent of any explicit
/// `safepoint` op. Matches the interval the old (now-removed) `GcCore`
/// facade's `with_safepoint_interval` example used — cheap enough to check
/// every tick without measurably affecting dispatch throughput.
const AUTO_SAFEPOINT_INTERVAL: u64 = 4096;

/// What follows every instruction: the count, the automatic safepoint and
/// the step limit.
fn after_instruction(ctx: &mut DispatchCtx) -> Result<(), VMError> {
    *ctx.metrics_instrs += 1;

    // Automatic GC safepoint: mirrors a backend-emitted safepoint at a fixed
    // instruction cadence (the interval `GcCore`'s old `with_safepoint_interval`
    // default used), so a long-running loop with no explicit `safepoint` op
    // still gets collected under allocation pressure instead of running the
    // heap unbounded. `run_safepoint` itself no-ops unless `ctx.heap` is over
    // threshold, so this is a cheap counter check on every other tick.
    if ctx.metrics_instrs.is_multiple_of(AUTO_SAFEPOINT_INTERVAL) {
        run_safepoint(ctx);
    }

    check_step_limit(*ctx.metrics_instrs, ctx.max_instructions)
}

/// Resume the compiled frame on top of the stack until it calls or returns.
fn resume_compiled(
    ctx: &mut DispatchCtx,
    jit_handlers: &JitHandlerMap,
    mut activation: Box<dyn Activation>,
    return_value: &mut Option<Value>,
) -> Result<(), VMError> {
    let mut safepoint_due = false;
    let step = {
        let frame = ctx.frames.last_mut().ok_or_else(|| VMError::Custom("no frame".into()))?;
        let returned = frame.inbox.take();
        let meter = Meter {
            instrs: ctx.metrics_instrs,
            limit: ctx.max_instructions,
            frame,
            safepoint_due: &mut safepoint_due,
        };
        let mut cx = CompiledContext { host: ctx.host, globals: ctx.globals, meter: Some(meter) };
        activation.resume(&mut cx, returned)?
    };
    if safepoint_due {
        run_safepoint(ctx);
    }
    let ret_void = matches!(step, CompiledStep::ReturnVoid);
    let value = match step {
        CompiledStep::Call { callee, args, dest } => {
            // Put the activation back first: the call may push a frame.
            if let Some(frame) = ctx.frames.last_mut() {
                frame.compiled = Some(activation);
            }
            perform_call(ctx, jit_handlers, callee, args, dest)?;
            return after_instruction(ctx);
        }
        CompiledStep::Return(value) => Some(value),
        CompiledStep::ReturnVoid => Some(Value::Null),
        CompiledStep::FellOff => {
            ctx.frames.pop();
            return Ok(());
        }
    };
    let return_dest = ctx.frames.pop().and_then(|f| f.return_dest);
    if let (false, Some(value)) = (ret_void, &value) {
        deliver(ctx, return_dest, value)?;
    }
    *return_value = value;
    Ok(())
}

/// Run instructions until the frame stack is empty.
///
/// Returns the value produced by the last `ret` / `ret_void` in the root
/// frame, or `None` if the function body was empty.
pub(crate) fn run_dispatch_loop(
    ctx: &mut DispatchCtx<'_>,
    extra_opcodes: &HashMap<String, OpcodeHandler>,
    jit_handlers: &JitHandlerMap,
    profiler: &mut Option<crate::profiler::VMProfiler>,
) -> Result<Option<Value>, VMError> {
    let mut return_value: Option<Value> = None;

    // Peek at the top frame without taking a long-lived borrow: `map` yields an
    // owned `(fn_name, ip)` so the `ctx.frames` borrow is released before the
    // body mutates `ctx`. (A plain `while let Some(f) = ctx.frames.last()` would
    // hold that borrow across the body and fail to compile.)
    while let Some((fn_name, ip)) = ctx.frames.last().map(|f| (f.fn_name.clone(), f.ip)) {
        // A compiled frame is resumed rather than decoded.
        if let Some(activation) = ctx.frames.last_mut().and_then(|f| f.compiled.take()) {
            resume_compiled(ctx, jit_handlers, activation, &mut return_value)?;
            continue;
        }

        // Find the function in the module.
        let fn_idx = ctx.module_fns.iter().position(|f| f.name == fn_name)
            .ok_or_else(|| VMError::Custom(format!("function {fn_name:?} not in module")))?;

        // Check end-of-function.
        if ip >= ctx.module_fns[fn_idx].instructions.len() {
            ctx.frames.pop();
            continue;
        }

        // Clone the instruction to release the module borrow before dispatch.
        // The clone is O(small) — a few strings and a short Vec.
        let instr = ctx.module_fns[fn_idx].instructions[ip].clone();

        // Snapshot registers *before* dispatch (only on execute_traced path).
        let registers_before: Vec<Value> = if ctx.tracer.is_some() {
            ctx.frames.last()
                .map(|f| f.registers.clone())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let frame_depth_before = ctx.frames.len().saturating_sub(1);

        // Advance IP before dispatch so branch handlers can overwrite it.
        ctx.frames.last_mut().unwrap().ip += 1;

        // Dispatch — choose handler in priority order:
        //   1. language-specific extra opcode
        //   2. `call` (needs jit_handlers)
        //   3. standard opcode
        let result = if let Some(extra) = extra_opcodes.get(&instr.op) {
            // extra is borrowed from extra_opcodes (a separate &HashMap reference).
            // ctx is &mut DispatchCtx — no overlap.
            extra(ctx, jit_handlers, &instr)?
        } else if instr.op == "call" {
            // `call` is special: it needs jit_handlers as a separate parameter.
            handle_call(ctx, jit_handlers, &instr)?
        } else if let Some(std_handler) = lookup_standard(&instr.op) {
            std_handler(ctx, &instr)?
        } else {
            return Err(VMError::UnknownOpcode(instr.op.clone()));
        };

        after_instruction(ctx)?;

        // Profile — update the feedback slot on the original instruction.
        // We need to re-acquire &mut IIRInstr from the module.
        if let (Some(prof), Some(result_val)) = (profiler.as_mut(), result.as_ref()) {
            if instr.dest.is_some() && instr.type_hint == "any" {
                if let Some(fn_) = ctx.module_fns.iter_mut().find(|f| f.name == fn_name) {
                    if ip < fn_.instructions.len() {
                        prof.observe(&mut fn_.instructions[ip], result_val);
                    }
                }
            }
        }

        // Instruction trace (execute_traced path only).
        if let Some(tracer) = ctx.tracer.as_deref_mut() {
            let registers_after = ctx.frames.last()
                .map(|f| f.registers.clone())
                .unwrap_or_default();
            tracer.push(crate::trace::VMTrace {
                frame_depth: frame_depth_before,
                fn_name: fn_name.clone(),
                ip,
                instr: instr.clone(),
                registers_before,
                registers_after,
            });
        }

        // Track return values.
        if matches!(instr.op.as_str(), "ret" | "ret_void") {
            return_value = result;
        }
    }

    Ok(return_value)
}
