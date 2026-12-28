//! `GenericCirJit` — a universal bytecode JIT for any typed CIR.
//!
//! # Why this exists
//!
//! Before this module, every language that wanted a JIT had to write its
//! own `Backend` impl (`BrainfuckCirJit`, `BasicCirJit`, …) duplicating
//! ~70% of the same logic: register allocation, bytecode encoding for
//! typed CIR opcodes (`const_i64`, `add_i64`, `cmp_lt_i64`, `jmp`, etc.),
//! branch fixups, and the dispatch loop.  Only the language-specific
//! builtin vocabulary (`putchar` vs `print_i64` vs `cons`) actually
//! differed per language.
//!
//! `GenericCirJit` collapses that duplication.  It handles all the
//! standard typed CIR opcodes natively, plus a few common extensions
//! (`load_mem` / `store_mem` for tape-like memory models).  Per-language
//! customization is two things:
//!
//! 1. **A builtin callback registry** (`Arc<Mutex<HashMap<String,
//!    Arc<dyn Fn(&[Value]) -> Value + Send + Sync>>>>`).  Each language
//!    constructs a `GenericCirJit`, then registers its builtins
//!    (`print_i64`, `putchar`, `make_cons`, …).  The JIT's
//!    `CALL_BUILTIN` opcode dispatches through the registry.
//!
//! 2. **Optional linear memory** for languages that use the tape model
//!    (Brainfuck).  `with_linear_memory(tape_size)` allocates a
//!    `Vec<u8>` per call and routes `load_mem` / `store_mem` ops there.
//!
//! Every language with a typed IIR (`FullyTyped` `IIRFunction`s) now
//! gets a real JIT essentially for free — just register the builtins.
//!
//! # Bytecode format
//!
//! Linear sequence of variable-length instructions.  Opcode tags use
//! the values in the [`opcode`] sub-module.  Register indices are 1
//! byte (256 i64 registers).  i64 constants are 8 bytes LE.  Branch
//! offsets are i16 LE, relative to the byte position immediately after
//! the offset bytes.  Builtin-name lookups are pre-interned into 2-byte
//! LE indices into a per-binary builtin table (encoded as a prefix to
//! the bytecode).
//!
//! # Bytecode prefix: builtin table
//!
//! The compiled `Vec<u8>` starts with a length-prefixed builtin name
//! table so the runtime knows which builtin to invoke for each
//! `CALL_BUILTIN <idx>` opcode:
//!
//! ```text
//! [u16 LE: n_builtins]
//! [n_builtins × (u16 LE name_len, name bytes)]
//! [bytecode payload]
//! ```
//!
//! This keeps `run()` self-contained — no per-call hash lookups by
//! string.  The 2-byte index supports up to 65 535 distinct builtins
//! per function, which is plenty.
//!
//! # Supported CIR opcodes
//!
//! - **Constants**: `const_{i8|i16|i32|i64|u8|u16|u32|u64|bool}` →
//!   `CONST_I64` (8-byte payload, sign/zero-extended at encode time).
//! - **Move**: `mov` → `MOV`.
//! - **Arithmetic** (i64 family): `add_{i*|u*}`, `sub_*`, `mul_*`,
//!   `div_*`, `neg_*` → `ADD_I64`, `SUB_I64`, etc.
//! - **Comparisons** (i64 family): `cmp_{eq|ne|lt|le|gt|ge}_{i*|u*|bool}`
//!   → `CMP_*_I64`.
//! - **Control flow**: `label`, `jmp`, `jmp_if_true`, `jmp_if_false`.
//! - **Returns**: `ret_{i*|u*}`, `ret_bool`, and `ret_void` preserve their
//!   runtime value category through `RET_I64`, `RET_BOOL`, and `RET_VOID`.
//! - **Builtins**: `call_builtin` → `CALL_BUILTIN <idx>`.
//! - **LANG83 PR1b**: `i64_div_floor` / `i64_mod_floor` → `DIV_FLOOR_I64` /
//!   `MOD_FLOOR_I64` (defined `Trap.DivZero` / `Trap.Overflow` edges), and
//!   `trap "<kind>"` → `TRAP <kind id>`. A trap writes `trap: <kind>` to the
//!   error slot (see [`trap_message`]) and stops the function; `JITCore`
//!   drains the slot after the run and raises `VMError::Trap { kind }`, which
//!   stops every caller too (see [`Backend::take_error`]).
//! - **LANG83 PR4**: `i64_add_ovf` / `i64_sub_ovf` / `i64_mul_ovf` /
//!   `i64_neg_ovf` → `ADD_OVF_I64` / `SUB_OVF_I64` / `MUL_OVF_I64` /
//!   `NEG_OVF_I64` (Rust `checked_*`); an out-of-range result is the trap
//!   `trap: Trap.Overflow`, drained by `JITCore` exactly like the floor ops.
//! - **LANG83 PR6c**: `f64_add` / `f64_sub` / `f64_mul` / `f64_div` /
//!   `f64_neg` / `f64_signbit` → `ADD_F64` … `SIGNBIT_F64`, and `ret_f64` →
//!   `RET_F64`, on float registers (a float's bit pattern in an i64 slot;
//!   see `f64_vars` in `compile_to_bytecode`). IEEE-754 binary64, never a
//!   trap: `1/0` is `+Inf`, `0/0` is `NaN`, `-0` survives.
//! - **LANG83 conversions**: `int_to_real` → `I64_TO_F64` (integer register
//!   in, float register out), `real_to_int_trunc` / `real_to_int_floor` →
//!   `F64_TO_I64_TRUNC` / `F64_TO_I64_FLOOR` (float register in, integer
//!   register out). A failed narrowing fails exactly as the VM does (see
//!   [`error_from_message`]).
//! - **LANG83 PR7b**: `f64_class` / `f64_digits` / `f64_exp10` →
//!   `CLASS_F64` / `DIGITS_F64` / `EXP10_F64`: a float register in, an
//!   ordinary integer register out (shaped like `SIGNBIT_F64`). The digits
//!   come from `vm_core::float_format`, the same core as the VM's handlers.
//! - **LANG83 A3 and the core prelude**: `host_read_byte` /
//!   `host_write_byte` → `HOST_READ` / `HOST_WRITE`; `global_load` /
//!   `global_store` (integer or bool) → `GLOBAL_LOAD` / `GLOBAL_STORE`;
//!   `and_*` → `AND_I64`. The streams and globals are vm-core's, borrowed for
//!   each call through [`Backend::run_with_context`], never the process's
//!   stdin or stdout.
//! - **Calls**: `call` → `CALL`. The code does not call anything itself: it
//!   yields to the VM, which makes the call as the interpreter would, to
//!   compiled or interpreted code, and resumes it with the result
//!   (`vm_core::compiled`). A result's kind is worked out from the callee
//!   ([`crate::callees`]).
//! - **Optional linear memory**: `load_mem`, `store_mem` (when the
//!   GenericCirJit was constructed with a non-zero tape size).
//!
//! Anything else makes `compile()` return `None`, falling back to the
//! interpreter.
//!
//! # Threading
//!
//! All shared state (output, input, error slot, builtin registry) is
//! behind `Arc`.  `GenericCirJit` implements `Send + Sync`, satisfying
//! the `Backend` trait bound.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use vm_core::compiled::{Activation, CompiledStep};
use vm_core::dispatch::CompiledContext;
use vm_core::errors::VMError;
use vm_core::host::HostError;
use vm_core::value::Value;

use crate::backend::{Backend, FunctionContext};
use crate::callees::{Callees, KIND_BOOL, KIND_INT, KIND_OTHER};
use crate::cir::{CIRInstr, CIROperand};
use crate::specialise::VM_STEP;

// ---------------------------------------------------------------------------
// Bytecode opcode tags
// ---------------------------------------------------------------------------

#[allow(dead_code)]
pub(crate) mod opcode {
    pub const CONST_I64:    u8 = 0x01;
    pub const MOV:          u8 = 0x02;
    pub const ADD_I64:      u8 = 0x10;
    pub const SUB_I64:      u8 = 0x11;
    pub const MUL_I64:      u8 = 0x12;
    pub const DIV_I64:      u8 = 0x13;
    pub const NEG_I64:      u8 = 0x14;
    /// `MASK_WIDTH <reg> <bits>` — mask `regs[reg]` to its low `bits` bits
    /// (`& ((1<<bits)-1)`).  Emitted right after a narrow-width arithmetic op
    /// (`add_u8`, `mul_u4`, …) so the compiled tier wraps mod-2ⁿ the same way
    /// vm-core's `mask_result` does for the interpreter tier (LANG-FULL E2).
    pub const MASK_WIDTH:   u8 = 0x15;
    pub const CMP_EQ_I64:   u8 = 0x20;
    pub const CMP_NE_I64:   u8 = 0x21;
    pub const CMP_LT_I64:   u8 = 0x22;
    pub const CMP_LE_I64:   u8 = 0x23;
    pub const CMP_GT_I64:   u8 = 0x24;
    pub const CMP_GE_I64:   u8 = 0x25;
    pub const JMP:          u8 = 0x30;
    pub const JMP_IF_FALSE: u8 = 0x31;
    pub const JMP_IF_TRUE:  u8 = 0x32;
    pub const LOAD_MEM:     u8 = 0x40;
    pub const STORE_MEM:    u8 = 0x41;
    pub const CALL_BUILTIN: u8 = 0x50;
    // 0x51 was `CALL_BUILTIN_F64` (LANG83 PR6a), which handed a float
    // register to the embedder's `write_f64_py` / `write_f64_js` handler.
    // LANG83 PR7e removed both writers, so nothing emits it: a compiler's
    // float layout is integer code over `DIGITS_F64` / `EXP10_F64`. The byte
    // stays unassigned (an unknown opcode), so stale bytecode fails closed.
    /// `PARAM_F64 <reg>` — LANG83 PR6a prologue for an `f64`-typed parameter:
    /// argument `reg` must be a `Value::Float`, whose bits are stored in
    /// `regs[reg]`. Anything else is a type mismatch and fails the call
    /// closed (error slot), instead of coercing it.
    pub const PARAM_F64: u8 = 0x52;
    /// `ADD_F64 <dst> <a> <b>` — LANG83 PR6c `f64_add`. Like every float op
    /// below, it reads its operands as the bit patterns of binary64 values
    /// (`f64::from_bits`) and writes the result's bits back: IEEE-754
    /// round-to-nearest, never a trap (`1/0` is `+Inf`, `0/0` is `NaN`).
    pub const ADD_F64: u8 = 0x53;
    /// `SUB_F64 <dst> <a> <b>` — LANG83 PR6c `f64_sub`.
    pub const SUB_F64: u8 = 0x54;
    /// `MUL_F64 <dst> <a> <b>` — LANG83 PR6c `f64_mul`.
    pub const MUL_F64: u8 = 0x55;
    /// `DIV_F64 <dst> <a> <b>` — LANG83 PR6c `f64_div`.
    pub const DIV_F64: u8 = 0x56;
    /// `NEG_F64 <dst> <a>` — LANG83 PR6c `f64_neg`: flip bit 63, nothing
    /// else, so `-(0.0)` is `-0.0` and a NaN stays a NaN.
    pub const NEG_F64: u8 = 0x57;
    /// `SIGNBIT_F64 <dst> <a>` — LANG83 PR6c `f64_signbit`: bit 63 of the
    /// float's pattern as the integer 0 or 1 (an i64 result, not a float).
    pub const SIGNBIT_F64: u8 = 0x58;
    /// `I64_TO_F64 <dst> <a>` — LANG83 `int_to_real`: the integer register
    /// `a` converted with Rust `as f64` (round to nearest, ties to even;
    /// exact for |a| ≤ 2⁵³), its bits stored in the float register `dst`.
    pub const I64_TO_F64: u8 = 0x59;
    /// `F64_TO_I64_TRUNC <dst> <a>` — LANG83 `real_to_int_trunc`: the float
    /// register `a` rounded toward zero, narrowed by vm-core's
    /// `real_to_i64_checked` into the integer register `dst`. A non-finite or
    /// out-of-range value writes `trap: Trap.ConvRange` and stops, which
    /// `take_error` hands back as the VM's own `VMError::Trap`.
    pub const F64_TO_I64_TRUNC: u8 = 0x5A;
    /// `F64_TO_I64_FLOOR <dst> <a>` — LANG83 `real_to_int_floor`: like
    /// `F64_TO_I64_TRUNC`, rounding toward −∞ (ALGOL `entier`).
    pub const F64_TO_I64_FLOOR: u8 = 0x5B;
    /// `PARAM_I64 <reg>` — the prologue entry for an integer-typed parameter,
    /// the integer twin of `PARAM_F64`: argument `reg`, if present, must be an
    /// `Int` and is stored in `regs[reg]`; any other value fails the call
    /// closed. A missing argument leaves the register 0, as it always has.
    /// Arguments beyond the declared parameters are ignored, as the
    /// interpreter's `handle_call` ignores them.
    ///
    /// Under `JITCore` the failure is never reached: [`Backend::accepts_args`]
    /// is asked first, and a call whose argument is not an `Int` is
    /// interpreted. A parameter's type hint does not say what the caller will
    /// pass (Oct types every parameter `i64`, and hands a `bool` one the
    /// `Bool` its comparison produced), and vm-core runs such a program.
    ///
    /// Until #18470 it also took a `Bool`, as 0 / 1. That folded `#f` into
    /// the integer 0, which is harmless only while every language on the VM
    /// calls 0 false; Twig does not (TW00), so a promoted `(define (id x) x)`
    /// returned `Int(0)` for `#f` and flipped the branch after it. A `Bool`
    /// now enters only through `PARAM_BOOL`.
    pub const PARAM_I64: u8 = 0x5C;
    /// `CALL_BUILTIN_KINDS <idx:u16> <dst> <n> (<reg> <kind>)×n` — a
    /// `CALL_BUILTIN` whose arguments include a boolean register (#18470
    /// review). Each argument carries a kind byte: `0` passes the register as
    /// `Value::Int`, `1` as `Value::Bool` (non-zero is `true`). The
    /// interpreter hands a builtin the `Bool` a comparison produced; passing
    /// its 0 / 1 as an `Int` instead made `(equal? b 0)` true for `b = #f` on
    /// this tier only. A call with no boolean argument keeps the plain
    /// `CALL_BUILTIN` encoding.
    pub const CALL_BUILTIN_KINDS: u8 = 0x65;
    /// `CALL_BUILTIN_BOOL` — encoded like `CALL_BUILTIN_KINDS`, for a result
    /// that goes into a boolean register. The builtin must return a `Bool`;
    /// any other value fails with `VMError::CompiledKindMismatch` instead of
    /// becoming one.
    pub const CALL_BUILTIN_BOOL: u8 = 0x66;
    /// `CALL_BUILTIN_INT` — encoded like `CALL_BUILTIN_KINDS`, for an untyped
    /// (`any`) result of a builtin registered with
    /// [`GenericCirJit::register_int_builtin`](super::GenericCirJit::register_int_builtin).
    /// The result must be an `Int`. It can only be anything else if the name
    /// was registered again after this function was compiled, and then the
    /// call fails with `VMError::CompiledKindMismatch`.
    pub const CALL_BUILTIN_INT: u8 = 0x67;
    /// `PARAM_BOOL <reg>` — the prologue entry for a `bool`-typed parameter:
    /// a `Bool` is stored as 0 / 1; anything else fails the call closed
    /// (#18470). That includes an `Int` flag: the register is boolean, so
    /// `ret` would hand the caller `#t` where vm-core hands back the `Int` it
    /// was given. [`Backend::accepts_args`] sends such a call to the
    /// interpreter instead.
    pub const PARAM_BOOL: u8 = 0x64;
    /// `CLASS_F64 <dst> <a>` — LANG83 PR7b `f64_class`: `0` for `±0`, `1` for
    /// a finite non-zero value, `2` for `±Infinity`, `3` for NaN. Like
    /// `SIGNBIT_F64`, a float register in and an INTEGER register out.
    pub const CLASS_F64: u8 = 0x5D;
    /// `DIGITS_F64 <dst> <a>` — LANG83 PR7b `f64_digits`: the shortest
    /// round-trip significand of `|a|` (0 unless class 1).
    pub const DIGITS_F64: u8 = 0x5E;
    /// `EXP10_F64 <dst> <a>` — LANG83 PR7b `f64_exp10`: the exponent of that
    /// significand's leading digit (0 unless class 1).
    pub const EXP10_F64: u8 = 0x5F;
    /// `CALL <dst> <kind> <n> (<reg> <kind>)×n <callee> <dest>` — call
    /// another function through the VM, compiled or not (the activation
    /// yields; see `vm_core::compiled`). `dst` is the register for the result
    /// (255 = none) and its kind says what it may take: `Int`, `Bool`, or
    /// either (`ARG_EITHER`). Argument kinds are `ARG_INT` / `ARG_BOOL`.
    /// `callee` and `dest` are `u16 le` length-prefixed names; `dest` is the
    /// IIR destination, empty if none, whose register the VM reserves.
    pub const CALL: u8 = 0x90;
    /// `NAME <len:u16 le> <name>` — one IIR register name, numbered from 0 in
    /// order. Emitted in the prologue for `STEP_DEF`.
    pub const NAME: u8 = 0x91;
    /// `STEP` — one IIR instruction has run (`CompiledContext::step`).
    pub const STEP: u8 = 0x92;
    /// `STEP_DEF <name:u16 le>` — `STEP` for an instruction with a `dest`,
    /// which the interpreter gives a register the first time.
    pub const STEP_DEF: u8 = 0x93;
    pub const RET_I64:      u8 = 0x60;
    pub const RET_VOID:     u8 = 0x61;
    pub const RET_BOOL:     u8 = 0x62;
    /// `RET_F64 <reg>` — LANG83 PR6c: return `regs[reg]`, a float register,
    /// as `Value::Float(f64::from_bits(..))`. Emitted only for a `ret_f64`
    /// whose operand is provably a float (see `f64_vars`).
    pub const RET_F64:      u8 = 0x63;
    /// `DIV_FLOOR_I64 <dst> <a> <b>` — LANG83 `i64_div_floor`: floor quotient;
    /// `b == 0` traps `Trap.DivZero`, `MIN / -1` traps `Trap.Overflow`.
    pub const DIV_FLOOR_I64: u8 = 0x16;
    /// `MOD_FLOOR_I64 <dst> <a> <b>` — LANG83 `i64_mod_floor`: floor remainder
    /// (divisor's sign); `b == 0` traps `Trap.DivZero`, `MIN mod -1` is 0.
    pub const MOD_FLOOR_I64: u8 = 0x17;
    /// `ADD_OVF_I64 <dst> <a> <b>` — LANG83 PR4 `i64_add_ovf`: the exact sum,
    /// or trap `Trap.Overflow` when it does not fit in i64.
    pub const ADD_OVF_I64: u8 = 0x18;
    /// `SUB_OVF_I64 <dst> <a> <b>` — LANG83 PR4 `i64_sub_ovf`.
    pub const SUB_OVF_I64: u8 = 0x19;
    /// `MUL_OVF_I64 <dst> <a> <b>` — LANG83 PR4 `i64_mul_ovf`.
    pub const MUL_OVF_I64: u8 = 0x1A;
    /// `NEG_OVF_I64 <dst> <a>` — LANG83 PR4 `i64_neg_ovf`: only `-MIN` traps.
    pub const NEG_OVF_I64: u8 = 0x1B;
    /// `AND_I64 <dst> <a> <b>` — bitwise and, followed by `MASK_WIDTH` for a
    /// narrow type, as in vm-core's `and` (the core prelude's `putchar`).
    pub const AND_I64: u8 = 0x1C;
    /// `HOST_READ <dst> <eof:i64 le>` — LANG83 A3 `host_read_byte`: the next
    /// byte of the VM's granted input, or `eof` at (sticky) end of input.
    pub const HOST_READ: u8 = 0x80;
    /// `HOST_WRITE <src>` — LANG83 A3 `host_write_byte`: a value outside
    /// `0..=255` traps `Trap.Overflow`; nothing is truncated.
    pub const HOST_WRITE: u8 = 0x81;
    /// `GLOBAL_LOAD <dst> <kind> <len:u16 le> <name>` — the VM's global
    /// `name` (`Int(0)` if never written, as in vm-core). `kind` says what the
    /// register may take:
    ///
    /// Every compiled load has the kind `ARG_EITHER`: it takes an `Int` (as
    /// itself) or a `Bool` (0 / 1). Any other kind byte is malformed.
    ///
    /// The type hint of a load does not say what the global holds: Oct types
    /// every `global_load` `i64`, and a `static` of type `bool` holds the
    /// `Bool` its comparison produced. So a compiled load takes either word
    /// and its register is of unknown kind (`register_kinds`).
    /// Anything else fails with `VMError::CompiledKindMismatch`.
    pub const GLOBAL_LOAD: u8 = 0x82;
    /// `GLOBAL_STORE <src> <kind> <len:u16 le> <name>`.
    pub const GLOBAL_STORE: u8 = 0x83;
    /// `TRAP <kind_id:u32 le>` — LANG83 `trap`: record `trap: <kind>` in the
    /// error slot and stop. `kind_id` is `exception_kind::trap_kind_id`.
    pub const TRAP:         u8 = 0x70;
}

/// The error-slot text for a LANG83 trap — `trap: <kind>`, the same text
/// `vm_core::errors::VMError::Trap` displays, so an embedder reads the kind
/// identically from either tier.
pub fn trap_message(kind: &str) -> String {
    format!("{TRAP_PREFIX}{kind}")
}

/// Prefix of every LANG83 trap message in the error slot.
const TRAP_PREFIX: &str = "trap: ";

/// The error-slot text for `DIV_I64` by zero (the non-LANG83 `div_*` ops).
pub const DIV_BY_ZERO_MESSAGE: &str = "GenericCirJit: division by zero";

/// Turn an error-slot message back into the [`VMError`] the interpreter tier
/// would have raised for the same failure, so both tiers fail identically:
///
/// | slot text                         | `VMError`                      |
/// |-----------------------------------|--------------------------------|
/// | `trap: <registered trap kind>`    | `Trap { kind }`                |
/// | [`DIV_BY_ZERO_MESSAGE`]           | `DivisionByZero`               |
/// | anything else (malformed binary,  | `Custom("generic-cir-jit: …")` |
/// | fuel cap, bad memory access, …)   |                                |
///
/// The trap kind is checked against the closed LANG83 table, so a message
/// that merely *looks* like a trap but names no registered kind is reported
/// as an opaque failure rather than minting an arbitrary `Trap` kind.
pub fn error_from_message(msg: String) -> VMError {
    if let Some(kind) = msg.strip_prefix(TRAP_PREFIX) {
        if interpreter_ir::exception_kind::trap_kind_id(kind).is_some() {
            return VMError::Trap { kind: kind.to_string() };
        }
    }
    // `Backend::run` has no VM to lend it streams, so a host byte op there is
    // refused as the VM refuses an ungranted one.
    if msg == HostError::Denied.to_string() {
        return VMError::Host(HostError::Denied);
    }
    if msg == DIV_BY_ZERO_MESSAGE {
        return VMError::DivisionByZero;
    }
    VMError::Custom(format!("generic-cir-jit: {msg}"))
}

/// Floor quotient and remainder with LANG83's defined edges; `Err` is the trap
/// kind. Mirrors the table in `vm_core::dispatch` (and is checked against the
/// interpreter tier by the conformance suite).
fn floor_divmod(a: i64, b: i64, want_mod: bool) -> Result<i64, &'static str> {
    use interpreter_ir::exception_kind::{TRAP_DIV_ZERO, TRAP_OVERFLOW};
    if b == 0 {
        return Err(TRAP_DIV_ZERO);
    }
    if a == i64::MIN && b == -1 {
        // The quotient 2^63 is unrepresentable; the remainder is exactly 0.
        return if want_mod { Ok(0) } else { Err(TRAP_OVERFLOW) };
    }
    let (q, r) = (a / b, a % b);
    let adjust = r != 0 && (r ^ b) < 0;
    Ok(match (want_mod, adjust) {
        (false, false) => q,
        (false, true) => q - 1,
        (true, false) => r,
        (true, true) => r + b,
    })
}

/// Maximum bytes the compiled bytecode can grow to.  1 MiB is enough
/// for any reasonable function and protects against pathological
/// compile inputs.
const MAX_BYTECODE_BYTES: usize = 1 << 20;

/// Default fuel cap: 100 million backward jumps.
pub const DEFAULT_STEP_CAP: u64 = 100_000_000;

// ---------------------------------------------------------------------------
// Builtin callback type
// ---------------------------------------------------------------------------

/// A builtin callback registered with [`GenericCirJit::register_builtin`].
///
/// Receives the resolved argument values (everything in `srcs` after
/// the first slot, which is the builtin name) and returns the result
/// value (`Value::Null` for void builtins).
pub type BuiltinFn = Arc<dyn Fn(&[Value]) -> Value + Send + Sync + 'static>;

// ---------------------------------------------------------------------------
// GenericCirJit
// ---------------------------------------------------------------------------

/// One registry entry: the callback, and whether its registration declared
/// that it returns an integer ([`GenericCirJit::register_int_builtin`]).
struct Builtin {
    call: BuiltinFn,
    returns_int: bool,
}

/// A universal bytecode JIT backend that any language with a typed IIR
/// can plug into.  See the module-level documentation for design notes.
pub struct GenericCirJit {
    /// Builtin name → callback.  Each language registers its own
    /// builtins here before handing
    /// the backend to `JITCore`.
    builtins: Arc<Mutex<HashMap<String, Builtin>>>,

    /// Optional linear memory size.  When non-zero, the JIT allocates a
    /// fresh `Vec<u8>` of this size per `run()` call and routes
    /// `load_mem` / `store_mem` opcodes there.  Brainfuck uses this for
    /// its tape; languages without linear memory (BASIC, Twig, …) leave
    /// it at zero and the load_mem / store_mem opcodes are refused at
    /// compile time.
    tape_size: usize,

    /// Step counter — bumped on each backward jump.  Shared with the
    /// surrounding VM wrapper so the interpreter and JIT paths agree on
    /// how much fuel was spent.
    pub steps: Arc<Mutex<u64>>,

    /// Error slot — set by the bytecode interpreter when a malformed
    /// bytecode read, out-of-bounds memory access, division-by-zero,
    /// or step-cap exhaustion occurs.  `Backend::run` cannot return a
    /// `Result`, so the failure is recorded here and `run` returns
    /// `Value::Null`.  `JITCore` drains the slot through
    /// [`Backend::take_error`] after **every** run and turns it into an
    /// `Err` (see [`error_from_message`]), so the program stops — the slot
    /// is empty again by the time `JITCore::execute` / `execute_with_jit`
    /// return.  Embedders driving `run` directly must drain it themselves.
    pub error: Arc<Mutex<Option<String>>>,

    /// Optional step cap.  `None` means unlimited.
    max_steps: Option<u64>,
}

impl GenericCirJit {
    /// Construct a fresh `GenericCirJit` with no builtins, no tape, and
    /// the default step cap.  Callers typically chain
    /// `.register_builtin(...)` / `.with_linear_memory(n)` etc.
    pub fn new() -> Self {
        GenericCirJit {
            builtins: Arc::new(Mutex::new(HashMap::new())),
            tape_size: 0,
            steps: Arc::new(Mutex::new(0)),
            error: Arc::new(Mutex::new(None)),
            max_steps: Some(DEFAULT_STEP_CAP),
        }
    }

    /// Register a builtin callback under `name`.  Replaces any existing
    /// callback with the same name.  The callback receives the
    /// resolved argument values (the original `call_builtin` srcs
    /// minus the first builtin-name slot).
    pub fn register_builtin<F>(&self, name: impl Into<String>, callback: F)
    where
        F: Fn(&[Value]) -> Value + Send + Sync + 'static,
    {
        self.insert_builtin(name.into(), Arc::new(callback), false);
    }

    /// [`Self::register_builtin`] for a builtin whose result is always an
    /// integer. The signature is the declaration: the callback returns `i64`,
    /// so it cannot hand back anything else.
    ///
    /// A call whose IIR result is untyped (`any`) normally leaves a register of
    /// unknown kind, and a function that then returns it, stores it or passes
    /// it on is refused (a register cannot say whether `1` is `#t`). With this
    /// declaration the register is known to be an integer, so the function
    /// compiles. Nothing else is believed: not the profile, and not what the
    /// builtin happened to return before.
    ///
    /// ```
    /// use jit_core::GenericCirJit;
    /// let j = GenericCirJit::new();
    /// j.register_int_builtin("answer", |_| 42);
    /// assert_eq!(j.builtin_names(), ["answer"]);
    /// ```
    pub fn register_int_builtin<F>(&self, name: impl Into<String>, callback: F)
    where
        F: Fn(&[Value]) -> i64 + Send + Sync + 'static,
    {
        self.insert_builtin(name.into(), Arc::new(move |args: &[Value]| Value::Int(callback(args))), true);
    }

    fn insert_builtin(&self, name: String, call: BuiltinFn, returns_int: bool) {
        let mut map = self.builtins.lock().unwrap_or_else(|e| e.into_inner());
        map.insert(name, Builtin { call, returns_int });
    }

    /// Every registered builtin name, sorted — so an embedder (or a test)
    /// can check what compiled code may call. `lang-aot`'s harnesses check
    /// that none names a source language (LANG83 PR7e).
    ///
    /// ```
    /// use jit_core::GenericCirJit;
    /// use vm_core::value::Value;
    /// let j = GenericCirJit::new();
    /// j.register_builtin("record", |_: &[Value]| Value::Null);
    /// j.register_builtin("observe", |_: &[Value]| Value::Null);
    /// assert_eq!(j.builtin_names(), ["observe", "record"]);
    /// ```
    pub fn builtin_names(&self) -> Vec<String> {
        let map = self.builtins.lock().unwrap_or_else(|e| e.into_inner());
        let mut names: Vec<String> = map.keys().cloned().collect();
        names.sort_unstable();
        names
    }

    /// Enable linear memory of the given size for `load_mem` /
    /// `store_mem` opcodes.  Returns `self` for chaining.
    pub fn with_linear_memory(mut self, tape_size: usize) -> Self {
        self.tape_size = tape_size;
        self
    }

    /// Replace the default step cap.  `None` disables the cap entirely
    /// (use with care — infinite loops will hang the VM).
    pub fn with_step_cap(mut self, max_steps: Option<u64>) -> Self {
        self.max_steps = max_steps;
        self
    }

    /// Get a clone of the step-counter handle so the wrapper VM can
    /// inspect it after execution.
    pub fn steps_handle(&self) -> Arc<Mutex<u64>> {
        Arc::clone(&self.steps)
    }

    /// Get a clone of the error-slot handle so the wrapper VM can
    /// inspect it after execution.
    ///
    /// A builtin callback may also capture this handle to **fail** the run:
    /// callbacks return a plain `Value`, so a callback that hits an error
    /// (a type error in a language's runtime primitive) stores a message
    /// here (if the slot is empty) and returns any placeholder. The
    /// interpreter stops right after that `CALL_BUILTIN`, and `JITCore`
    /// turns the message into an `Err` as for any other JIT failure.
    pub fn error_handle(&self) -> Arc<Mutex<Option<String>>> {
        Arc::clone(&self.error)
    }

    fn set_error(&self, msg: impl Into<String>) {
        let mut slot = self.error.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            *slot = Some(msg.into());
        }
    }

    fn tick_step(&self) -> Result<(), String> {
        let mut s = self.steps.lock().unwrap_or_else(|e| e.into_inner());
        *s = s.saturating_add(1);
        if let Some(cap) = self.max_steps {
            if *s > cap {
                return Err(format!(
                    "GenericCirJit: step cap exceeded ({cap} backward jumps)"
                ));
            }
        }
        Ok(())
    }

    /// The registered names and their declarations, as `compile()` sees them:
    /// `name → returns an integer`.
    fn snapshot_builtins(&self) -> HashMap<String, bool> {
        let map = self.builtins.lock().unwrap_or_else(|e| e.into_inner());
        map.iter().map(|(name, b)| (name.clone(), b.returns_int)).collect()
    }
}

impl Default for GenericCirJit {
    fn default() -> Self {
        Self::new()
    }
}

impl Backend for GenericCirJit {
    fn name(&self) -> &str {
        "generic-cir-jit"
    }

    fn compile(&self, ir: &[CIRInstr]) -> Option<Vec<u8>> {
        // Resolve builtins used by this function to indices.  Only the
        // names that appear in `call_builtin` srcs get assigned indices,
        // keeping the prefix small.
        //
        // The bare `compile` has no parameter context, so it compiles the
        // body with an empty param list (the function takes no arguments).
        // Callers that have an `IIRFunction` in hand should use
        // `compile_function` below so a function's parameters are bound.
        let snapshot = self.snapshot_builtins();
        compile_to_bytecode(ir, &snapshot, self.tape_size > 0, &[], None)
    }

    fn compile_function(&self, ctx: &FunctionContext<'_>, ir: &[CIRInstr]) -> Option<Vec<u8>> {
        // Without knowledge of its callees a function with a `call` is
        // refused.
        self.compile_with(ctx, ir, None)
    }

    fn compile_linked(
        &self,
        ctx: &FunctionContext<'_>,
        ir: &[CIRInstr],
        callees: &mut dyn Callees,
    ) -> Option<Vec<u8>> {
        self.compile_with(ctx, ir, Some(callees))
    }

    fn resumable(&self) -> bool {
        true
    }

    fn activate(&self, binary: &Arc<[u8]>, args: &[Value]) -> Option<Box<dyn Activation>> {
        let jit = self.share();
        let registers = jit.load(binary);
        Some(Box::new(CirActivation { jit, binary: Arc::clone(binary), args: args.to_vec(), registers }))
    }

    /// Every declared parameter must be given a value of exactly the kind its
    /// prologue stores ([`param_bits`]). A missing argument is not accepted
    /// either: what an unset parameter reads as is the interpreter's business.
    fn accepts_args(&self, binary: &[u8], args: &[Value]) -> bool {
        // A blob too short to have a prologue is `run`'s to report.
        let Some(mut pc) = code_start(binary) else { return true };
        while let Some(&[op @ (opcode::PARAM_I64 | opcode::PARAM_BOOL | opcode::PARAM_F64), reg]) =
            binary.get(pc..pc + 2)
        {
            if args.get(reg as usize).and_then(|a| param_bits(op, a)).is_none() {
                return false;
            }
            pc += 2;
        }
        true
    }

    fn take_error(&self) -> Option<VMError> {
        let mut slot = self.error.lock().unwrap_or_else(|e| e.into_inner());
        slot.take().map(error_from_message)
    }

    /// Run with no VM behind the code: no host capability is granted, so a
    /// host byte op records `host: Denied`, there are no globals, and a
    /// `call` fails.
    fn run(&self, binary: &[u8], args: &[Value]) -> Value {
        let mut fault = None;
        let result = self.run_once(binary, args, None, &mut fault);
        if let Some(fault) = fault {
            self.set_error(fault.to_string());
        }
        result
    }

    fn run_with_context(
        &self,
        binary: &[u8],
        args: &[Value],
        ctx: &mut CompiledContext<'_>,
    ) -> Result<Value, VMError> {
        let mut fault = None;
        let result = self.run_once(binary, args, Some(ctx), &mut fault);
        // A host failure stays typed (`ReadFailed` / `WriteFailed` /
        // `Denied` with its reason); it never passes through the text slot.
        match fault.or_else(|| self.take_error()) {
            Some(err) => Err(err),
            None => Ok(result),
        }
    }
}

/// One call of compiled code as a VM frame.
struct CirActivation {
    jit: GenericCirJit,
    binary: Arc<[u8]>,
    args: Vec<Value>,
    /// `None` when the blob could not be loaded; the error slot says why.
    registers: Option<Registers>,
}

impl std::fmt::Debug for CirActivation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CirActivation")
            .field("pc", &self.registers.as_ref().map(|r| r.pc))
            .finish_non_exhaustive()
    }
}

impl Activation for CirActivation {
    fn resume(
        &mut self,
        cx: &mut CompiledContext<'_>,
        returned: Option<Value>,
    ) -> Result<CompiledStep, VMError> {
        let mut fault = None;
        let exit = match self.registers.as_mut() {
            Some(registers) => match registers.receive(returned) {
                Ok(()) => self.jit.execute_bytecode(
                    &self.binary,
                    &self.args,
                    registers,
                    Some(cx),
                    &mut fault,
                ),
                Err(e) => return Err(e),
            },
            None => Exit::Failed,
        };
        if let Some(err) = fault.or_else(|| self.jit.take_error()) {
            return Err(err);
        }
        Ok(match exit {
            Exit::Call { callee, args, dest } => CompiledStep::Call { callee, args, dest },
            Exit::Return(value) => CompiledStep::Return(value),
            Exit::ReturnVoid => CompiledStep::ReturnVoid,
            Exit::FellOff => CompiledStep::FellOff,
            Exit::Failed => {
                return Err(VMError::Custom("generic-cir-jit: run failed with no reason".into()))
            }
        })
    }
}

/// How a stretch of bytecode ended.
enum Exit {
    Call { callee: String, args: Vec<Value>, dest: Option<String> },
    Return(Value),
    ReturnVoid,
    FellOff,
    /// The error slot, or `fault`, says why.
    Failed,
}

/// The state of one call, kept across the calls it makes.
struct Registers {
    /// Where to continue, relative to the code's start.
    pc: usize,
    code_start: usize,
    regs: [i64; 256],
    tape: Vec<u8>,
    builtins: Vec<BuiltinFn>,
    /// `NAME`d IIR registers, and whether the VM has reserved each.
    names: Vec<(String, bool)>,
    /// Where the pending call's result goes: register and kind.
    pending: Option<(u8, u8)>,
}

impl Registers {
    /// Store a callee's result. The kind was proved from the callee when the
    /// caller was compiled ([`crate::callees`]); a value of another kind
    /// (the module was changed since) is refused, never converted.
    fn receive(&mut self, returned: Option<Value>) -> Result<(), VMError> {
        let Some((dst, kind)) = self.pending.take() else { return Ok(()) };
        // A callee proved to return a value returned none: keeping the
        // register's old word would be a wrong result nobody sees.
        let Some(value) = returned else {
            return Err(kind_mismatch("call result".into(), kind, &Value::Null));
        };
        self.regs[usize::from(dst)] = match (kind, &value) {
            (ARG_INT | ARG_EITHER, Value::Int(n)) => *n,
            (ARG_BOOL | ARG_EITHER, Value::Bool(b)) => i64::from(*b),
            _ => return Err(kind_mismatch("call result".into(), kind, &value)),
        };
        Ok(())
    }
}

impl GenericCirJit {
    /// Another handle on this backend's shared state, for one activation.
    fn share(&self) -> GenericCirJit {
        GenericCirJit {
            builtins: Arc::clone(&self.builtins),
            tape_size: self.tape_size,
            steps: Arc::clone(&self.steps),
            error: Arc::clone(&self.error),
            max_steps: self.max_steps,
        }
    }

    fn compile_with(
        &self,
        ctx: &FunctionContext<'_>,
        ir: &[CIRInstr],
        callees: Option<&mut dyn Callees>,
    ) -> Option<Vec<u8>> {
        // #18470: a register holds an `i64` (or a float's bits); it cannot
        // say whether that word was an integer, `#f`, nil or a symbol. A
        // function whose signature admits such values — a parameter or
        // result declared `any`, `str`, … — would drop the kind at the
        // boundary, so it stays on the interpreter tier
        // (`register_param_type`).
        if !ctx.params.iter().all(|(_, ty)| register_param_type(ty))
            || !register_return_type(ctx.return_type)
        {
            return None;
        }
        // Same as `compile`, but the function's parameters are pre-bound to
        // registers `0..params.len()` in declaration order.  At `run` time
        // the incoming call arguments are seeded into exactly those
        // registers (see `run`), so a compiled function with parameters —
        // e.g. Nib's `double(x) -> x + x` — reads its arguments correctly.
        // This is what makes the JIT *generic*: any frontend whose functions
        // take arguments compiles and runs here with no per-language code.
        let snapshot = self.snapshot_builtins();
        compile_to_bytecode(ir, &snapshot, self.tape_size > 0, ctx.params, callees)
    }
}

impl GenericCirJit {
    /// Run code to its end outside a VM frame.
    fn run_once(
        &self,
        binary: &[u8],
        args: &[Value],
        ctx: Option<&mut CompiledContext<'_>>,
        fault: &mut Option<VMError>,
    ) -> Value {
        let Some(mut registers) = self.load(binary) else { return Value::Null };
        match self.execute_bytecode(binary, args, &mut registers, ctx, fault) {
            Exit::Return(value) => value,
            Exit::Call { .. } => {
                self.set_error("GenericCirJit: a call needs a VM frame");
                Value::Null
            }
            Exit::ReturnVoid | Exit::FellOff | Exit::Failed => Value::Null,
        }
    }

    /// Fresh state for one call of `binary`, or `None` (with the error slot
    /// set) if its builtin table is malformed.
    fn load(&self, binary: &[u8]) -> Option<Registers> {
        // Decode the builtin name table.
        let mut pc = 0usize;
        if binary.len() < 2 {
            self.set_error("malformed bytecode: missing builtin table header");
            return None;
        }
        let n_builtins = u16::from_le_bytes([binary[0], binary[1]]) as usize;
        pc += 2;
        // Build the index → callback table by looking each name up in
        // the live registry.  We do the lookup once per run() rather
        // than baking it into the bytecode so that builtins registered
        // after compile() but before run() are still visible (rare,
        // but useful for tests).
        let mut builtin_table: Vec<BuiltinFn> = Vec::with_capacity(n_builtins);
        {
            let map = self.builtins.lock().unwrap_or_else(|e| e.into_inner());
            for _ in 0..n_builtins {
                if pc + 2 > binary.len() {
                    self.set_error("malformed bytecode: truncated name header");
                    return None;
                }
                let name_len = u16::from_le_bytes([binary[pc], binary[pc + 1]]) as usize;
                pc += 2;
                if pc + name_len > binary.len() {
                    self.set_error("malformed bytecode: truncated name bytes");
                    return None;
                }
                let name = match std::str::from_utf8(&binary[pc..pc + name_len]) {
                    Ok(s) => s.to_string(),
                    Err(_) => {
                        self.set_error("malformed bytecode: non-UTF-8 builtin name");
                        return None;
                    }
                };
                pc += name_len;
                match map.get(&name) {
                    Some(b) => builtin_table.push(Arc::clone(&b.call)),
                    None => {
                        self.set_error(format!(
                            "GenericCirJit: builtin {name:?} not registered"
                        ));
                        return None;
                    }
                }
            }
        }

        Some(Registers {
            pc: 0,
            code_start: pc,
            regs: [0; 256],
            tape: vec![0; self.tape_size],
            builtins: builtin_table,
            names: Vec::new(),
            pending: None,
        })
    }

    /// The bytecode interpreter: continue `registers` until the code calls,
    /// returns or fails. `ctx` is what the VM lends this call; `fault`
    /// receives a typed failure, which also stops the run.
    fn execute_bytecode(
        &self,
        binary: &[u8],
        args: &[Value],
        registers: &mut Registers,
        mut ctx: Option<&mut CompiledContext<'_>>,
        fault: &mut Option<VMError>,
    ) -> Exit {
        let code = binary.get(registers.code_start..).unwrap_or_default();
        let Registers { pc: resume_at, regs, tape, builtins: builtin_table, names, pending, .. } =
            registers;



        // The parameter registers are seeded by the prologue: one
        // `PARAM_I64` or `PARAM_F64` per declared parameter, in declaration
        // order, before any other instruction (`compile_to_bytecode`). Each
        // checks its argument's type and fails the call closed on a mismatch.
        // Nothing else reads `args`, so an argument beyond the declared
        // parameters never lands in a body temporary, and no value is ever
        // coerced. A non-integer used to collapse to 0 here: a parameter that
        // received `Float(2.5)` computed with 0 where the interpreter computes
        // with 2.5, and `int_to_real` of it returned 0.0 where the interpreter
        // raises.
        //
        // | prologue     | argument                | outcome                  |
        // |--------------|-------------------------|--------------------------|
        // | `PARAM_I64`  | `Int`                   | stored as itself         |
        // | `PARAM_BOOL` | `Bool`                  | stored as 0 / 1          |
        // | either       | missing                 | register stays 0         |
        // | `PARAM_F64`  | `Float`                 | stored as its bits       |
        // | any          | anything else           | error, nothing else runs |
        //
        // The last row is the backstop for a direct `run`. `JITCore` asks
        // `accepts_args` first and interprets such a call.

        let mut pc = *resume_at; // pc into `code`, not `binary`

        while pc < code.len() {
            let op = code[pc];
            pc += 1;

            match op {
                opcode::CONST_I64 => {
                    if pc + 9 > code.len() {
                        self.set_error("malformed bytecode: truncated CONST_I64");
                        return Exit::Failed;
                    }
                    let reg = code[pc] as usize;
                    let val = i64::from_le_bytes([
                        code[pc + 1], code[pc + 2], code[pc + 3], code[pc + 4],
                        code[pc + 5], code[pc + 6], code[pc + 7], code[pc + 8],
                    ]);
                    pc += 9;
                    regs[reg] = val;
                }
                opcode::MOV => {
                    if pc + 2 > code.len() {
                        self.set_error("malformed bytecode: truncated MOV");
                        return Exit::Failed;
                    }
                    regs[code[pc] as usize] = regs[code[pc + 1] as usize];
                    pc += 2;
                }
                opcode::ADD_I64 | opcode::SUB_I64
                | opcode::MUL_I64 | opcode::DIV_I64 => {
                    if pc + 3 > code.len() {
                        self.set_error("malformed bytecode: truncated arith");
                        return Exit::Failed;
                    }
                    let dst = code[pc] as usize;
                    let a = regs[code[pc + 1] as usize];
                    let b = regs[code[pc + 2] as usize];
                    pc += 3;
                    let r = match op {
                        opcode::ADD_I64 => a.wrapping_add(b),
                        opcode::SUB_I64 => a.wrapping_sub(b),
                        opcode::MUL_I64 => a.wrapping_mul(b),
                        opcode::DIV_I64 => {
                            if b == 0 {
                                self.set_error(DIV_BY_ZERO_MESSAGE);
                                return Exit::Failed;
                            }
                            a.wrapping_div(b)
                        }
                        _ => unreachable!(),
                    };
                    regs[dst] = r;
                }
                opcode::AND_I64 => {
                    if pc + 3 > code.len() {
                        self.set_error("malformed bytecode: truncated AND_I64");
                        return Exit::Failed;
                    }
                    regs[code[pc] as usize] =
                        regs[code[pc + 1] as usize] & regs[code[pc + 2] as usize];
                    pc += 3;
                }
                // ── LANG83 A3: the host byte ops ────────────────────────────
                //
                // Both go through the VM's `HostIo`, so end of input is one
                // sticky flag for both tiers, output is flushed before a read
                // (LANG108 DE13) and an ungranted stream is `Denied`.
                opcode::HOST_READ => {
                    if pc + 9 > code.len() {
                        self.set_error("malformed bytecode: truncated HOST_READ");
                        return Exit::Failed;
                    }
                    let dst = code[pc] as usize;
                    let mut end = [0u8; 8];
                    end.copy_from_slice(&code[pc + 1..pc + 9]);
                    pc += 9;
                    let read = match ctx.as_deref_mut() {
                        Some(ctx) => ctx.host.read_byte(),
                        None => Err(HostError::Denied),
                    };
                    match read {
                        Ok(byte) => regs[dst] = byte.map_or(i64::from_le_bytes(end), i64::from),
                        Err(e) => {
                            *fault = Some(VMError::Host(e));
                            return Exit::Failed;
                        }
                    }
                }
                opcode::HOST_WRITE => {
                    if pc + 1 > code.len() {
                        self.set_error("malformed bytecode: truncated HOST_WRITE");
                        return Exit::Failed;
                    }
                    let value = regs[code[pc] as usize];
                    pc += 1;
                    // The range is checked before the capability, as in
                    // vm-core.
                    let Ok(byte) = u8::try_from(value) else {
                        self.set_error(trap_message(interpreter_ir::exception_kind::TRAP_OVERFLOW));
                        return Exit::Failed;
                    };
                    let written = match ctx.as_deref_mut() {
                        Some(ctx) => ctx.host.write_byte(byte),
                        None => Err(HostError::Denied),
                    };
                    if let Err(e) = written {
                        *fault = Some(VMError::Host(e));
                        return Exit::Failed;
                    }
                }
                opcode::GLOBAL_LOAD | opcode::GLOBAL_STORE => {
                    if pc + 4 > code.len() {
                        self.set_error("malformed bytecode: truncated global op");
                        return Exit::Failed;
                    }
                    let reg = code[pc] as usize;
                    let kind = code[pc + 1];
                    let len = u16::from_le_bytes([code[pc + 2], code[pc + 3]]) as usize;
                    pc += 4;
                    let name = code.get(pc..pc + len).and_then(|b| std::str::from_utf8(b).ok());
                    let Some(name) = name else {
                        self.set_error("malformed bytecode: bad global name");
                        return Exit::Failed;
                    };
                    pc += len;
                    let Some(ctx) = ctx.as_deref_mut() else {
                        self.set_error("GenericCirJit: no globals outside a VM run");
                        return Exit::Failed;
                    };
                    if op == opcode::GLOBAL_STORE {
                        let value = if kind == ARG_BOOL {
                            Value::Bool(regs[reg] != 0)
                        } else {
                            Value::Int(regs[reg])
                        };
                        ctx.globals.insert(name.to_string(), value);
                    } else {
                        // The value's kind must be the register's kind. A
                        // never-written global is `Int(0)`, as in vm-core.
                        let value = ctx.globals.get(name).cloned().unwrap_or(Value::Int(0));
                        if kind != ARG_EITHER {
                            self.set_error(format!("malformed bytecode: GLOBAL_LOAD kind {kind}"));
                            return Exit::Failed;
                        }
                        regs[reg] = match value {
                            Value::Int(n) => n,
                            Value::Bool(b) => i64::from(b),
                            other => {
                                *fault = Some(kind_mismatch(format!("global {name:?}"), kind, &other));
                                return Exit::Failed;
                            }
                        };
                    }
                }
                opcode::DIV_FLOOR_I64 | opcode::MOD_FLOOR_I64 => {
                    if pc + 3 > code.len() {
                        self.set_error("malformed bytecode: truncated floor div/mod");
                        return Exit::Failed;
                    }
                    let dst = code[pc] as usize;
                    let a = regs[code[pc + 1] as usize];
                    let b = regs[code[pc + 2] as usize];
                    pc += 3;
                    match floor_divmod(a, b, op == opcode::MOD_FLOOR_I64) {
                        Ok(r) => regs[dst] = r,
                        Err(kind) => {
                            self.set_error(trap_message(kind));
                            return Exit::Failed;
                        }
                    }
                }
                opcode::TRAP => {
                    if pc + 4 > code.len() {
                        self.set_error("malformed bytecode: truncated TRAP");
                        return Exit::Failed;
                    }
                    let id = u32::from_le_bytes([code[pc], code[pc + 1], code[pc + 2], code[pc + 3]]);
                    // Output builtins write through the embedder's sink as they
                    // run, so everything printed before the trap is already
                    // there — nothing to flush here.
                    match interpreter_ir::exception_kind::trap_kind_name(id) {
                        Some(kind) => self.set_error(trap_message(kind)),
                        None => self.set_error(format!("malformed bytecode: unknown trap kind id {id}")),
                    }
                    return Exit::Failed;
                }
                // LANG83 PR4: overflow-checked arithmetic. `checked_*` is
                // `None` exactly when the mathematically exact result is
                // outside the i64 range; that becomes `trap: Trap.Overflow`
                // in the error slot, which `JITCore` drains into
                // `VMError::Trap` (fail closed, like the floor ops).
                opcode::ADD_OVF_I64 | opcode::SUB_OVF_I64 | opcode::MUL_OVF_I64 => {
                    if pc + 3 > code.len() {
                        self.set_error("malformed bytecode: truncated checked arithmetic");
                        return Exit::Failed;
                    }
                    let dst = code[pc] as usize;
                    let a = regs[code[pc + 1] as usize];
                    let b = regs[code[pc + 2] as usize];
                    pc += 3;
                    let r = match op {
                        opcode::ADD_OVF_I64 => a.checked_add(b),
                        opcode::SUB_OVF_I64 => a.checked_sub(b),
                        _ => a.checked_mul(b),
                    };
                    match r {
                        Some(v) => regs[dst] = v,
                        None => {
                            self.set_error(trap_message(interpreter_ir::exception_kind::TRAP_OVERFLOW));
                            return Exit::Failed;
                        }
                    }
                }
                opcode::NEG_OVF_I64 => {
                    if pc + 2 > code.len() {
                        self.set_error("malformed bytecode: truncated NEG_OVF_I64");
                        return Exit::Failed;
                    }
                    let dst = code[pc] as usize;
                    let a = regs[code[pc + 1] as usize];
                    pc += 2;
                    match a.checked_neg() {
                        Some(v) => regs[dst] = v,
                        None => {
                            self.set_error(trap_message(interpreter_ir::exception_kind::TRAP_OVERFLOW));
                            return Exit::Failed;
                        }
                    }
                }
                // ── LANG83 PR6c: IEEE-754 binary64 on bit patterns ──────────
                //
                // A float register holds `f64::to_bits` reinterpreted as i64.
                // Decode, compute with Rust's `f64` operators (IEEE
                // round-to-nearest; no trap, so `1/0 = +Inf`, `0/0 = NaN`),
                // encode. `-x` and the sign test touch only bit 63.
                opcode::ADD_F64 | opcode::SUB_F64 | opcode::MUL_F64 | opcode::DIV_F64 => {
                    if pc + 3 > code.len() {
                        self.set_error("malformed bytecode: truncated f64 binop");
                        return Exit::Failed;
                    }
                    let a = f64::from_bits(regs[code[pc + 1] as usize] as u64);
                    let b = f64::from_bits(regs[code[pc + 2] as usize] as u64);
                    let r = match op {
                        opcode::ADD_F64 => a + b,
                        opcode::SUB_F64 => a - b,
                        opcode::MUL_F64 => a * b,
                        _ => a / b,
                    };
                    regs[code[pc] as usize] = r.to_bits() as i64;
                    pc += 3;
                }
                opcode::NEG_F64 => {
                    if pc + 2 > code.len() {
                        self.set_error("malformed bytecode: truncated NEG_F64");
                        return Exit::Failed;
                    }
                    regs[code[pc] as usize] = regs[code[pc + 1] as usize] ^ i64::MIN;
                    pc += 2;
                }
                opcode::I64_TO_F64 => {
                    if pc + 2 > code.len() {
                        self.set_error("malformed bytecode: truncated I64_TO_F64");
                        return Exit::Failed;
                    }
                    regs[code[pc] as usize] = (regs[code[pc + 1] as usize] as f64).to_bits() as i64;
                    pc += 2;
                }
                opcode::F64_TO_I64_TRUNC | opcode::F64_TO_I64_FLOOR => {
                    if pc + 2 > code.len() {
                        self.set_error("malformed bytecode: truncated F64_TO_I64");
                        return Exit::Failed;
                    }
                    let x = f64::from_bits(regs[code[pc + 1] as usize] as u64);
                    let t = if op == opcode::F64_TO_I64_TRUNC { x.trunc() } else { x.floor() };
                    // vm-core's own check, so the accepted range is the
                    // interpreter tier's. Its failure is the typed
                    // `Trap.ConvRange`, written to the slot as a trap message
                    // so `error_from_message` returns the same `VMError::Trap`.
                    match vm_core::dispatch::real_to_i64_checked(t) {
                        Ok(n) => regs[code[pc] as usize] = n,
                        Err(VMError::Trap { kind }) => {
                            self.set_error(trap_message(&kind));
                            return Exit::Failed;
                        }
                        Err(other) => {
                            self.set_error(format!("{other}"));
                            return Exit::Failed;
                        }
                    }
                    pc += 2;
                }
                opcode::SIGNBIT_F64 => {
                    if pc + 2 > code.len() {
                        self.set_error("malformed bytecode: truncated SIGNBIT_F64");
                        return Exit::Failed;
                    }
                    regs[code[pc] as usize] = ((regs[code[pc + 1] as usize] as u64) >> 63) as i64;
                    pc += 2;
                }
                // ── LANG83 PR7b: float register in, integer register out ────
                //
                // The digits are `vm_core::float_format`'s, so the JIT tier
                // and the interpreter tier cannot disagree on a digit.
                opcode::CLASS_F64 | opcode::DIGITS_F64 | opcode::EXP10_F64 => {
                    if pc + 2 > code.len() {
                        self.set_error("malformed bytecode: truncated f64 digit query");
                        return Exit::Failed;
                    }
                    let x = f64::from_bits(regs[code[pc + 1] as usize] as u64);
                    regs[code[pc] as usize] = match op {
                        opcode::CLASS_F64 => vm_core::float_format::f64_class(x),
                        opcode::DIGITS_F64 => vm_core::float_format::f64_digits(x),
                        _ => vm_core::float_format::f64_exp10(x),
                    };
                    pc += 2;
                }
                opcode::NEG_I64 => {
                    if pc + 2 > code.len() {
                        self.set_error("malformed bytecode: truncated NEG_I64");
                        return Exit::Failed;
                    }
                    regs[code[pc] as usize] = regs[code[pc + 1] as usize].wrapping_neg();
                    pc += 2;
                }
                opcode::MASK_WIDTH => {
                    if pc + 2 > code.len() {
                        self.set_error("malformed bytecode: truncated MASK_WIDTH");
                        return Exit::Failed;
                    }
                    let reg = code[pc] as usize;
                    let bits = code[pc + 1] as u32;
                    pc += 2;
                    // `compile_to_bytecode` only ever emits a width in 1..=63
                    // (8/16/32), but `run` is a public entry on an opaque byte
                    // blob — validate before shifting so a hostile `bits >= 64`
                    // fails gracefully (like every other arm) instead of
                    // panicking on `1 << bits`.
                    if !(1..=63).contains(&bits) {
                        self.set_error("malformed bytecode: MASK_WIDTH bits out of range");
                        return Exit::Failed;
                    }
                    let mask = (1i64 << bits) - 1;
                    regs[reg] &= mask;
                }
                opcode::CMP_EQ_I64 | opcode::CMP_NE_I64
                | opcode::CMP_LT_I64 | opcode::CMP_LE_I64
                | opcode::CMP_GT_I64 | opcode::CMP_GE_I64 => {
                    if pc + 3 > code.len() {
                        self.set_error("malformed bytecode: truncated cmp");
                        return Exit::Failed;
                    }
                    let dst = code[pc] as usize;
                    let a = regs[code[pc + 1] as usize];
                    let b = regs[code[pc + 2] as usize];
                    pc += 3;
                    let cond = match op {
                        opcode::CMP_EQ_I64 => a == b,
                        opcode::CMP_NE_I64 => a != b,
                        opcode::CMP_LT_I64 => a < b,
                        opcode::CMP_LE_I64 => a <= b,
                        opcode::CMP_GT_I64 => a > b,
                        opcode::CMP_GE_I64 => a >= b,
                        _ => unreachable!(),
                    };
                    regs[dst] = if cond { 1 } else { 0 };
                }
                opcode::JMP => {
                    if pc + 2 > code.len() {
                        self.set_error("malformed bytecode: truncated JMP");
                        return Exit::Failed;
                    }
                    let off = i16::from_le_bytes([code[pc], code[pc + 1]]) as isize;
                    pc += 2;
                    if off < 0 {
                        if let Err(m) = self.tick_step() {
                            self.set_error(m);
                            return Exit::Failed;
                        }
                    }
                    pc = (pc as isize + off) as usize;
                }
                opcode::JMP_IF_FALSE | opcode::JMP_IF_TRUE => {
                    if pc + 3 > code.len() {
                        self.set_error("malformed bytecode: truncated cond jmp");
                        return Exit::Failed;
                    }
                    let cond = code[pc] as usize;
                    let off = i16::from_le_bytes([code[pc + 1], code[pc + 2]]) as isize;
                    pc += 3;
                    let truthy = regs[cond] != 0;
                    let take = if op == opcode::JMP_IF_FALSE { !truthy } else { truthy };
                    if take {
                        if off < 0 {
                            if let Err(m) = self.tick_step() {
                                self.set_error(m);
                                return Exit::Failed;
                            }
                        }
                        pc = (pc as isize + off) as usize;
                    }
                }
                opcode::LOAD_MEM => {
                    if pc + 2 > code.len() {
                        self.set_error("malformed bytecode: truncated LOAD_MEM");
                        return Exit::Failed;
                    }
                    let dst = code[pc] as usize;
                    let addr = regs[code[pc + 1] as usize];
                    pc += 2;
                    // OOB reads return 0 (lazy-infinite-tape convention,
                    // matches Brainfuck's interpreter).
                    let v = if addr < 0 || (addr as usize) >= tape.len() {
                        0i64
                    } else {
                        tape[addr as usize] as i64
                    };
                    regs[dst] = v;
                }
                opcode::STORE_MEM => {
                    if pc + 2 > code.len() {
                        self.set_error("malformed bytecode: truncated STORE_MEM");
                        return Exit::Failed;
                    }
                    let addr = regs[code[pc] as usize];
                    let v = regs[code[pc + 1] as usize];
                    pc += 2;
                    if addr < 0 || (addr as usize) >= tape.len() {
                        self.set_error(format!(
                            "GenericCirJit: store_mem address {addr} out of bounds [0, {})",
                            tape.len()
                        ));
                        return Exit::Failed;
                    }
                    tape[addr as usize] = (v & 0xFF) as u8;
                }
                opcode::CALL_BUILTIN
                | opcode::CALL_BUILTIN_KINDS
                | opcode::CALL_BUILTIN_BOOL
                | opcode::CALL_BUILTIN_INT => {
                    // [builtin_idx:u16_le, dst:u8 (255 = no dest), n_args:u8, args]
                    // where each arg is `reg` (CALL_BUILTIN) or `reg kind`
                    // (CALL_BUILTIN_KINDS, _BOOL and _INT: kind 0 = Int, 1 = Bool).
                    if pc + 4 > code.len() {
                        self.set_error("malformed bytecode: truncated CALL_BUILTIN header");
                        return Exit::Failed;
                    }
                    let idx = u16::from_le_bytes([code[pc], code[pc + 1]]) as usize;
                    let dst = code[pc + 2];
                    let n_args = code[pc + 3] as usize;
                    pc += 4;
                    let stride = if op == opcode::CALL_BUILTIN { 1 } else { 2 };
                    if pc + n_args * stride > code.len() {
                        self.set_error("malformed bytecode: truncated CALL_BUILTIN args");
                        return Exit::Failed;
                    }
                    let mut args: Vec<Value> = Vec::with_capacity(n_args);
                    for i in 0..n_args {
                        let reg = regs[code[pc + i * stride] as usize];
                        let kind = if stride == 2 { code[pc + i * stride + 1] } else { ARG_INT };
                        args.push(match kind {
                            ARG_INT => Value::Int(reg),
                            ARG_BOOL => Value::Bool(reg != 0),
                            other => {
                                self.set_error(format!(
                                    "malformed bytecode: CALL_BUILTIN argument kind {other}"
                                ));
                                return Exit::Failed;
                            }
                        });
                    }
                    pc += n_args * stride;
                    let Some(cb) = builtin_table.get(idx) else {
                        self.set_error(format!(
                            "GenericCirJit: builtin index {idx} out of range"
                        ));
                        return Exit::Failed;
                    };
                    let result = cb(&args);
                    // A callback cannot return an error, but it can record
                    // one in the error slot (an embedder captures
                    // [`GenericCirJit::error_handle`] for that — `lang-aot`'s
                    // Lisp `car` of a non-pair does). Stop here when it did,
                    // rather than run the rest of the program on whatever
                    // placeholder the callback returned: the interpreter tier
                    // stops at its `Err` the same way.
                    if self.error.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
                        return Exit::Failed;
                    }
                    // A boolean register takes a `Bool` and nothing else: an
                    // `Int(5)` or a void builtin's `Null` would reach the
                    // next builtin or global as a `Bool`.
                    if dst != 0xFF && op == opcode::CALL_BUILTIN_BOOL {
                        match result {
                            Value::Bool(b) => regs[dst as usize] = i64::from(b),
                            other => {
                                *fault = Some(kind_mismatch("builtin result".into(), ARG_BOOL, &other));
                                return Exit::Failed;
                            }
                        }
                    } else if dst != 0xFF && op == opcode::CALL_BUILTIN_INT {
                        match result {
                            Value::Int(n) => regs[dst as usize] = n,
                            other => {
                                *fault = Some(kind_mismatch("builtin result".into(), ARG_INT, &other));
                                return Exit::Failed;
                            }
                        }
                    } else if dst != 0xFF {
                        // The generic JIT carries everything as i64 in its
                        // registers: an `Int` or `Bool` result is stored as
                        // its integer, and a void builtin's `Null` as 0, the
                        // value its destination has always held. Any other
                        // result (a `Float`, a string) has no integer view,
                        // so it fails closed rather than reading as 0.
                        let n = match result {
                            Value::Null => 0,
                            ref other => match other.as_i64() {
                                Some(n) => n,
                                None => {
                                    *fault = Some(kind_mismatch("builtin result".into(), ARG_INT, other));
                                    return Exit::Failed;
                                }
                            },
                        };
                        regs[dst as usize] = n;
                    }
                }
                opcode::PARAM_I64 | opcode::PARAM_BOOL | opcode::PARAM_F64 => {
                    let (name, expected) = match op {
                        opcode::PARAM_I64 => ("PARAM_I64", "integer"),
                        opcode::PARAM_BOOL => ("PARAM_BOOL", "bool"),
                        _ => ("PARAM_F64", "f64"),
                    };
                    if pc + 1 > code.len() {
                        self.set_error(format!("malformed bytecode: truncated {name}"));
                        return Exit::Failed;
                    }
                    let reg = code[pc] as usize;
                    pc += 1;
                    match args.get(reg) {
                        // A missing integer or boolean leaves the register 0.
                        None if op != opcode::PARAM_F64 => {}
                        arg => match arg.and_then(|a| param_bits(op, a)) {
                            Some(bits) => regs[reg] = bits,
                            None => {
                                let got = arg.map_or("nothing", Value::iir_type_name);
                                self.set_error(format!(
                                    "GenericCirJit: {expected} parameter {reg} received {got}"
                                ));
                                return Exit::Failed;
                            }
                        },
                    }
                }
                opcode::NAME => {
                    let Some(name) = read_name(code, &mut pc) else {
                        self.set_error("malformed bytecode: bad register name");
                        return Exit::Failed;
                    };
                    names.push((name, false));
                }
                opcode::STEP | opcode::STEP_DEF => {
                    let dest = if op == opcode::STEP {
                        None
                    } else {
                        let entry = code
                            .get(pc..pc + 2)
                            .and_then(|b| names.get_mut(usize::from(u16::from_le_bytes([b[0], b[1]]))));
                        let Some((name, reserved)) = entry else {
                            self.set_error("malformed bytecode: bad STEP_DEF");
                            return Exit::Failed;
                        };
                        pc += 2;
                        (!std::mem::replace(reserved, true)).then_some(name.as_str())
                    };
                    if let Some(ctx) = ctx.as_deref_mut() {
                        if let Err(e) = ctx.step(dest) {
                            *fault = Some(e);
                            return Exit::Failed;
                        }
                    }
                }
                opcode::CALL => {
                    let Some(&[dst, kind, n_args]) = code.get(pc..pc + 3) else {
                        self.set_error("malformed bytecode: truncated CALL");
                        return Exit::Failed;
                    };
                    pc += 3;
                    let mut call_args = Vec::with_capacity(usize::from(n_args));
                    for _ in 0..n_args {
                        let value = match code.get(pc..pc + 2) {
                            Some(&[reg, ARG_INT]) => Value::Int(regs[usize::from(reg)]),
                            Some(&[reg, ARG_BOOL]) => Value::Bool(regs[usize::from(reg)] != 0),
                            _ => {
                                self.set_error("malformed bytecode: bad CALL argument");
                                return Exit::Failed;
                            }
                        };
                        call_args.push(value);
                        pc += 2;
                    }
                    let names = read_name(code, &mut pc).zip(read_name(code, &mut pc));
                    let Some((callee, dest)) = names else {
                        self.set_error("malformed bytecode: bad CALL names");
                        return Exit::Failed;
                    };
                    *pending = (dst != 0xFF).then_some((dst, kind));
                    *resume_at = pc;
                    return Exit::Call {
                        callee,
                        args: call_args,
                        dest: (!dest.is_empty()).then_some(dest),
                    };
                }
                opcode::RET_I64 => {
                    if pc + 1 > code.len() {
                        self.set_error("malformed bytecode: truncated RET_I64");
                        return Exit::Failed;
                    }
                    return Exit::Return(Value::Int(regs[code[pc] as usize]));
                }
                opcode::RET_BOOL => {
                    if pc + 1 > code.len() {
                        self.set_error("malformed bytecode: truncated RET_BOOL");
                        return Exit::Failed;
                    }
                    return Exit::Return(Value::Bool(regs[code[pc] as usize] != 0));
                }
                opcode::RET_F64 => {
                    if pc + 1 > code.len() {
                        self.set_error("malformed bytecode: truncated RET_F64");
                        return Exit::Failed;
                    }
                    return Exit::Return(Value::Float(f64::from_bits(regs[code[pc] as usize] as u64)));
                }
                opcode::RET_VOID => {
                    return Exit::ReturnVoid;
                }
                _ => {
                    self.set_error(format!(
                        "GenericCirJit: unknown opcode 0x{op:02x} at pc {}",
                        pc - 1
                    ));
                    return Exit::Failed;
                }
            }
        }

        Exit::FellOff
    }
}

/// The register word the prologue `op` stores for `arg`, or `None` when the
/// register cannot carry it. The one rule shared by the prologue and by
/// [`Backend::accepts_args`].
fn param_bits(op: u8, arg: &Value) -> Option<i64> {
    match (op, arg) {
        (opcode::PARAM_I64, Value::Int(n)) => Some(*n),
        (opcode::PARAM_BOOL, Value::Bool(b)) => Some(i64::from(*b)),
        (opcode::PARAM_F64, Value::Float(f)) => Some(f.to_bits() as i64),
        _ => None,
    }
}

/// The `u16 le` length-prefixed UTF-8 name at `*pc`, moving past it.
fn read_name(code: &[u8], pc: &mut usize) -> Option<String> {
    let len = code.get(*pc..*pc + 2)?;
    let start = *pc + 2;
    let end = start + usize::from(u16::from_le_bytes([len[0], len[1]]));
    let name = std::str::from_utf8(code.get(start..end)?).ok()?.to_string();
    *pc = end;
    Some(name)
}

/// Append a name in the form [`read_name`] reads.
fn write_name(code: &mut Vec<u8>, name: &str) -> Option<()> {
    code.extend_from_slice(&u16::try_from(name.len()).ok()?.to_le_bytes());
    code.extend_from_slice(name.as_bytes());
    Some(())
}

/// Where the instructions start: after the builtin name table. `None` if the
/// table is truncated.
fn code_start(binary: &[u8]) -> Option<usize> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(binary.get(at..at + 2)?.try_into().ok()?));
    let mut pc = 2;
    for _ in 0..u16_at(0)? {
        pc += 2 + usize::from(u16_at(pc)?);
    }
    (pc <= binary.len()).then_some(pc)
}

// ---------------------------------------------------------------------------
// Bytecode compiler
// ---------------------------------------------------------------------------

/// The size of the register file of one compiled function: a register
/// number is one byte of bytecode.
const MAX_REGISTERS: usize = 256;

fn lookup_or_alloc_var(
    name: &str,
    reg_map: &mut HashMap<String, u8>,
    next_reg: &mut u16,
) -> Option<u8> {
    if let Some(&idx) = reg_map.get(name) {
        return Some(idx);
    }
    if usize::from(*next_reg) >= MAX_REGISTERS {
        return None;
    }
    let idx = *next_reg as u8;
    *next_reg += 1;
    reg_map.insert(name.to_string(), idx);
    Some(idx)
}

fn resolve_operand(
    op: &CIROperand,
    reg_map: &mut HashMap<String, u8>,
    next_reg: &mut u16,
    out: &mut Vec<u8>,
) -> Option<u8> {
    match op {
        CIROperand::Var(name) => lookup_or_alloc_var(name, reg_map, next_reg),
        CIROperand::Int(n) => {
            if usize::from(*next_reg) >= MAX_REGISTERS {
                return None;
            }
            let idx = *next_reg as u8;
            *next_reg += 1;
            out.push(opcode::CONST_I64);
            out.push(idx);
            out.extend_from_slice(&n.to_le_bytes());
            Some(idx)
        }
        CIROperand::Bool(b) => {
            if usize::from(*next_reg) >= MAX_REGISTERS {
                return None;
            }
            let idx = *next_reg as u8;
            *next_reg += 1;
            out.push(opcode::CONST_I64);
            out.push(idx);
            out.extend_from_slice(&(*b as i64).to_le_bytes());
            Some(idx)
        }
        CIROperand::Float(_) => None,
    }
}

/// Compile a CIR instruction stream into the JIT bytecode.
///
/// The output buffer has the shape: `[builtin_table | code]` where
/// `builtin_table` is a length-prefixed list of names used by this
/// function (each `call_builtin` op's first src), and `code` is the
/// linear bytecode.
///
/// `params` is the function's parameter list (`(name, type)` in declaration
/// order).  Each parameter name is pre-allocated a register *before* the body
/// is walked, so the parameters deterministically occupy registers
/// `0..params.len()`.  `run` relies on this: it seeds those registers from the
/// incoming call arguments.  Pass `&[]` for a function that takes no arguments.
/// If a CIR op's width suffix is a narrow unsigned width the compiled tier can
/// represent (`_u4`/`_u8`/`_u16`/`_u32`), return the bit-width its result must be
/// masked to.  `_i64`/`_u64`/`_i32`/bool/… and anything else return `None` (full
/// machine width). Nib's `u4` operations use four bits even though their
/// function parameters and returns use the common integer carrier ABI.
/// Signed narrow types are intentionally not masked (two's-complement wrap needs
/// sign-extension; the LANG-FULL frontends use the unsigned widths).
fn narrow_width_bits(op: &str) -> Option<u8> {
    if op.ends_with("_u4") {
        Some(4)
    } else if op.ends_with("_u8") {
        Some(8)
    } else if op.ends_with("_u16") {
        Some(16)
    } else if op.ends_with("_u32") {
        Some(32)
    } else {
        None
    }
}

/// Emit a `MASK_WIDTH <reg> <bits>` after a narrow-width arithmetic op so the
/// compiled tier wraps mod-2ⁿ, mirroring vm-core's `mask_result`.
fn emit_width_mask(code: &mut Vec<u8>, reg: u8, op: &str) {
    if let Some(bits) = narrow_width_bits(op) {
        code.push(opcode::MASK_WIDTH);
        code.push(reg);
        code.push(bits);
    }
}

/// The JIT opcode for a LANG83 PR6c binary IEEE op, or `None`.
fn ieee_f64_binop(op: &str) -> Option<u8> {
    match op {
        "f64_add" => Some(opcode::ADD_F64),
        "f64_sub" => Some(opcode::SUB_F64),
        "f64_mul" => Some(opcode::MUL_F64),
        "f64_div" => Some(opcode::DIV_F64),
        _ => None,
    }
}

/// The one-operand float ops and their opcode: `f64_neg` (float → float),
/// `f64_signbit` (LANG83 PR6c) and the PR7b digit queries `f64_class`,
/// `f64_digits`, `f64_exp10` (float → integer). All five share the encoding
/// `<opc> <dst> <a>`.
fn f64_unary(op: &str) -> Option<u8> {
    match op {
        "f64_neg" => Some(opcode::NEG_F64),
        "f64_signbit" => Some(opcode::SIGNBIT_F64),
        "f64_class" => Some(opcode::CLASS_F64),
        "f64_digits" => Some(opcode::DIGITS_F64),
        "f64_exp10" => Some(opcode::EXP10_F64),
        _ => None,
    }
}

/// Can a parameter declared `ty` live in one of this JIT's registers without
/// losing what kind of value it is?
///
/// | declared type | register | why |
/// |---------------|----------|-----|
/// | `u8` … `u64`, `i8` … `i64` | the integer | an integer is all it can be |
/// | `bool` | 0 / 1 (`PARAM_BOOL`) | a boolean is all it can be |
/// | `f64` | the float's bits (`PARAM_F64`) | a float is all it can be |
/// | `ref<…>` | the word (`PARAM_I64`) | on the tagged-word pipelines (McCarthy on the JIT) a reference *is* an `i64` word that carries its own tag; a structural `HeapRef` or `Null` is not an `Int`, so that call is interpreted rather than guessed at |
/// | `any`, `str`, `symbol`, `closure`, `f32`, … | — | the value's kind would be lost (`#f` would become 0, nil and a symbol have no integer at all), so the function is refused |
///
/// Before #18470 every non-`f64` parameter was seeded as an integer, which
/// read a dynamically-typed `#f` as 0 — true under TW00 — and refused nil.
fn register_param_type(ty: &str) -> bool {
    integer_type(ty) || matches!(ty, "bool" | "f64") || ty.starts_with("ref<")
}

/// The integer types a register holds as themselves.
fn integer_type(ty: &str) -> bool {
    matches!(ty, "u8" | "u16" | "u32" | "u64" | "i8" | "i16" | "i32" | "i64")
}

/// [`register_param_type`] for a function's result, which may also be
/// `void`. A result declared `any` is refused for the same reason: `RET_I64`
/// would hand a `#f` the function computed back to the interpreter as
/// `Int(0)`.
fn register_return_type(ty: &str) -> bool {
    ty == "void" || register_param_type(ty)
}

/// `CALL_BUILTIN_KINDS` argument kinds.
const ARG_INT: u8 = 0;
const ARG_BOOL: u8 = 1;
/// `GLOBAL_LOAD` only: an `Int` or a `Bool`, kept as its word.
const ARG_EITHER: u8 = 2;

/// The argument kind for a register-kind set, or `None` (refuse to compile)
/// when it is [`KIND_MIXED`] and so depends on the path taken.
fn arg_kind(kinds: u8) -> Option<u8> {
    match kinds {
        KIND_BOOL => Some(ARG_BOOL),
        KIND_MIXED => None,
        _ => Some(ARG_INT),
    }
}

/// The typed refusal of a value a register cannot carry (`kind` is the
/// register's `ARG_INT` / `ARG_BOOL`).
fn kind_mismatch(source: String, kind: u8, value: &Value) -> VMError {
    VMError::CompiledKindMismatch {
        source,
        register: match kind {
            ARG_BOOL => "boolean",
            ARG_EITHER => "integer or boolean",
            _ => "integer",
        },
        value: value.iir_type_name().to_string(),
    }
}

/// Which kinds a register can hold, as a bit set.
///
/// A compiled register is one `i64`; it cannot say whether `1` is the integer
/// one or `#t`. The interpreter can, because a `Value` carries its kind, and
/// `cmp_eq`, a global and a builtin all see it (`Bool(true) != Int(1)`). So
/// the compiler works out each register's kind from the instructions that
/// write it, following what **vm-core's handler** produces. The instruction's
/// type hint alone does not decide it:
///
/// | writer | kind | why |
/// |--------|------|-----|
/// | `cmp_*` | bool | the handler builds a `Value::Bool` |
/// | `const_*` | the literal's | `const` copies the operand, ignoring the hint |
/// | `mov` | the source's | `mov` copies the value |
/// | `call_builtin`, typed `bool` | bool | checked at run time (`CALL_BUILTIN_BOOL`) |
/// | `call_builtin`, typed `any` | int if declared | [`GenericCirJit::register_int_builtin`]; checked at run time (`CALL_BUILTIN_INT`) |
/// | `call_builtin`, typed `any` | unknown | otherwise: nothing says what the builtin returns |
/// | `call` | the callee's, for these arguments | [`crate::callees`]; maybe nothing a register holds |
/// | `global_load` | unknown | a global holds whatever was stored, whatever the load's hint says: a `Bool` from a comparison, `Int(0)` if never written |
/// | `bool` parameter | bool | `PARAM_BOOL` |
/// | everything else (`and_bool`, `add_bool`, …) | int | `mask_result` yields `Value::Int` even under a `bool` hint |
///
/// The `ty` of a `call_builtin` or `global_load` is the frontend's static
/// hint, never a type the profiler observed (`specialise`): an observation
/// describes past runs, not what the next one will hand back.
///
/// A register whose kind is not fixed at compile time (a `global_load`, or a
/// join of a comparison and an `and`) is [`KIND_MIXED`].
/// That is fine for arithmetic and branches, which treat `#t` and `1` alike;
/// if it reaches anything that tells them apart (a global, a builtin, `ret`,
/// the tape, equality) the whole function is refused, before it has run.
const KIND_MIXED: u8 = KIND_INT | KIND_BOOL;

/// The kind of an operand: a literal's own, or what its register can hold. A
/// name nothing writes reads as an integer, the register's initial `0`.
fn operand_kind(op: &CIROperand, kinds: &HashMap<&str, u8>) -> u8 {
    match op {
        CIROperand::Bool(_) => KIND_BOOL,
        CIROperand::Var(v) => kinds.get(v.as_str()).copied().unwrap_or(KIND_INT),
        _ => KIND_INT,
    }
}

/// Does this `call_builtin` name a builtin registered as returning an integer?
fn declared_int(i: &CIRInstr, builtins: &HashMap<String, bool>) -> bool {
    i.srcs.first().and_then(CIROperand::as_var).and_then(|n| builtins.get(n)) == Some(&true)
}

/// The [`KIND_INT`] / [`KIND_BOOL`] set of every register that is written.
fn register_kinds<'a>(
    ir: &'a [CIRInstr],
    params: &'a [(String, String)],
    builtins: &HashMap<String, bool>,
    callees: &mut dyn Callees,
) -> HashMap<&'a str, u8> {
    let mut kinds: HashMap<&str, u8> = HashMap::new();
    for (name, ty) in params {
        kinds.insert(name, if ty == "bool" { KIND_BOOL } else { KIND_INT });
    }
    // A `mov` copies its source's kinds, which a later instruction of a loop
    // may still widen, so repeat until nothing changes. Kinds are only ever
    // added (two bits a register), so this ends.
    //
    // A `mov` whose source has no known kind yet adds nothing this round.
    let assigned: HashSet<&str> = params
        .iter()
        .map(|(name, _)| name.as_str())
        .chain(ir.iter().filter_map(|i| i.dest.as_deref()))
        .collect();
    loop {
        let mut changed = false;
        for i in ir {
            let Some(dest) = i.dest.as_deref() else { continue };
            let written = match i.op.as_str() {
                "call" => call_result_kinds(i, &kinds, &assigned, callees),
                op if op.starts_with("cmp_") => KIND_BOOL,
                op if op.starts_with("const_") || op == "mov" => match i.srcs.first() {
                    Some(CIROperand::Var(v)) => kinds.get(v.as_str()).copied().unwrap_or(0),
                    Some(literal) => operand_kind(literal, &kinds),
                    None => 0,
                },
                "call_builtin" if i.ty == "bool" => KIND_BOOL,
                // No static type and no declaration: the builtin may hand back
                // a `Bool` or an `Int`, and the register cannot say which.
                "call_builtin" if i.ty == "any" && !declared_int(i, builtins) => KIND_MIXED,
                "global_load" => KIND_MIXED,
                _ => KIND_INT,
            };
            let kind = kinds.entry(dest).or_insert(0);
            changed |= *kind | written != *kind;
            *kind |= written;
        }
        if !changed {
            return kinds;
        }
    }
}

/// The [`Callees`] of a function compiled on its own: nothing is known.
struct Unlinked;

impl Callees for Unlinked {
    fn return_kinds(&mut self, _callee: &str, _args: &[u8]) -> u8 {
        KIND_OTHER
    }

    fn may_touch_memory(&mut self, _callee: &str) -> bool {
        true
    }
}

/// What a `call` may write: the callee's return kinds for the kinds of the
/// arguments, or nothing while an argument's kind is still unknown.
fn call_result_kinds(
    i: &CIRInstr,
    kinds: &HashMap<&str, u8>,
    assigned: &HashSet<&str>,
    callees: &mut dyn Callees,
) -> u8 {
    let Some((callee, args)) = i.srcs.split_first() else { return KIND_OTHER };
    let Some(callee) = callee.as_var() else { return KIND_OTHER };
    let args: Vec<u8> = args
        .iter()
        .map(|arg| match arg {
            CIROperand::Var(v) if assigned.contains(v.as_str()) => {
                kinds.get(v.as_str()).copied().unwrap_or(0)
            }
            other => operand_kind(other, kinds),
        })
        .collect();
    if args.contains(&0) {
        0
    } else {
        callees.return_kinds(callee, &args)
    }
}

fn compile_to_bytecode(
    ir: &[CIRInstr],
    builtin_snapshot: &HashMap<String, bool>,
    has_linear_memory: bool,
    params: &[(String, String)],
    callees: Option<&mut dyn Callees>,
) -> Option<Vec<u8>> {
    // Without the module's facts no `call` is compiled.
    let linked = callees.is_some();
    let mut unlinked = Unlinked;
    let callees: &mut dyn Callees = match callees {
        Some(callees) => callees,
        None => &mut unlinked,
    };
    let mut code: Vec<u8> = Vec::with_capacity(ir.len() * 4);
    let mut reg_map: HashMap<String, u8> = HashMap::new();
    let mut next_reg: u16 = 0;
    let mut label_pos: HashMap<String, usize> = HashMap::new();
    let mut fixups: Vec<(usize, String)> = Vec::new();

    // Pre-bind the parameters to registers 0, 1, 2, … in declaration order.
    // Doing this before the instruction walk guarantees `run` can map
    // argument `i` to register `i`.  A duplicate parameter name (malformed
    // IR) or a function with more than 256 parameters makes the whole
    // function uncompilable — `run` would not be able to seed it consistently.
    for (name, ty) in params {
        if reg_map.contains_key(name) {
            return None;
        }
        let reg = lookup_or_alloc_var(name, &mut reg_map, &mut next_reg)?;
        // LANG83 PR6a: an `f64` parameter is loaded as its bits by
        // `PARAM_F64`, a `bool` one by `PARAM_BOOL`, every other parameter as
        // an integer by `PARAM_I64`. Every parameter gets a checked prologue
        // entry, so `run` never reads an argument any other way (see
        // `opcode::PARAM_I64`). A parameter whose type no register can carry
        // never gets here: `compile_function` refuses the function first.
        code.push(match ty.as_str() {
            "f64" => opcode::PARAM_F64,
            "bool" => opcode::PARAM_BOOL,
            _ => opcode::PARAM_I64,
        });
        code.push(reg);
    }

    // Every name needs one of the 256 registers, so a function with more is
    // refused. It has to be refused *here*: [`register_kinds`] is a fixed
    // point that takes one round per link of a `mov` chain written backwards,
    // which on untrusted IIR is quadratic unless the number of names (and so
    // of rounds) is bounded first.
    let names: HashSet<&str> = params
        .iter()
        .map(|(name, _)| name.as_str())
        .chain(ir.iter().filter_map(|i| i.dest.as_deref()))
        .collect();
    if names.len() > MAX_REGISTERS {
        return None;
    }

    // What each register holds (#18470 review), so that whatever observes a
    // value's kind sees the one the interpreter would ([`register_kinds`]).
    let kinds = register_kinds(ir, params, builtin_snapshot, callees);

    // A call's result that no register can carry (nothing, a float, a
    // string) is dropped. If anything reads that register, refuse.
    let read: HashSet<&str> =
        ir.iter().flat_map(|i| i.srcs.iter()).filter_map(CIROperand::as_var).collect();
    let unheld = |name: &str| kinds.get(name).is_some_and(|k| k & KIND_OTHER != 0);
    if ir.iter().filter_map(|i| i.dest.as_deref()).any(|d| unheld(d) && read.contains(d)) {
        return None;
    }

    // A tape is private to one activation, the VM's memory is not: a function
    // with a tape may not call one that uses memory.
    if ir.iter().any(|i| matches!(i.op.as_str(), "load_mem" | "store_mem")) {
        for i in ir.iter().filter(|i| i.op == "call") {
            let callee = i.srcs.first().and_then(CIROperand::as_var)?;
            if callees.may_touch_memory(callee) {
                return None;
            }
        }
    }

    // The IIR register names `STEP_DEF` refers to, in `NAME` order.
    let mut step_names: Vec<&str> = Vec::new();
    let mut step_ids: HashMap<&str, u16> = HashMap::new();

    // Track which builtin names this function actually uses; we'll emit
    // only those in the bytecode prefix.  Maps name → local index.
    let mut used_builtins: HashMap<String, u16> = HashMap::new();
    let mut builtin_order: Vec<String> = Vec::new();

    // The `f64` registers. The register file is i64-only, and until LANG83
    // PR6a every `f64` op refused compilation, so a function that touched a
    // float always ran on the interpreter tier. A float register is created
    // by `const_f64`, an `f64`-typed parameter, the destination of a
    // non-trapping IEEE op (`f64_add` `f64_sub` `f64_mul` `f64_div`
    // `f64_neg`, PR6c), or the destination of `int_to_real` (the LANG83
    // conversions), and holds the float's bit pattern. It may be read only
    // by an instruction that knows it holds float bits:
    //
    // | reader | writes | since |
    // |--------|--------|-------|
    // | the IEEE ops | a float register | PR6c |
    // | `f64_signbit` | an integer register | PR6c |
    // | `f64_class` `f64_digits` `f64_exp10` | an integer register | PR7b |
    // | `real_to_int_trunc` `real_to_int_floor` | an integer register | conversions |
    // | `ret_f64` | the return value (`Value::Float`) | PR6c |
    //
    // ANY other instruction that reads or writes one of these names refuses
    // the whole function, so integer code can never misread float bits as an
    // integer (`add`, `cmp_*`, `ret`, `mov`, a `call_builtin`, a branch on it
    // all fall back to the interpreter). PR6a's first reader, the float
    // writers' `CALL_BUILTIN_F64`, is gone (PR7e): a `call_builtin` of a
    // float is now refused like any other.
    let f64_vars: HashSet<&str> = params
        .iter()
        .filter(|(_, ty)| ty == "f64")
        .map(|(name, _)| name.as_str())
        .chain(
            ir.iter()
                .filter(|i| {
                    i.op == "const_f64"
                        || ieee_f64_binop(&i.op).is_some()
                        || i.op == "f64_neg"
                        || i.op == "int_to_real"
                })
                .filter_map(|i| i.dest.as_deref()),
        )
        .collect();

    // A parameter that is NOT typed `f64` is seeded by the generic integer
    // prologue (`PARAM_I64`), so its register holds an integer, not float bits.
    // If a float op or `const_f64` also writes it, `f64_vars` would claim the
    // register holds float bits from the first instruction on, and a read
    // before that write (`f64_add x <- x, 1.0`) would reinterpret the
    // integer's bits as a float: a silent wrong result. A parameter's
    // float-ness must come from its declared type, so refuse the function.
    //
    // | param type | written by an f64 op? | outcome                    |
    // |------------|-----------------------|----------------------------|
    // | `f64`      | yes or no             | compiled (PARAM_F64 seeds) |
    // | other      | no                    | compiled (integer seeding) |
    // | other      | yes                   | refused → interpreter tier |
    if params
        .iter()
        .any(|(name, ty)| ty != "f64" && f64_vars.contains(name.as_str()))
    {
        return None;
    }

    // A float operand of a PR6c op or `ret_f64`: a float register, or a
    // float literal the optimiser propagated into the instruction (loaded
    // into a fresh register as its bits). Anything else — an integer
    // register, an integer literal — is not provably a float, so the whole
    // function is refused rather than reinterpreting integer bits.
    let f64_operand = |src: &CIROperand,
                       reg_map: &mut HashMap<String, u8>,
                       next_reg: &mut u16,
                       code: &mut Vec<u8>|
     -> Option<u8> {
        match src {
            CIROperand::Var(v) if f64_vars.contains(v.as_str()) => {
                lookup_or_alloc_var(v, reg_map, next_reg)
            }
            CIROperand::Float(x) => {
                if usize::from(*next_reg) >= MAX_REGISTERS {
                    return None;
                }
                let r = *next_reg as u8;
                *next_reg += 1;
                code.push(opcode::CONST_I64);
                code.push(r);
                code.extend_from_slice(&(x.to_bits() as i64).to_le_bytes());
                Some(r)
            }
            _ => None,
        }
    };

    for instr in ir {
        if code.len() > MAX_BYTECODE_BYTES {
            return None;
        }
        let op = instr.op.as_str();

        if op == VM_STEP {
            let dest = instr.ty.as_str();
            if dest.is_empty() {
                code.push(opcode::STEP);
            } else {
                let id = match step_ids.get(dest) {
                    Some(&id) => id,
                    None => {
                        let id = u16::try_from(step_names.len()).ok()?;
                        step_names.push(dest);
                        step_ids.insert(dest, id);
                        id
                    }
                };
                code.push(opcode::STEP_DEF);
                code.extend_from_slice(&id.to_le_bytes());
            }
            continue;
        }

        // `const_f64 dest <- Float(x)` → the float's bits in an i64 register.
        if op == "const_f64" {
            let dest = instr.dest.as_deref()?;
            let CIROperand::Float(x) = instr.srcs.first()? else {
                return None; // an f64 const with a non-float literal: leave it to the VM
            };
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            code.push(opcode::CONST_I64);
            code.push(didx);
            code.extend_from_slice(&(x.to_bits() as i64).to_le_bytes());
            continue;
        }

        // LANG83 PR6c: the IEEE ops and `ret_f64`, on float registers only.
        if let Some(opc) = ieee_f64_binop(op) {
            let dest = instr.dest.as_deref()?;
            let [a, b] = instr.srcs.as_slice() else { return None };
            let a = f64_operand(a, &mut reg_map, &mut next_reg, &mut code)?;
            let b = f64_operand(b, &mut reg_map, &mut next_reg, &mut code)?;
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            code.extend_from_slice(&[opc, didx, a, b]);
            continue;
        }
        if let Some(opc) = f64_unary(op) {
            let dest = instr.dest.as_deref()?;
            // Every unary op but `f64_neg` writes an INTEGER; a name that is
            // also some float op's dest would be both, so refuse it.
            if opc != opcode::NEG_F64 && f64_vars.contains(dest) {
                return None;
            }
            let [a] = instr.srcs.as_slice() else { return None };
            let a = f64_operand(a, &mut reg_map, &mut next_reg, &mut code)?;
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            code.extend_from_slice(&[opc, didx, a]);
            continue;
        }
        // LANG83 conversions — the only instructions that cross between the
        // two register classes, so each checks BOTH sides:
        //
        // | op                  | source must be        | dest is         |
        // |---------------------|-----------------------|-----------------|
        // | `int_to_real`       | integer reg / literal | float register  |
        // | `real_to_int_trunc` | float reg / literal   | integer register|
        // | `real_to_int_floor` | float reg / literal   | integer register|
        //
        // A source of the wrong class (a float register handed to
        // `int_to_real`, an integer to a narrowing op) refuses the function:
        // reading float bits as an integer, or an integer as float bits, is
        // exactly the silent miscompile the `f64_vars` rule exists to stop.
        if op == "int_to_real" {
            let dest = instr.dest.as_deref()?;
            let [a] = instr.srcs.as_slice() else { return None };
            let a = match a {
                CIROperand::Var(v) if !f64_vars.contains(v.as_str()) => {
                    lookup_or_alloc_var(v, &mut reg_map, &mut next_reg)?
                }
                CIROperand::Int(_) => resolve_operand(a, &mut reg_map, &mut next_reg, &mut code)?,
                _ => return None,
            };
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            code.extend_from_slice(&[opcode::I64_TO_F64, didx, a]);
            continue;
        }
        if op == "real_to_int_trunc" || op == "real_to_int_floor" {
            let dest = instr.dest.as_deref()?;
            // The result is an INTEGER; a name some float op also writes
            // would be both, so refuse it (as for `f64_signbit`).
            if f64_vars.contains(dest) {
                return None;
            }
            let [a] = instr.srcs.as_slice() else { return None };
            let a = f64_operand(a, &mut reg_map, &mut next_reg, &mut code)?;
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            let opc = if op == "real_to_int_trunc" {
                opcode::F64_TO_I64_TRUNC
            } else {
                opcode::F64_TO_I64_FLOOR
            };
            code.extend_from_slice(&[opc, didx, a]);
            continue;
        }
        if op == "ret_f64" {
            let [v] = instr.srcs.as_slice() else { return None };
            let v = f64_operand(v, &mut reg_map, &mut next_reg, &mut code)?;
            code.extend_from_slice(&[opcode::RET_F64, v]);
            continue;
        }

        // LANG83 A3 `host_write_byte v`, before the float rule below: a
        // float operand is a `Trap.Type` (nothing is converted), known here
        // because a float register is only ever written by a float op.
        if op == "host_write_byte" {
            let [v] = instr.srcs.as_slice() else { return None };
            let is_float = matches!(v, CIROperand::Float(_))
                || v.as_var().is_some_and(|v| f64_vars.contains(v));
            if is_float {
                let id = interpreter_ir::exception_kind::trap_kind_id(
                    interpreter_ir::exception_kind::TRAP_TYPE,
                )?;
                code.push(opcode::TRAP);
                code.extend_from_slice(&id.to_le_bytes());
            } else {
                let v = resolve_operand(v, &mut reg_map, &mut next_reg, &mut code)?;
                code.extend_from_slice(&[opcode::HOST_WRITE, v]);
            }
            continue;
        }

        // Any other use of an f64 register refuses the function (see above).
        let touches_f64 = instr.dest.as_deref().is_some_and(|d| f64_vars.contains(d))
            || instr.srcs.iter().any(|s| s.as_var().is_some_and(|v| f64_vars.contains(v)));
        if touches_f64 {
            return None;
        }

        // Const family (any integer width or bool) → CONST_I64.
        if op.starts_with("const_") {
            let dest = instr.dest.as_deref()?;
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            let n = match instr.srcs.first()? {
                CIROperand::Int(n) => *n,
                CIROperand::Bool(b) => *b as i64,
                _ => return None,
            };
            code.push(opcode::CONST_I64);
            code.push(didx);
            code.extend_from_slice(&n.to_le_bytes());
            continue;
        }

        if op == "mov" {
            let dest = instr.dest.as_deref()?;
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            let s = resolve_operand(instr.srcs.first()?, &mut reg_map, &mut next_reg, &mut code)?;
            code.push(opcode::MOV);
            code.push(didx);
            code.push(s);
            continue;
        }

        // Arithmetic — accept any integer-width suffix.
        if op.starts_with("add_") || op.starts_with("sub_")
            || op.starts_with("mul_") || op.starts_with("div_")
        {
            let bin_opc = if op.starts_with("add_") {
                opcode::ADD_I64
            } else if op.starts_with("sub_") {
                opcode::SUB_I64
            } else if op.starts_with("mul_") {
                opcode::MUL_I64
            } else {
                opcode::DIV_I64
            };
            // Refuse float arithmetic — we carry everything as i64.
            if op.ends_with("_f32") || op.ends_with("_f64") {
                return None;
            }
            let dest = instr.dest.as_deref()?;
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            let a = resolve_operand(instr.srcs.first()?, &mut reg_map, &mut next_reg, &mut code)?;
            let b = resolve_operand(instr.srcs.get(1)?, &mut reg_map, &mut next_reg, &mut code)?;
            code.push(bin_opc);
            code.push(didx);
            code.push(a);
            code.push(b);
            emit_width_mask(&mut code, didx, op);
            continue;
        }

        // LANG83 A3 `host_read_byte [eof]`. The shape and type-hint rules are
        // the shared ones (`interpreter_ir::host_ops`), so an `any`-typed or
        // too-narrow dest is refused here as everywhere else.
        if op == "host_read_byte" {
            let dest = instr.dest.as_deref()?;
            let eof = match instr.srcs.as_slice() {
                [] => None,
                [CIROperand::Int(n)] => Some(interpreter_ir::Operand::Int(*n)),
                _ => return None,
            };
            let iir = interpreter_ir::IIRInstr::new(
                op,
                Some(dest.to_string()),
                eof.into_iter().collect(),
                instr.ty.as_str(),
            );
            let end = interpreter_ir::host_ops::read_byte_end_value(&iir).ok()?;
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            code.extend_from_slice(&[opcode::HOST_READ, didx]);
            code.extend_from_slice(&end.to_le_bytes());
            continue;
        }

        // Globals live in the VM, and only integers and booleans fit a
        // register.
        if op == "global_load" || op == "global_store" {
            let name = instr.srcs.first()?.as_var()?;
            let len = u16::try_from(name.len()).ok()?;
            let (opc, reg, kind) = if op == "global_load" {
                // Only a load hinted integer or boolean. `f64` (a loaded
                // value's register is never a float register), `str` and
                // `any` — which is also what a type seen only by the
                // profiler becomes — stay on the interpreter tier.
                if instr.ty != "bool" && !integer_type(&instr.ty) {
                    return None;
                }
                let dest = instr.dest.as_deref()?;
                let reg = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
                // A load takes either word, whatever its hint (see
                // `opcode::GLOBAL_LOAD`); `register_kinds` marks it unknown,
                // so nothing below can observe its kind.
                (opcode::GLOBAL_LOAD, reg, ARG_EITHER)
            } else {
                let value = instr.srcs.get(1)?;
                let kind = arg_kind(operand_kind(value, &kinds))?;
                let reg = resolve_operand(value, &mut reg_map, &mut next_reg, &mut code)?;
                (opcode::GLOBAL_STORE, reg, kind)
            };
            code.extend_from_slice(&[opc, reg, kind]);
            code.extend_from_slice(&len.to_le_bytes());
            code.extend_from_slice(name.as_bytes());
            continue;
        }

        if op.starts_with("and_") {
            let dest = instr.dest.as_deref()?;
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            let a = resolve_operand(instr.srcs.first()?, &mut reg_map, &mut next_reg, &mut code)?;
            let b = resolve_operand(instr.srcs.get(1)?, &mut reg_map, &mut next_reg, &mut code)?;
            code.extend_from_slice(&[opcode::AND_I64, didx, a, b]);
            emit_width_mask(&mut code, didx, op);
            continue;
        }

        // LANG83 PR1b floor division. These names reach CIR unchanged
        // (`specialise` only type-suffixes the classic binary ops), and they
        // are deliberately type-first so the `div_` prefix arm above can
        // never claim them.
        if op == "i64_div_floor" || op == "i64_mod_floor" {
            let dest = instr.dest.as_deref()?;
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            let a = resolve_operand(instr.srcs.first()?, &mut reg_map, &mut next_reg, &mut code)?;
            let b = resolve_operand(instr.srcs.get(1)?, &mut reg_map, &mut next_reg, &mut code)?;
            code.push(if op == "i64_div_floor" { opcode::DIV_FLOOR_I64 } else { opcode::MOD_FLOOR_I64 });
            code.push(didx);
            code.push(a);
            code.push(b);
            continue;
        }

        // LANG83 PR4 overflow-checked arithmetic. Like the floor ops, these
        // names reach CIR unchanged and are type-first, so the `add_`/`sub_`/
        // `mul_`/`neg_` arms (which wrap, and mask narrow widths) can never
        // claim them.
        if let Some(opc) = match op {
            "i64_add_ovf" => Some(opcode::ADD_OVF_I64),
            "i64_sub_ovf" => Some(opcode::SUB_OVF_I64),
            "i64_mul_ovf" => Some(opcode::MUL_OVF_I64),
            _ => None,
        } {
            let dest = instr.dest.as_deref()?;
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            let a = resolve_operand(instr.srcs.first()?, &mut reg_map, &mut next_reg, &mut code)?;
            let b = resolve_operand(instr.srcs.get(1)?, &mut reg_map, &mut next_reg, &mut code)?;
            code.extend_from_slice(&[opc, didx, a, b]);
            continue;
        }
        if op == "i64_neg_ovf" {
            let dest = instr.dest.as_deref()?;
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            let a = resolve_operand(instr.srcs.first()?, &mut reg_map, &mut next_reg, &mut code)?;
            code.extend_from_slice(&[opcode::NEG_OVF_I64, didx, a]);
            continue;
        }

        // LANG83 PR1b `trap "<kind>"`: the kind (an IIR `Operand::Str`, lifted
        // to a CIR `Var`) must be in the closed table; anything else is
        // malformed IR and refuses compilation.
        if op == "trap" {
            let kind = instr.srcs.first()?.as_var()?;
            let id = interpreter_ir::exception_kind::trap_kind_id(kind)?;
            code.push(opcode::TRAP);
            code.extend_from_slice(&id.to_le_bytes());
            continue;
        }

        if op.starts_with("neg_") {
            if op.ends_with("_f32") || op.ends_with("_f64") {
                return None;
            }
            let dest = instr.dest.as_deref()?;
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            let s = resolve_operand(instr.srcs.first()?, &mut reg_map, &mut next_reg, &mut code)?;
            code.push(opcode::NEG_I64);
            code.push(didx);
            code.push(s);
            emit_width_mask(&mut code, didx, op);
            continue;
        }

        // Comparisons — accept any integer-width or bool suffix.
        if let Some(cmp_op) = parse_cmp_op(op) {
            // Equality sees kinds (`Bool(false) != Int(0)`) but the compiled
            // comparison sees words, so an operand of unknown kind refuses the
            // function. (Two operands of *known*, different kinds still
            // compare as words; that predates the kind analysis.)
            if cmp_op == opcode::CMP_EQ_I64 || cmp_op == opcode::CMP_NE_I64 {
                for side in instr.srcs.iter().take(2) {
                    arg_kind(operand_kind(side, &kinds))?;
                }
            }
            let dest = instr.dest.as_deref()?;
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            let a = resolve_operand(instr.srcs.first()?, &mut reg_map, &mut next_reg, &mut code)?;
            let b = resolve_operand(instr.srcs.get(1)?, &mut reg_map, &mut next_reg, &mut code)?;
            code.push(cmp_op);
            code.push(didx);
            code.push(a);
            code.push(b);
            continue;
        }

        if op == "label" {
            let name = instr.srcs.first()?.as_var()?.to_string();
            label_pos.insert(name, code.len());
            continue;
        }

        if op == "jmp" {
            let target = instr.srcs.first()?.as_var()?.to_string();
            code.push(opcode::JMP);
            let placeholder = code.len();
            code.extend_from_slice(&[0u8, 0u8]);
            fixups.push((placeholder, target));
            continue;
        }

        if op == "jmp_if_true" || op == "jmp_if_false" {
            let cond = resolve_operand(
                instr.srcs.first()?, &mut reg_map, &mut next_reg, &mut code,
            )?;
            let target = instr.srcs.get(1)?.as_var()?.to_string();
            code.push(if op == "jmp_if_true" {
                opcode::JMP_IF_TRUE
            } else {
                opcode::JMP_IF_FALSE
            });
            code.push(cond);
            let placeholder = code.len();
            code.extend_from_slice(&[0u8, 0u8]);
            fixups.push((placeholder, target));
            continue;
        }

        // load_mem / store_mem — only valid when a tape is configured.
        if op == "load_mem" {
            if !has_linear_memory {
                return None;
            }
            let dest = instr.dest.as_deref()?;
            let didx = lookup_or_alloc_var(dest, &mut reg_map, &mut next_reg)?;
            let addr = resolve_operand(
                instr.srcs.first()?, &mut reg_map, &mut next_reg, &mut code,
            )?;
            code.push(opcode::LOAD_MEM);
            code.push(didx);
            code.push(addr);
            continue;
        }
        if op == "store_mem" {
            // A tape cell is a byte, and `load_mem` reads it back as an
            // integer; a stored boolean would change kind on the way.
            if !has_linear_memory || operand_kind(instr.srcs.get(1)?, &kinds) != KIND_INT {
                return None;
            }
            let addr = resolve_operand(
                instr.srcs.first()?, &mut reg_map, &mut next_reg, &mut code,
            )?;
            let v = resolve_operand(
                instr.srcs.get(1)?, &mut reg_map, &mut next_reg, &mut code,
            )?;
            code.push(opcode::STORE_MEM);
            code.push(addr);
            code.push(v);
            continue;
        }

        if op == "call" {
            if !linked {
                return None;
            }
            let (callee, args) = instr.srcs.split_first()?;
            let callee = callee.as_var()?;
            let n_args = u8::try_from(args.len()).ok()?;
            let mut operands = Vec::with_capacity(args.len());
            for arg in args {
                let kind = arg_kind(operand_kind(arg, &kinds))?;
                let reg = resolve_operand(arg, &mut reg_map, &mut next_reg, &mut code)?;
                operands.push((reg, kind));
            }
            let (dst, kind) = match instr.dest.as_deref() {
                Some(d) if !unheld(d) => {
                    let reg = lookup_or_alloc_var(d, &mut reg_map, &mut next_reg)?;
                    let kind = match kinds.get(d).copied() {
                        Some(KIND_BOOL) => ARG_BOOL,
                        Some(KIND_MIXED) => ARG_EITHER,
                        _ => ARG_INT,
                    };
                    (reg, kind)
                }
                _ => (0xFF, ARG_INT),
            };
            code.extend_from_slice(&[opcode::CALL, dst, kind, n_args]);
            for (reg, kind) in operands {
                code.extend_from_slice(&[reg, kind]);
            }
            write_name(&mut code, callee)?;
            write_name(&mut code, instr.dest.as_deref().unwrap_or_default())?;
            continue;
        }

        if op == "call_builtin" {
            let name = instr.srcs.first()?.as_var()?.to_string();
            // Look up the builtin in the snapshot to ensure it's
            // registered.  If not, refuse to compile so the interpreter
            // path can handle it.
            let &returns_int = builtin_snapshot.get(&name)?;
            // Assign a local index for this name.
            let idx = if let Some(&i) = used_builtins.get(&name) {
                i
            } else {
                let i = builtin_order.len() as u16;
                used_builtins.insert(name.clone(), i);
                builtin_order.push(name.clone());
                i
            };

            // Encode args (everything after srcs[0] = name), noting which
            // are booleans: those reach the builtin as `Value::Bool`, as the
            // interpreter would pass them (`CALL_BUILTIN_KINDS`).
            let mut arg_regs: Vec<u8> = Vec::with_capacity(instr.srcs.len().saturating_sub(1));
            let mut arg_kinds: Vec<u8> = Vec::with_capacity(arg_regs.capacity());
            for arg in instr.srcs.iter().skip(1) {
                let r = resolve_operand(arg, &mut reg_map, &mut next_reg, &mut code)?;
                arg_regs.push(r);
                arg_kinds.push(arg_kind(operand_kind(arg, &kinds))?);
            }
            let dst_byte = match instr.dest.as_deref() {
                Some(d) => lookup_or_alloc_var(d, &mut reg_map, &mut next_reg)?,
                None => 0xFFu8,
            };
            if arg_regs.len() > 255 {
                return None;
            }
            let bool_result = instr.ty == "bool" && instr.dest.is_some();
            // A declared-integer builtin typed `bool` contradicts itself; the
            // interpreter runs it rather than compiled code failing mid-run.
            if bool_result && returns_int {
                return None;
            }
            let int_result = returns_int && instr.ty == "any" && instr.dest.is_some();
            if bool_result || int_result || arg_kinds.contains(&ARG_BOOL) {
                code.push(if bool_result {
                    opcode::CALL_BUILTIN_BOOL
                } else if int_result {
                    opcode::CALL_BUILTIN_INT
                } else {
                    opcode::CALL_BUILTIN_KINDS
                });
                code.extend_from_slice(&idx.to_le_bytes());
                code.push(dst_byte);
                code.push(arg_regs.len() as u8);
                for (r, k) in arg_regs.iter().zip(&arg_kinds) {
                    code.push(*r);
                    code.push(*k);
                }
            } else {
                code.push(opcode::CALL_BUILTIN);
                code.extend_from_slice(&idx.to_le_bytes());
                code.push(dst_byte);
                code.push(arg_regs.len() as u8);
                code.extend_from_slice(&arg_regs);
            }
            continue;
        }

        // Returns — keep bool returns distinct from integer returns so a JIT
        // call remains type-compatible with VM comparisons and branches.
        if op == "ret_void" {
            code.push(opcode::RET_VOID);
            continue;
        }
        if op.starts_with("ret_") {
            if op.ends_with("_f32") || op.ends_with("_f64") {
                return None;
            }
            // The interpreter's `ret` hands back the value as it is, so the
            // register's kind picks the opcode, not the `ret_*` suffix: an
            // `and_bool` result returned by `ret_bool` is still an `Int`.
            let value = instr.srcs.first()?;
            let opc = match arg_kind(operand_kind(value, &kinds))? {
                ARG_BOOL => opcode::RET_BOOL,
                _ => opcode::RET_I64,
            };
            let v = resolve_operand(value, &mut reg_map, &mut next_reg, &mut code)?;
            code.extend_from_slice(&[opc, v]);
            continue;
        }

        // Unknown opcode — refuse.
        return None;
    }

    // Patch label fixups.
    for (placeholder, target) in fixups {
        let target_pos = label_pos.get(&target)?;
        let from = (placeholder + 2) as isize;
        let to = *target_pos as isize;
        let off = to - from;
        if !(i16::MIN as isize..=i16::MAX as isize).contains(&off) {
            return None;
        }
        let off16 = (off as i16).to_le_bytes();
        code[placeholder] = off16[0];
        code[placeholder + 1] = off16[1];
    }

    // Name the registers after the parameter prologue (two bytes each). Jumps
    // are relative and the body moves as one, so no offset changes.
    let mut names: Vec<u8> = Vec::new();
    for name in step_names {
        names.push(opcode::NAME);
        write_name(&mut names, name)?;
    }
    let prologue = params.len() * 2;
    code.splice(prologue..prologue, names);

    // Prepend the builtin name table.
    let mut out: Vec<u8> = Vec::with_capacity(code.len() + 2 + builtin_order.len() * 16);
    out.extend_from_slice(&(builtin_order.len() as u16).to_le_bytes());
    for name in &builtin_order {
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
    }
    out.extend_from_slice(&code);

    Some(out)
}

/// Parse a `cmp_*_*` mnemonic into its opcode, accepting any integer
/// width or bool suffix.
fn parse_cmp_op(op: &str) -> Option<u8> {
    if !op.starts_with("cmp_") {
        return None;
    }
    // Must end with one of the supported type suffixes.
    let supported_suffix = ["_i8", "_i16", "_i32", "_i64",
                            "_u8", "_u16", "_u32", "_u64",
                            "_bool"];
    if !supported_suffix.iter().any(|s| op.ends_with(s)) {
        return None;
    }
    if op.starts_with("cmp_eq_") { return Some(opcode::CMP_EQ_I64); }
    if op.starts_with("cmp_ne_") { return Some(opcode::CMP_NE_I64); }
    if op.starts_with("cmp_lt_") { return Some(opcode::CMP_LT_I64); }
    if op.starts_with("cmp_le_") { return Some(opcode::CMP_LE_I64); }
    if op.starts_with("cmp_gt_") { return Some(opcode::CMP_GT_I64); }
    if op.starts_with("cmp_ge_") { return Some(opcode::CMP_GE_I64); }
    None
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use vm_core::core::VMCore;
    use crate::cir::CIRInstr;

    fn jit_no_builtins() -> GenericCirJit {
        GenericCirJit::new()
    }

    /// Counts the questions [`register_kinds`] asks: one per `call` per round
    /// of its fixed point.
    struct CountingCallees(usize);

    impl Callees for CountingCallees {
        fn return_kinds(&mut self, _callee: &str, _args: &[u8]) -> u8 {
            self.0 += 1;
            KIND_INT
        }

        fn may_touch_memory(&mut self, _callee: &str) -> bool {
            false
        }
    }

    /// `v0 = v1; v1 = v2; …; vn = call f; ret v0`: one round settles one name.
    fn backwards_chain(n: usize) -> Vec<CIRInstr> {
        let var = |i: usize| CIROperand::Var(format!("v{i}"));
        let mut ir: Vec<CIRInstr> = (0..n)
            .map(|i| CIRInstr::new("mov", Some(format!("v{i}")), vec![var(i + 1)], "i64"))
            .collect();
        let f = vec![CIROperand::Var("f".into())];
        ir.push(CIRInstr::new("call", Some(format!("v{n}")), f, "i64"));
        ir.push(CIRInstr::new("ret_i64", None::<&str>, vec![var(0)], "i64"));
        ir
    }

    /// Too many names to have registers for: refused before the quadratic
    /// fixed point over their kinds is entered at all.
    #[test]
    fn a_backwards_chain_of_too_many_names_is_refused_before_it_is_solved() {
        let compile = |n: usize| {
            let mut callees = CountingCallees(0);
            let bin = compile_to_bytecode(
                &backwards_chain(n),
                &HashMap::new(),
                false,
                &[],
                Some(&mut callees),
            );
            (bin.is_some(), callees.0)
        };
        assert_eq!(compile(50_000), (false, 0));
        // 257 names is one too many; 256 compile, at a round per name.
        assert_eq!(compile(MAX_REGISTERS), (false, 0));
        let (compiled, rounds) = compile(MAX_REGISTERS - 1);
        assert!(compiled);
        assert!(rounds > MAX_REGISTERS - 1, "{rounds}");

        // Negative control: the fixed point itself has no bound of its own.
        let ir = backwards_chain(2_000);
        let mut callees = CountingCallees(0);
        register_kinds(&ir, &[], &HashMap::new(), &mut callees);
        assert!(callees.0 > 2_000, "{}", callees.0);
    }

    #[test]
    fn name_is_generic_cir_jit() {
        assert_eq!(jit_no_builtins().name(), "generic-cir-jit");
    }

    #[test]
    fn compile_const_i64_then_ret_i64() {
        let cir = vec![
            CIRInstr::new("const_i64", Some("v0"), vec![CIROperand::Int(42)], "i64"),
            CIRInstr::new("ret_i64",   None::<&str>, vec![CIROperand::Var("v0".into())], "i64"),
        ];
        let j = jit_no_builtins();
        let bin = j.compile(&cir).unwrap();
        assert_eq!(j.run(&bin, &[]).as_i64(), Some(42));
    }

    #[test]
    fn add_i64_works() {
        let cir = vec![
            CIRInstr::new("const_i64", Some("a"), vec![CIROperand::Int(30)], "i64"),
            CIRInstr::new("const_i64", Some("b"), vec![CIROperand::Int(12)], "i64"),
            CIRInstr::new("add_i64",   Some("c"),
                vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())], "i64"),
            CIRInstr::new("ret_i64",   None::<&str>, vec![CIROperand::Var("c".into())], "i64"),
        ];
        let j = jit_no_builtins();
        let bin = j.compile(&cir).unwrap();
        assert_eq!(j.run(&bin, &[]).as_i64(), Some(42));
    }

    // ---- E2: narrow-width register arithmetic wraps in the compiled tier ----

    /// Compile `op a b` (binary) at the given CIR width and run it.
    fn run_binop(op: &str, a: i64, b: i64) -> i64 {
        let cir = vec![
            CIRInstr::new("const_i64", Some("a"), vec![CIROperand::Int(a)], "i64"),
            CIRInstr::new("const_i64", Some("b"), vec![CIROperand::Int(b)], "i64"),
            CIRInstr::new(op, Some("c"),
                vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())], "i64"),
            CIRInstr::new("ret_i64", None::<&str>, vec![CIROperand::Var("c".into())], "i64"),
        ];
        let j = jit_no_builtins();
        let bin = j.compile(&cir).expect("compiles");
        j.run(&bin, &[]).as_i64().expect("i64 result")
    }

    /// Run a compiled `op(a, b)` and return the result or the error slot.
    fn run_trapping_binop(op: &str, a: i64, b: i64) -> Result<i64, String> {
        let cir = vec![
            CIRInstr::new("const_i64", Some("a"), vec![CIROperand::Int(a)], "i64"),
            CIRInstr::new("const_i64", Some("b"), vec![CIROperand::Int(b)], "i64"),
            CIRInstr::new(op, Some("c"),
                vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())], "i64"),
            CIRInstr::new("ret_i64", None::<&str>, vec![CIROperand::Var("c".into())], "i64"),
        ];
        let j = jit_no_builtins();
        let bin = j.compile(&cir).expect("LANG83 floor ops compile to JIT bytecode");
        let v = j.run(&bin, &[]);
        let err = j.error.lock().unwrap().take();
        match err {
            Some(e) => Err(e),
            None => Ok(v.as_i64().expect("i64 result")),
        }
    }

    #[test]
    fn floor_div_and_mod_follow_the_sign_table_in_compiled_jit() {
        for (a, b, q, r) in [(7, 2, 3, 1), (-7, 2, -4, 1), (7, -2, -4, -1), (-7, -2, 3, -1), (6, -3, -2, 0)] {
            assert_eq!(run_trapping_binop("i64_div_floor", a, b), Ok(q), "{a} // {b}");
            assert_eq!(run_trapping_binop("i64_mod_floor", a, b), Ok(r), "{a} % {b}");
        }
        assert_eq!(run_trapping_binop("i64_div_floor", i64::MIN, 1), Ok(i64::MIN));
        assert_eq!(run_trapping_binop("i64_mod_floor", i64::MIN, -1), Ok(0));
    }

    #[test]
    fn floor_div_and_mod_trap_with_defined_kinds_in_compiled_jit() {
        assert_eq!(run_trapping_binop("i64_div_floor", 1, 0), Err("trap: Trap.DivZero".into()));
        assert_eq!(run_trapping_binop("i64_mod_floor", 1, 0), Err("trap: Trap.DivZero".into()));
        assert_eq!(run_trapping_binop("i64_div_floor", i64::MIN, -1), Err("trap: Trap.Overflow".into()));
    }

    #[test]
    fn checked_ops_compute_exactly_or_trap_overflow_in_compiled_jit() {
        const MAX: i64 = i64::MAX;
        const MIN: i64 = i64::MIN;
        let overflow = Err("trap: Trap.Overflow".to_string());
        assert_eq!(run_trapping_binop("i64_add_ovf", MAX - 1, 1), Ok(MAX));
        assert_eq!(run_trapping_binop("i64_add_ovf", MAX, 1), overflow);
        assert_eq!(run_trapping_binop("i64_add_ovf", MIN, -1), overflow);
        assert_eq!(run_trapping_binop("i64_sub_ovf", MIN + 1, 1), Ok(MIN));
        assert_eq!(run_trapping_binop("i64_sub_ovf", MIN, 1), overflow);
        assert_eq!(run_trapping_binop("i64_sub_ovf", MAX, -1), overflow);
        assert_eq!(run_trapping_binop("i64_mul_ovf", -(1 << 32), 1 << 31), Ok(MIN));
        assert_eq!(run_trapping_binop("i64_mul_ovf", 1 << 32, 1 << 31), overflow);
        assert_eq!(run_trapping_binop("i64_mul_ovf", MIN, -1), overflow);
        assert_eq!(run_trapping_binop("i64_mul_ovf", -1, MIN), overflow);
    }

    #[test]
    fn neg_ovf_traps_only_for_min_in_compiled_jit() {
        let run = |a: i64| {
            let cir = vec![
                CIRInstr::new("const_i64", Some("a"), vec![CIROperand::Int(a)], "i64"),
                CIRInstr::new("i64_neg_ovf", Some("c"), vec![CIROperand::Var("a".into())], "i64"),
                CIRInstr::new("ret_i64", None::<&str>, vec![CIROperand::Var("c".into())], "i64"),
            ];
            let j = jit_no_builtins();
            let bin = j.compile(&cir).expect("i64_neg_ovf compiles to JIT bytecode");
            let v = j.run(&bin, &[]);
            let err = j.error.lock().unwrap().take();
            match err {
                Some(e) => Err(e),
                None => Ok(v.as_i64().expect("i64 result")),
            }
        };
        assert_eq!(run(i64::MAX), Ok(-i64::MAX));
        assert_eq!(run(0), Ok(0));
        assert_eq!(run(i64::MIN), Err("trap: Trap.Overflow".into()));
    }

    /// The checked ops get their own opcodes — never the wrapping `ADD_I64`
    /// family a `add_` prefix match would have produced.
    #[test]
    fn checked_ops_compile_to_their_own_opcodes() {
        for (op, opc) in [
            ("i64_add_ovf", opcode::ADD_OVF_I64),
            ("i64_sub_ovf", opcode::SUB_OVF_I64),
            ("i64_mul_ovf", opcode::MUL_OVF_I64),
        ] {
            let cir = vec![
                CIRInstr::new(op, Some("c"), vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())], "i64"),
                CIRInstr::new("ret_i64", None::<&str>, vec![CIROperand::Var("c".into())], "i64"),
            ];
            let bin = jit_no_builtins().compile(&cir).expect("compiles");
            // [u16 n_builtins = 0] then the op: dst c=r0, a=r1, b=r2.
            assert_eq!(&bin[2..6], &[opc, 0, 1, 2], "{op}");
        }
        // A truncated checked op in a hostile binary fails closed, not panics.
        let j = jit_no_builtins();
        j.run(&[0, 0, opcode::MUL_OVF_I64, 0], &[]);
        let err = j.error.lock().unwrap().take();
        assert!(err.is_some_and(|e| e.contains("truncated")), "truncated op must fail closed");
    }

    #[test]
    fn trap_compiles_to_a_trap_opcode_and_reports_its_kind() {
        let cir = vec![
            CIRInstr::new("trap", None::<&str>, vec![CIROperand::Var("Trap.User".into())], "void"),
            CIRInstr::new("ret_void", None::<&str>, vec![], "void"),
        ];
        let j = jit_no_builtins();
        let bin = j.compile(&cir).expect("trap compiles");
        // [u16 n_builtins = 0] then TRAP + kind id 6 (Trap.User) little-endian.
        assert_eq!(&bin[..7], &[0, 0, opcode::TRAP, 6, 0, 0, 0]);
        j.run(&bin, &[]);
        let err = j.error.lock().unwrap().take();
        assert_eq!(err, Some("trap: Trap.User".into()));
        // An unregistered kind is malformed IR: the JIT refuses to compile it.
        let bad = vec![CIRInstr::new("trap", None::<&str>, vec![CIROperand::Var("Nope".into())], "void")];
        assert!(j.compile(&bad).is_none());
    }

    #[test]
    fn u8_arithmetic_wraps_in_compiled_jit() {
        assert_eq!(run_binop("add_u8", 200, 100), 44);   // 300 & 0xFF
        assert_eq!(run_binop("mul_u8", 16, 16), 0);      // 256 & 0xFF
        assert_eq!(run_binop("sub_u8", 0, 1), 255);      // -1 & 0xFF
        assert_eq!(run_binop("add_u8", 255, 1), 0);      // cell wrap
    }

    #[test]
    fn u16_and_u32_wrap_in_compiled_jit() {
        assert_eq!(run_binop("add_u16", 60000, 10000), 70000 & 0xFFFF); // 4464
        assert_eq!(run_binop("mul_u32", 0x1_0000, 0x1_0000), 0);        // 2^32 & 0xFFFF_FFFF
    }

    #[test]
    fn u4_arithmetic_masks_at_the_compiled_boundary() {
        // Check the shared mask beyond the source-level addition canary:
        // subtraction also exercises a negative intermediate, multiplication
        // values much larger than a nibble. The oracle uses Euclidean modulo.
        for a in 0_i64..16 {
            for b in 0_i64..16 {
                assert_eq!(run_binop("add_u4", a, b), (a + b) % 16);
                assert_eq!(run_binop("sub_u4", a, b), (a - b).rem_euclid(16));
                assert_eq!(run_binop("mul_u4", a, b), (a * b) % 16);
            }
        }
    }

    #[test]
    fn neg_u8_wraps_in_compiled_jit() {
        // neg is unary: -a masked to a byte.  -5 & 0xFF == 251.
        let cir = vec![
            CIRInstr::new("const_i64", Some("a"), vec![CIROperand::Int(5)], "i64"),
            CIRInstr::new("neg_u8", Some("c"), vec![CIROperand::Var("a".into())], "i64"),
            CIRInstr::new("ret_i64", None::<&str>, vec![CIROperand::Var("c".into())], "i64"),
        ];
        let j = jit_no_builtins();
        let bin = j.compile(&cir).expect("compiles");
        assert_eq!(j.run(&bin, &[]).as_i64(), Some(251));
    }

    #[test]
    fn i64_width_does_not_mask_in_compiled_jit() {
        // The mask only fires for narrow unsigned suffixes; i64 keeps full width.
        assert_eq!(run_binop("add_i64", 200, 100), 300);
        assert_eq!(run_binop("mul_i64", 16, 16), 256);
    }

    /// `double(x) -> x + x`, compiled via `compile_function` so its single
    /// parameter is bound to register 0, then run with `x = 21`.  This is the
    /// regression test for the param-seeding fix: before it, `run` ignored its
    /// `args` and `x` read as the zero-initialised register, so the function
    /// returned 0 instead of 42.  (Nib's `double(21)` on the JIT was the
    /// real-world symptom.)
    #[test]
    fn compiled_function_reads_its_argument() {
        let cir = vec![
            CIRInstr::new("add_i64", Some("r"),
                vec![CIROperand::Var("x".into()), CIROperand::Var("x".into())], "i64"),
            CIRInstr::new("ret_i64", None::<&str>, vec![CIROperand::Var("r".into())], "i64"),
        ];
        let params = vec![("x".to_string(), "i64".to_string())];
        let ctx = FunctionContext { name: "double", params: &params, return_type: "i64" };
        let j = jit_no_builtins();
        let bin = j.compile_function(&ctx, &cir).unwrap();
        assert_eq!(j.run(&bin, &[Value::Int(21)]).as_i64(), Some(42));
        // A bare `compile` (no param context) leaves `x` an unbound register,
        // so the same body returns 0 — the contrast the fix turns on.
        let bin0 = j.compile(&cir).unwrap();
        assert_eq!(j.run(&bin0, &[Value::Int(21)]).as_i64(), Some(0));
    }

    #[test]
    fn compiled_boolean_function_preserves_boolean_return_type() {
        // A caller can compare a procedure result with a boolean literal only
        // when the compiled tier returns `Value::Bool`, not its integer carrier.
        let cir = vec![
            CIRInstr::new("const_bool", Some("result"), vec![CIROperand::Bool(false)], "bool"),
            CIRInstr::new(
                "cmp_eq_bool",
                Some("inverted"),
                vec![CIROperand::Var("p".into()), CIROperand::Bool(false)],
                "bool",
            ),
            CIRInstr::new(
                "mov",
                Some("result"),
                vec![CIROperand::Var("inverted".into())],
                "bool",
            ),
            CIRInstr::new(
                "ret_bool",
                None::<&str>,
                vec![CIROperand::Var("result".into())],
                "bool",
            ),
        ];
        let params = vec![("p".to_string(), "bool".to_string())];
        let ctx = FunctionContext { name: "neg", params: &params, return_type: "bool" };
        let j = jit_no_builtins();
        let bin = j.compile_function(&ctx, &cir).expect("compiles");

        assert_eq!(j.run(&bin, &[Value::Bool(false)]), Value::Bool(true));
        assert_eq!(j.run(&bin, &[Value::Bool(true)]), Value::Bool(false));
    }

    /// Two parameters must land in declaration order — argument `i` → register
    /// `i` — even when the body references the *second* parameter first.
    /// `sub(a, b) -> a - b` referenced as `b`-first would scramble the result
    /// if `run` keyed off first-appearance instead of the pre-bound param regs.
    #[test]
    fn two_params_map_to_args_in_declaration_order() {
        let cir = vec![
            // Reference `b` before `a` to prove ordering comes from the param
            // pre-binding, not from first-use in the body.
            CIRInstr::new("sub_i64", Some("r"),
                vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())], "i64"),
            CIRInstr::new("ret_i64", None::<&str>, vec![CIROperand::Var("r".into())], "i64"),
        ];
        let params = vec![("a".to_string(), "i64".to_string()),
                          ("b".to_string(), "i64".to_string())];
        let ctx = FunctionContext { name: "sub", params: &params, return_type: "i64" };
        let j = jit_no_builtins();
        let bin = j.compile_function(&ctx, &cir).unwrap();
        // sub(50, 8) = 42, not 8 - 50.
        assert_eq!(j.run(&bin, &[Value::Int(50), Value::Int(8)]).as_i64(), Some(42));
    }

    /// A duplicate parameter name is malformed IR — `compile_function` must
    /// refuse it rather than silently alias two params to one register.
    #[test]
    fn duplicate_parameter_name_is_uncompilable() {
        let cir = vec![
            CIRInstr::new("ret_i64", None::<&str>, vec![CIROperand::Var("x".into())], "i64"),
        ];
        let params = vec![("x".to_string(), "i64".to_string()),
                          ("x".to_string(), "i64".to_string())];
        let ctx = FunctionContext { name: "bad", params: &params, return_type: "i64" };
        assert!(jit_no_builtins().compile_function(&ctx, &cir).is_none());
    }

    #[test]
    fn builtin_dispatch_to_registered_callback() {
        let captured: Arc<Mutex<Vec<i64>>> = Arc::new(Mutex::new(Vec::new()));
        let j = GenericCirJit::new();
        {
            let captured = Arc::clone(&captured);
            j.register_builtin("record", move |args| {
                let n = args.first().and_then(|v| v.as_i64()).unwrap_or(0);
                captured.lock().unwrap().push(n);
                Value::Null
            });
        }
        let cir = vec![
            CIRInstr::new("const_i64", Some("x"), vec![CIROperand::Int(7)], "i64"),
            CIRInstr::new("call_builtin", None::<&str>,
                vec![CIROperand::Var("record".into()), CIROperand::Var("x".into())],
                "void"),
            CIRInstr::new("ret_void", None::<&str>, vec![], "void"),
        ];
        let bin = j.compile(&cir).unwrap();
        j.run(&bin, &[]);
        assert_eq!(*captured.lock().unwrap(), vec![7]);
    }

    /// A callback that records an error through `error_handle` stops the run
    /// right after its `CALL_BUILTIN`: the next builtin is never called, and
    /// the message is what `take_error` reports.
    #[test]
    fn a_callback_that_records_an_error_stops_the_run() {
        let captured: Arc<Mutex<Vec<i64>>> = Arc::new(Mutex::new(Vec::new()));
        let j = GenericCirJit::new();
        {
            let slot = j.error_handle();
            j.register_builtin("fail", move |_| {
                slot.lock().unwrap().get_or_insert_with(|| "type error: not a pair".into());
                Value::Int(0)
            });
            let captured = Arc::clone(&captured);
            j.register_builtin("record", move |args| {
                captured.lock().unwrap().push(args.first().and_then(|v| v.as_i64()).unwrap_or(0));
                Value::Null
            });
        }
        let cir = vec![
            CIRInstr::new("const_i64", Some("x"), vec![CIROperand::Int(7)], "i64"),
            CIRInstr::new("call_builtin", Some("y"),
                vec![CIROperand::Var("fail".into()), CIROperand::Var("x".into())], "i64"),
            CIRInstr::new("call_builtin", None::<&str>,
                vec![CIROperand::Var("record".into()), CIROperand::Var("y".into())], "void"),
            CIRInstr::new("ret_void", None::<&str>, vec![], "void"),
        ];
        let bin = j.compile(&cir).unwrap();
        j.run(&bin, &[]);
        assert!(captured.lock().unwrap().is_empty(), "the run went on after the error");
        assert!(matches!(j.take_error(), Some(VMError::Custom(m)) if m.contains("not a pair")));
    }

    #[test]
    fn unregistered_builtin_refuses_compile() {
        let j = jit_no_builtins();
        let cir = vec![CIRInstr::new(
            "call_builtin",
            None::<&str>,
            vec![CIROperand::Var("nope".into())],
            "void",
        )];
        assert!(j.compile(&cir).is_none());
    }

    #[test]
    fn float_arith_refuses_compile() {
        let j = jit_no_builtins();
        let cir = vec![CIRInstr::new(
            "add_f64",
            Some("v"),
            vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
            "f64",
        )];
        assert!(j.compile(&cir).is_none());
    }

    #[test]
    fn load_mem_refused_without_linear_memory() {
        let j = jit_no_builtins();
        let cir = vec![CIRInstr::new(
            "load_mem",
            Some("v"),
            vec![CIROperand::Var("addr".into())],
            "u8",
        )];
        assert!(j.compile(&cir).is_none());
    }

    #[test]
    fn load_mem_works_with_linear_memory() {
        // Build: addr=0; store_mem(addr, 65); load_mem(addr) -> v; ret v
        let cir = vec![
            CIRInstr::new("const_i64", Some("addr"), vec![CIROperand::Int(0)], "u32"),
            CIRInstr::new("const_i64", Some("val"),  vec![CIROperand::Int(65)], "u8"),
            CIRInstr::new("store_mem", None::<&str>,
                vec![CIROperand::Var("addr".into()), CIROperand::Var("val".into())], "void"),
            CIRInstr::new("load_mem",  Some("v"),
                vec![CIROperand::Var("addr".into())], "u8"),
            CIRInstr::new("ret_i64",   None::<&str>,
                vec![CIROperand::Var("v".into())], "i64"),
        ];
        let j = GenericCirJit::new().with_linear_memory(16);
        let bin = j.compile(&cir).unwrap();
        assert_eq!(j.run(&bin, &[]).as_i64(), Some(65));
    }

    #[test]
    fn cmp_lt_then_jmp_if_false() {
        // Build: a=1; b=2; c = (a < b); if !c jmp END; ret 42; END: ret 0
        let cir = vec![
            CIRInstr::new("const_i64", Some("a"), vec![CIROperand::Int(1)], "i64"),
            CIRInstr::new("const_i64", Some("b"), vec![CIROperand::Int(2)], "i64"),
            CIRInstr::new("cmp_lt_i64", Some("c"),
                vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())], "bool"),
            CIRInstr::new("jmp_if_false", None::<&str>,
                vec![CIROperand::Var("c".into()), CIROperand::Var("END".into())], "void"),
            CIRInstr::new("const_i64", Some("r1"), vec![CIROperand::Int(42)], "i64"),
            CIRInstr::new("ret_i64", None::<&str>, vec![CIROperand::Var("r1".into())], "i64"),
            CIRInstr::new("label", None::<&str>, vec![CIROperand::Var("END".into())], "void"),
            CIRInstr::new("const_i64", Some("r0"), vec![CIROperand::Int(0)], "i64"),
            CIRInstr::new("ret_i64", None::<&str>, vec![CIROperand::Var("r0".into())], "i64"),
        ];
        let j = jit_no_builtins();
        let bin = j.compile(&cir).unwrap();
        assert_eq!(j.run(&bin, &[]).as_i64(), Some(42));
    }

    #[test]
    fn division_by_zero_sets_error_slot() {
        let cir = vec![
            CIRInstr::new("const_i64", Some("a"), vec![CIROperand::Int(1)], "i64"),
            CIRInstr::new("const_i64", Some("b"), vec![CIROperand::Int(0)], "i64"),
            CIRInstr::new("div_i64",   Some("c"),
                vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())], "i64"),
            CIRInstr::new("ret_void", None::<&str>, vec![], "void"),
        ];
        let j = jit_no_builtins();
        let bin = j.compile(&cir).unwrap();
        j.run(&bin, &[]);
        let e = j.error_handle().lock().unwrap().clone();
        assert!(e.as_deref().map(|s| s.contains("division by zero")).unwrap_or(false),
            "expected division-by-zero error, got: {e:?}");
    }

    /// `take_error` maps the slot back to the interpreter's `VMError`s and
    /// drains it; a trap-shaped message naming no registered kind is not
    /// turned into a `Trap` (the kind table is closed).
    #[test]
    fn take_error_maps_and_drains_the_slot() {
        let j = GenericCirJit::new();
        assert!(j.take_error().is_none());
        j.set_error(trap_message("Trap.Overflow"));
        assert!(matches!(j.take_error(), Some(VMError::Trap { kind }) if kind == "Trap.Overflow"));
        assert!(j.take_error().is_none(), "take_error must clear the slot");
        j.set_error(DIV_BY_ZERO_MESSAGE);
        assert!(matches!(j.take_error(), Some(VMError::DivisionByZero)));
        j.set_error("trap: Not.A.Kind");
        assert!(matches!(j.take_error(), Some(VMError::Custom(m)) if m.contains("Not.A.Kind")));
        j.set_error(trap_message("Trap.ConvRange"));
        assert!(matches!(j.take_error(), Some(VMError::Trap { kind }) if kind == "Trap.ConvRange"));
        j.set_error("malformed bytecode: truncated TRAP");
        assert!(matches!(j.take_error(), Some(VMError::Custom(m)) if m.starts_with("generic-cir-jit: ")));
    }

    // ── LANG83 PR6a: f64 registers ──────────────────────────────────────────
    //
    // PR6a observed a float register through `write_f64_*` (`CALL_BUILTIN_F64`).
    // Those writers are gone (PR7e), so these tests observe it through
    // `ret_f64`, which hands back the bits as `Value::Float`.

    /// A JIT with `observe` registered, recording every argument it sees.
    fn f64_jit() -> (GenericCirJit, Arc<Mutex<Vec<Value>>>) {
        let j = GenericCirJit::new();
        let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
        let s = Arc::clone(&seen);
        j.register_builtin("observe", move |args: &[Value]| {
            s.lock().unwrap().extend_from_slice(args);
            Value::Null
        });
        (j, seen)
    }

    fn var(name: &str) -> CIROperand {
        CIROperand::Var(name.into())
    }

    fn ret_f64(v: CIROperand) -> CIRInstr {
        CIRInstr::new("ret_f64", None::<&str>, vec![v], "f64")
    }

    /// `const_f64` compiles to the float's bits, which come back exact:
    /// `-0.0`, a NaN payload, the smallest subnormal.
    #[test]
    fn const_f64_survives_bit_exactly() {
        let nan = f64::from_bits(0x7FF8_0000_0000_1234);
        for x in [0.1, -0.0, 5e-324, f64::NEG_INFINITY, nan] {
            let cir = vec![CIRInstr::new("const_f64", Some("x"), vec![CIROperand::Float(x)], "f64"), ret_f64(var("x"))];
            let (j, _) = f64_jit();
            let bin = j.compile(&cir).expect("const_f64 + ret_f64 compiles");
            assert!(matches!(j.run(&bin, &[]), Value::Float(f) if f.to_bits() == x.to_bits()), "{x:e}");
        }
    }

    /// The optimiser propagates constants, so a float reader may receive a
    /// float literal directly; it is materialised as its bits. An integer
    /// literal is refused.
    #[test]
    fn a_propagated_float_literal_is_materialised_bit_exactly() {
        let (j, _) = f64_jit();
        let bin = j.compile(&[ret_f64(CIROperand::Float(-0.0))]).expect("a float literal compiles");
        assert!(matches!(j.run(&bin, &[]), Value::Float(f) if f.to_bits() == (-0.0f64).to_bits()));
        assert!(j.compile(&[ret_f64(CIROperand::Int(1))]).is_none(), "an integer literal is not a float");
    }

    /// An `f64` parameter arrives as `Value::Float` and its `PARAM_F64`
    /// prologue loads the bits; any other value fails the call closed. A float
    /// passed to an integer parameter is NOT reinterpreted, and no longer
    /// reads as 0 either: it fails the call closed too.
    #[test]
    fn f64_parameter_is_loaded_by_a_checked_prologue() {
        let cir = vec![ret_f64(var("p"))];
        let (j, _) = f64_jit();
        let params = [("p".to_string(), "f64".to_string())];
        let ctx = FunctionContext { name: "f", params: &params, return_type: "f64" };
        let bin = j.compile_function(&ctx, &cir).unwrap();
        assert_eq!(j.run(&bin, &[Value::Float(-2.5)]), Value::Float(-2.5));
        assert!(j.take_error().is_none());
        for bad in [vec![Value::Int(1)], vec![]] {
            assert_eq!(j.run(&bin, &bad), Value::Null, "{bad:?}");
            assert!(j.take_error().is_some(), "{bad:?} for an f64 parameter must fail closed");
        }
        // An integer parameter given a non-integer fails closed (it used to
        // read as 0); only an `Int` seeds it. A `Bool` used to read as 0 / 1,
        // which turned a dynamically-typed `#f` into a *true* 0 (#18470).
        let ret = vec![CIRInstr::new("ret_i64", None::<&str>, vec![var("n")], "i64")];
        let params = [("n".to_string(), "i64".to_string())];
        let ctx = FunctionContext { name: "g", params: &params, return_type: "i64" };
        let bin = j.compile_function(&ctx, &ret).unwrap();
        for bad in [Value::Float(1.5), Value::Null, Value::str("x"), Value::Bool(false), Value::Symbol(0)] {
            assert_eq!(j.run(&bin, std::slice::from_ref(&bad)), Value::Null, "{bad:?}");
            let err = j.take_error().unwrap_or_else(|| panic!("{bad:?} must fail closed"));
            assert!(format!("{err:?}").contains("integer parameter 0"), "{err:?}");
        }
        assert_eq!(j.run(&bin, &[Value::Int(7)]), Value::Int(7));
        assert!(j.take_error().is_none());
        // Arguments beyond the declared parameters are ignored, as the
        // interpreter ignores them; a missing one leaves the register 0.
        assert_eq!(j.run(&bin, &[Value::Int(7), Value::Float(2.5), Value::str("x")]), Value::Int(7));
        assert_eq!(j.run(&bin, &[]), Value::Int(0));
        assert!(j.take_error().is_none());
        // A truncated PARAM_I64 in a hostile binary fails closed.
        j.run(&[0, 0, opcode::PARAM_I64], &[]);
        assert!(format!("{:?}", j.take_error()).contains("truncated PARAM_I64"));
    }

    /// #18470 review: a builtin given a boolean register sees a `Bool`, as it
    /// does on the interpreter tier. `(equal? b 0)` with `b = #f` is `#f` in
    /// the interpreter (`Bool(false) != Int(0)`); before `CALL_BUILTIN_KINDS`
    /// the JIT passed `b` as `Int(0)` and answered `#t`. A comparison's result
    /// and a `bool` literal are booleans too; an integer stays an `Int`.
    #[test]
    fn a_boolean_register_reaches_a_builtin_as_a_bool() {
        let j = GenericCirJit::new();
        j.register_builtin("equal?", |args: &[Value]| Value::Bool(args.len() == 2 && args[0] == args[1]));
        let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
        let sink = Arc::clone(&seen);
        j.register_builtin("record", move |args: &[Value]| {
            sink.lock().unwrap().extend_from_slice(args);
            Value::Null
        });
        let cir = vec![
            CIRInstr::new("call_builtin", Some("r"), vec![var("equal?"), var("b"), CIROperand::Int(0)], "bool"),
            CIRInstr::new("const_i64", Some("one"), vec![CIROperand::Int(1)], "i64"),
            CIRInstr::new("cmp_lt_i64", Some("c"), vec![var("one"), CIROperand::Int(2)], "bool"),
            CIRInstr::new(
                "call_builtin",
                None::<&str>,
                vec![var("record"), var("c"), var("one"), CIROperand::Bool(false)],
                "void",
            ),
            CIRInstr::new("ret_bool", None::<&str>, vec![var("r")], "bool"),
        ];
        let params = [("b".to_string(), "bool".to_string())];
        let ctx = FunctionContext { name: "f", params: &params, return_type: "bool" };
        let bin = j.compile_function(&ctx, &cir).unwrap();
        assert!(bin.contains(&opcode::CALL_BUILTIN_KINDS));
        assert_eq!(j.run(&bin, &[Value::Bool(false)]), Value::Bool(false), "(equal? #f 0) is #f");
        assert!(j.take_error().is_none());
        assert_eq!(
            seen.lock().unwrap()[..3],
            [Value::Bool(true), Value::Int(1), Value::Bool(false)],
            "comparison → Bool, integer → Int, bool literal → Bool"
        );
        // A hostile kind byte, or a truncated argument list, fails closed:
        // [no builtin table] CALL_BUILTIN_KINDS idx=0 dst=none n=1 (reg 0, kind 9)
        j.run(&[0, 0, opcode::CALL_BUILTIN_KINDS, 0, 0, 0xFF, 1, 0, 9], &[]);
        assert!(format!("{:?}", j.take_error()).contains("argument kind"));
        j.run(&[0, 0, opcode::CALL_BUILTIN_KINDS, 0, 0, 0xFF, 1, 0], &[]);
        assert!(format!("{:?}", j.take_error()).contains("truncated CALL_BUILTIN args"));
    }

    /// A boolean register takes a builtin's `Bool` and nothing else. An
    /// `Int`, or a void builtin's `Null`, is the typed refusal.
    #[test]
    fn a_builtin_result_that_is_not_a_bool_never_becomes_one() {
        let j = GenericCirJit::new();
        j.register_builtin("five", |_: &[Value]| Value::Int(5));
        j.register_builtin("nothing", |_: &[Value]| Value::Null);
        for (name, kind) in [("five", "u8"), ("nothing", "nil")] {
            let cir = vec![
                CIRInstr::new("call_builtin", Some("r"), vec![var(name)], "bool"),
                CIRInstr::new("ret_bool", None::<&str>, vec![var("r")], "bool"),
            ];
            let bin = j.compile(&cir).unwrap();
            assert!(bin.contains(&opcode::CALL_BUILTIN_BOOL));
            let mut vm = VMCore::new();
            let err = vm.run_compiled(|ctx| j.run_with_context(&bin, &[], ctx)).unwrap_err();
            assert!(
                matches!(&err, VMError::CompiledKindMismatch { register: "boolean", .. }),
                "{kind}: {err:?}"
            );
        }
    }

    /// `GLOBAL_LOAD` accepts exactly what its kind says, and the refusal is
    /// typed. Every load takes either word, so any other kind byte is
    /// malformed.
    #[test]
    fn a_global_load_accepts_only_what_its_kind_says() {
        let j = GenericCirJit::new();
        let load = |kind: u8, stored: Option<Value>| {
            // [no builtins] GLOBAL_LOAD reg=0 kind "g"; RET_I64 0
            let bin = [0, 0, opcode::GLOBAL_LOAD, 0, kind, 1, 0, b'g', opcode::RET_I64, 0];
            VMCore::new().run_compiled(|ctx| {
                if let Some(v) = stored {
                    ctx.globals.insert("g".into(), v);
                }
                j.run_with_context(&bin, &[], ctx)
            })
        };
        assert_eq!(load(ARG_EITHER, None).unwrap(), Value::Int(0));
        assert_eq!(load(ARG_EITHER, Some(Value::Int(5))).unwrap(), Value::Int(5));
        assert_eq!(load(ARG_EITHER, Some(Value::Bool(true))).unwrap(), Value::Int(1));
        for (kind, bad, register) in [
            (ARG_EITHER, Value::Float(1.0), "integer or boolean"),
            (ARG_EITHER, Value::Null, "integer or boolean"),
        ] {
            let err = load(kind, Some(bad)).unwrap_err();
            assert!(
                matches!(&err, VMError::CompiledKindMismatch { register: r, .. } if *r == register),
                "{err:?}"
            );
        }
        for kind in [ARG_INT, ARG_BOOL] {
            let err = load(kind, Some(Value::Int(1))).unwrap_err();
            assert!(err.to_string().contains(&format!("GLOBAL_LOAD kind {kind}")), "{err}");
        }
    }

    /// An integer hint on a load says nothing about the global's kind: Oct
    /// types every load `i64`, `static f: bool` included. So a compiled load
    /// takes a `Bool`, and anything that would observe the loaded register's
    /// kind refuses the function before it runs.
    #[test]
    fn an_integer_hinted_load_takes_a_bool_and_is_never_observed_by_kind() {
        let j = GenericCirJit::new();
        j.register_builtin("record", |_: &[Value]| Value::Null);
        let load = CIRInstr::new("global_load", Some("v"), vec![var("g")], "i64");
        let branch = vec![
            load.clone(),
            CIRInstr::new("const_i64", Some("yes"), vec![CIROperand::Int(7)], "i64"),
            CIRInstr::new("const_i64", Some("no"), vec![CIROperand::Int(9)], "i64"),
            CIRInstr::new("jmp_if_false", None::<&str>, vec![var("v"), var("else")], "void"),
            CIRInstr::new("ret_i64", None::<&str>, vec![var("yes")], "i64"),
            CIRInstr::new("label", None::<&str>, vec![var("else")], "void"),
            CIRInstr::new("ret_i64", None::<&str>, vec![var("no")], "i64"),
        ];
        let bin = j.compile(&branch).expect("branching on a load is fine");
        for (stored, expect) in [(Value::Bool(true), 7), (Value::Bool(false), 9), (Value::Int(1), 7)] {
            let got = VMCore::new().run_compiled(|ctx| {
                ctx.globals.insert("g".into(), stored.clone());
                j.run_with_context(&bin, &[], ctx)
            });
            assert_eq!(got.unwrap(), Value::Int(expect), "{stored:?}");
        }
        let observers = [
            CIRInstr::new("ret_i64", None::<&str>, vec![var("v")], "i64"),
            CIRInstr::new("global_store", None::<&str>, vec![var("h"), var("v")], "i64"),
            CIRInstr::new("call_builtin", None::<&str>, vec![var("record"), var("v")], "void"),
            CIRInstr::new("cmp_eq_i64", Some("c"), vec![var("v"), CIROperand::Int(1)], "bool"),
        ];
        for observer in observers {
            let cir = [load.clone(), observer.clone()];
            assert!(j.compile(&cir).is_none(), "{observer:?}");
        }
        for ty in ["f64", "str", "any"] {
            let cir = [CIRInstr::new("global_load", Some("v"), vec![var("g")], ty)];
            assert!(j.compile(&cir).is_none(), "a {ty} load stays interpreted");
        }
    }

    /// A builtin result with no static type may be a `Bool` or an `Int`, so
    /// nothing may observe which.
    #[test]
    fn an_untyped_builtin_result_is_never_observed_by_kind() {
        let j = GenericCirJit::new();
        j.register_builtin("yes", |_: &[Value]| Value::Bool(true));
        let call = |ty: &str| CIRInstr::new("call_builtin", Some("r"), vec![var("yes")], ty);
        let ret = CIRInstr::new("ret_i64", None::<&str>, vec![var("r")], "i64");
        assert!(j.compile(&[call("any"), ret.clone()]).is_none());
        assert!(j.compile(&[call("any")]).is_some(), "unobserved, it compiles");
        assert!(j.compile(&[call("i64"), ret]).is_some());
    }

    /// Only a declaration made at registration gives an untyped builtin result
    /// a kind, so it may then be returned. Re-registering the name as
    /// something else after compiling is caught, not read as an integer.
    #[test]
    fn a_declared_integer_builtin_result_may_be_observed() {
        let j = GenericCirJit::new();
        j.register_int_builtin("five", |_| 5);
        let call = |ty: &str| CIRInstr::new("call_builtin", Some("r"), vec![var("five")], ty);
        let ret = CIRInstr::new("ret_i64", None::<&str>, vec![var("r")], "i64");
        let bin = j.compile(&[call("any"), ret.clone()]).expect("declared, so it compiles");
        assert!(bin.contains(&opcode::CALL_BUILTIN_INT));
        assert_eq!(j.run(&bin, &[]), Value::Int(5));
        assert!(j.compile(&[call("bool")]).is_none(), "a bool hint contradicts the declaration");

        j.register_builtin("five", |_: &[Value]| Value::Bool(true));
        assert!(j.compile(&[call("any"), ret]).is_none(), "the declaration went with it");
        let mut vm = VMCore::new();
        let err = vm.run_compiled(|ctx| j.run_with_context(&bin, &[], ctx)).unwrap_err();
        assert!(matches!(&err, VMError::CompiledKindMismatch { register: "integer", .. }), "{err:?}");
    }

    /// #18470: a `bool` parameter is seeded by `PARAM_BOOL` — a `Bool` as
    /// 0 / 1 — and anything else, an `Int` included, is not accepted (and
    /// fails closed if run anyway).
    #[test]
    fn bool_parameter_has_its_own_checked_prologue() {
        let j = GenericCirJit::new();
        let ret = vec![CIRInstr::new("ret_bool", None::<&str>, vec![var("b")], "bool")];
        let params = [("b".to_string(), "bool".to_string())];
        let ctx = FunctionContext { name: "g", params: &params, return_type: "bool" };
        let bin = j.compile_function(&ctx, &ret).unwrap();
        assert_eq!(bin.iter().filter(|&&b| b == opcode::PARAM_BOOL).count(), 1);
        assert_eq!(j.run(&bin, &[Value::Bool(false)]), Value::Bool(false));
        assert_eq!(j.run(&bin, &[Value::Bool(true)]), Value::Bool(true));
        assert!(j.take_error().is_none());
        assert!(j.accepts_args(&bin, &[Value::Bool(true)]));
        assert!(!j.accepts_args(&bin, &[]), "a missing argument is the interpreter's");
        for bad in [Value::Int(1), Value::Null, Value::Symbol(0), Value::str("x")] {
            assert!(!j.accepts_args(&bin, std::slice::from_ref(&bad)), "{bad:?}");
            assert_eq!(j.run(&bin, std::slice::from_ref(&bad)), Value::Null, "{bad:?}");
            let err = j.take_error().unwrap_or_else(|| panic!("{bad:?} must fail closed"));
            assert!(format!("{err:?}").contains("bool parameter 0"), "{err:?}");
        }
        j.run(&[0, 0, opcode::PARAM_BOOL], &[]);
        assert!(format!("{:?}", j.take_error()).contains("truncated PARAM_BOOL"));
    }

    /// #18470: a function whose signature admits a value a register cannot
    /// carry — `any`, a string — is refused, so it stays on the interpreter
    /// tier instead of losing the value's kind at the boundary. A `ref<…>` is
    /// a word (the tagged-word pipelines' values) and still compiles; a
    /// structural reference that is not an `Int` is not accepted.
    #[test]
    fn a_signature_a_register_cannot_carry_is_refused() {
        let j = GenericCirJit::new();
        let ret = vec![CIRInstr::new("ret_i64", None::<&str>, vec![var("x")], "i64")];
        for (param_ty, ret_ty, compiles) in [
            ("i64", "i64", true),
            ("u8", "void", true),
            ("bool", "i64", true),
            ("any", "i64", false),
            ("i64", "any", false),
            // A tagged word: the McCarthy-on-JIT pipeline's values.
            ("ref<any>", "ref<any>", true),
            ("str", "i64", false),
            ("i64", "str", false),
        ] {
            let params = [("x".to_string(), param_ty.to_string())];
            let ctx = FunctionContext { name: "f", params: &params, return_type: ret_ty };
            assert_eq!(j.compile_function(&ctx, &ret).is_some(), compiles, "({param_ty}) -> {ret_ty}");
        }
        // A `ref<…>` parameter takes a tagged word (an `Int`); a structural
        // nil, symbol or boolean is not one, and fails the call closed.
        let params = [("x".to_string(), "ref<any>".to_string())];
        let ctx = FunctionContext { name: "f", params: &params, return_type: "ref<any>" };
        let bin = j.compile_function(&ctx, &ret).unwrap();
        assert_eq!(j.run(&bin, &[Value::Int(0b101)]), Value::Int(0b101));
        for bad in [Value::Null, Value::Symbol(1), Value::Bool(false)] {
            assert_eq!(j.run(&bin, std::slice::from_ref(&bad)), Value::Null, "{bad:?}");
            assert!(j.take_error().is_some(), "{bad:?} must fail closed");
        }
    }

    /// A builtin result stored in a register must have an integer view:
    /// `Int`/`Bool` are stored, a void builtin's `Null` is 0 (as always), and
    /// a `Float` or string fails closed instead of reading as 0.
    #[test]
    fn a_non_integer_builtin_result_fails_closed() {
        let j = GenericCirJit::new();
        j.register_builtin("half", |_: &[Value]| Value::Float(0.5));
        j.register_builtin("seven", |_: &[Value]| Value::Int(7));
        j.register_builtin("nothing", |_: &[Value]| Value::Null);
        let call = |name: &str| {
            vec![
                CIRInstr::new("call_builtin", Some("r"), vec![var(name)], "i64"),
                CIRInstr::new("ret_i64", None::<&str>, vec![var("r")], "i64"),
            ]
        };
        let bin = j.compile(&call("seven")).unwrap();
        assert_eq!(j.run(&bin, &[]), Value::Int(7));
        let bin = j.compile(&call("nothing")).unwrap();
        assert_eq!(j.run(&bin, &[]), Value::Int(0));
        assert!(j.take_error().is_none());
        let bin = j.compile(&call("half")).unwrap();
        assert_eq!(j.run(&bin, &[]), Value::Null);
        let err = j.take_error().expect("a Float builtin result must fail closed");
        assert!(format!("{err:?}").contains("builtin result"), "{err:?}");
    }

    /// `int_to_real` of a parameter that received a float fails closed in
    /// the prologue instead of converting the 0 the old seeding produced
    /// (the interpreter raises "operand is not an integer" for it).
    #[test]
    fn int_to_real_of_a_float_argument_fails_closed() {
        let params = [("n".to_string(), "i64".to_string())];
        let ctx = FunctionContext { name: "f", params: &params, return_type: "f64" };
        let cir = vec![
            CIRInstr::new("int_to_real", Some("x"), vec![var("n")], "f64"),
            CIRInstr::new("ret_f64", None::<&str>, vec![var("x")], "f64"),
        ];
        let (j, _) = f64_jit();
        let bin = j.compile_function(&ctx, &cir).unwrap();
        assert_eq!(j.run(&bin, &[Value::Float(2.5)]), Value::Null);
        assert!(j.take_error().is_some());
    }

    /// Every other use of a float register refuses the function, so the
    /// integer instructions can never read float bits as an integer.
    #[test]
    fn any_other_use_of_an_f64_register_refuses() {
        let c = || CIRInstr::new("const_f64", Some("x"), vec![CIROperand::Float(1.5)], "f64");
        let one = || CIRInstr::new("const_i64", Some("n"), vec![CIROperand::Int(1)], "i64");
        let ret = || CIRInstr::new("ret_void", None::<&str>, vec![], "void");
        let call = |name: &str| CIRInstr::new("call_builtin", None::<&str>, vec![var(name), var("x")], "void");
        let refused: Vec<(&str, Vec<CIRInstr>)> = vec![
            ("observe of a float", vec![c(), call("observe"), ret()]),
            ("integer add", vec![c(), one(), CIRInstr::new("add_i64", Some("y"), vec![var("x"), var("n")], "i64"), ret()]),
            ("comparison", vec![c(), one(), CIRInstr::new("cmp_lt_i64", Some("b"), vec![var("x"), var("n")], "bool"), ret()]),
            ("mov", vec![c(), CIRInstr::new("mov", Some("y"), vec![var("x")], "i64"), ret()]),
            ("ret", vec![c(), CIRInstr::new("ret_i64", None::<&str>, vec![var("x")], "i64")]),
            ("overwritten by an integer", vec![c(), CIRInstr::new("const_i64", Some("x"), vec![CIROperand::Int(3)], "i64"), ret()]),
            ("f64 const without a float literal", vec![CIRInstr::new("const_f64", Some("x"), vec![CIROperand::Int(1)], "f64"), ret_f64(var("x"))]),
            // LANG83 PR7e: the old float writers are an ordinary builtin call
            // now, so handing them a float register refuses the function, even
            // when an embedder registers the name.
            ("a retired float writer", vec![c(), call("write_f64_py"), ret()]),
        ];
        for (what, cir) in refused {
            let (j, _) = f64_jit();
            j.register_builtin("write_f64_py", |_: &[Value]| Value::Null);
            assert!(j.compile(&cir).is_none(), "{what} must refuse JIT compilation");
        }
    }

    /// LANG83 PR7e: 0x51, once `CALL_BUILTIN_F64`, is no opcode at all, so a
    /// stale byte stream naming it fails closed instead of calling a handler.
    #[test]
    fn the_retired_call_builtin_f64_byte_is_an_unknown_opcode() {
        let (j, seen) = f64_jit();
        // Name table: one builtin, then the old `0x51 <idx:u16> <reg>` shape.
        let mut bin = 1u16.to_le_bytes().to_vec();
        bin.extend_from_slice(&7u16.to_le_bytes());
        bin.extend_from_slice(b"observe");
        bin.extend_from_slice(&[0x51, 0, 0, 0]);
        j.run(&bin, &[]);
        let err = j.take_error().expect("an unknown opcode sets the error slot");
        assert!(format!("{err:?}").contains("unknown opcode 0x51"), "{err:?}");
        assert!(seen.lock().unwrap().is_empty(), "no handler ran");
    }

    // ── LANG83 PR6c: IEEE f64 ops on bit patterns ──────────────────────────

    fn fconst(dest: &str, x: f64) -> CIRInstr {
        CIRInstr::new("const_f64", Some(dest), vec![CIROperand::Float(x)], "f64")
    }

    /// Run `op` on float constants, print the result's sign bit and return
    /// the result: the handler sees `[Int(signbit)]` and `run` returns
    /// `Float(result)`.
    fn run_ieee(op: &str, srcs: &[f64]) -> (f64, i64) {
        let names = ["a", "b"];
        let mut cir: Vec<CIRInstr> = srcs.iter().zip(names).map(|(x, n)| fconst(n, *x)).collect();
        let args = names[..srcs.len()].iter().map(|n| var(n)).collect();
        cir.push(CIRInstr::new(op, Some("r"), args, "f64"));
        cir.push(CIRInstr::new("f64_signbit", Some("s"), vec![var("r")], "i64"));
        cir.push(CIRInstr::new("call_builtin", None::<&str>, vec![var("observe"), var("s")], "void"));
        cir.push(ret_f64(var("r")));
        let (j, seen) = f64_jit();
        let bin = j.compile(&cir).unwrap_or_else(|| panic!("{op} on float constants compiles"));
        let result = j.run(&bin, &[]);
        assert!(j.take_error().is_none(), "{op} never traps");
        let seen = seen.lock().unwrap();
        match (result, &seen[..]) {
            (Value::Float(r), [Value::Int(sign)]) => (r, *sign),
            (other, args) => panic!("{op}: returned {other:?}, handler saw {args:?}"),
        }
    }

    /// The PR6c edge table, computed by the JIT: infinities, NaN, signed
    /// zeros, overflow and an inexact sum — never a trap.
    #[test]
    fn ieee_f64_ops_follow_the_edge_table() {
        let inf = f64::INFINITY;
        let cases: &[(&str, &[f64], f64, i64)] = &[
            ("f64_div", &[1.0, 0.0], inf, 0),
            ("f64_div", &[-1.0, 0.0], -inf, 1),
            ("f64_div", &[1.0, -0.0], -inf, 1),
            ("f64_mul", &[-1.0, 0.0], -0.0, 1),
            ("f64_mul", &[1e308, 10.0], inf, 0),
            ("f64_add", &[0.1, 0.2], 0.30000000000000004, 0),
            ("f64_add", &[-0.0, -0.0], -0.0, 1),
            ("f64_add", &[-0.0, 0.0], 0.0, 0),
            ("f64_sub", &[0.0, 0.0], 0.0, 0),
            ("f64_sub", &[-0.0, 0.0], -0.0, 1),
            ("f64_sub", &[inf, 1.0], inf, 0),
            ("f64_neg", &[0.0], -0.0, 1),
            ("f64_neg", &[-0.0], 0.0, 0),
            ("f64_neg", &[-inf], inf, 0),
            ("f64_neg", &[2.5], -2.5, 1),
        ];
        for (op, srcs, want, sign) in cases {
            let (got, got_sign) = run_ieee(op, srcs);
            assert_eq!(got.to_bits(), want.to_bits(), "{op}{srcs:?}: got {got:e}");
            assert_eq!(got_sign, *sign, "{op}{srcs:?}: sign bit");
        }
        // NaN: any payload, any sign (the spec leaves NaN's sign unspecified).
        for (op, srcs) in [("f64_div", &[0.0, 0.0][..]), ("f64_sub", &[inf, inf]), ("f64_mul", &[0.0, inf])] {
            assert!(run_ieee(op, srcs).0.is_nan(), "{op}{srcs:?} is NaN");
        }
    }

    /// `f64_signbit` over the representative values, from a float register
    /// (a parameter) and from a propagated literal.
    #[test]
    fn f64_signbit_reads_bit_63() {
        let params = [("p".to_string(), "f64".to_string())];
        let ctx = FunctionContext { name: "f", params: &params, return_type: "i64" };
        let cir = vec![
            CIRInstr::new("f64_signbit", Some("s"), vec![var("p")], "i64"),
            CIRInstr::new("ret_i64", None::<&str>, vec![var("s")], "i64"),
        ];
        let (j, _) = f64_jit();
        let bin = j.compile_function(&ctx, &cir).expect("signbit of an f64 parameter compiles");
        for (x, want) in [(0.0, 0), (-0.0, 1), (2.5, 0), (-2.5, 1), (f64::INFINITY, 0), (f64::NEG_INFINITY, 1), (5e-324, 0), (-5e-324, 1)] {
            assert_eq!(j.run(&bin, &[Value::Float(x)]), Value::Int(want), "signbit({x:e})");
        }
        let lit = vec![
            CIRInstr::new("f64_signbit", Some("s"), vec![CIROperand::Float(-0.0)], "i64"),
            CIRInstr::new("ret_i64", None::<&str>, vec![var("s")], "i64"),
        ];
        let bin = j.compile(&lit).expect("signbit of a propagated float literal compiles");
        assert_eq!(j.run(&bin, &[]), Value::Int(1));
    }

    /// LANG83 PR7b: `f64_class` / `f64_digits` / `f64_exp10` of an `f64`
    /// parameter and of a propagated float literal, each into an integer
    /// register — the same answers as `vm_core::float_format`.
    #[test]
    fn f64_digit_queries_read_a_float_register() {
        let params = [("p".to_string(), "f64".to_string())];
        let ctx = FunctionContext { name: "f", params: &params, return_type: "i64" };
        let (j, _) = f64_jit();
        let query = |op: &str| {
            vec![
                CIRInstr::new(op, Some("q"), vec![var("p")], "i64"),
                CIRInstr::new("ret_i64", None::<&str>, vec![var("q")], "i64"),
            ]
        };
        let class = j.compile_function(&ctx, &query("f64_class")).expect("f64_class compiles");
        let digits = j.compile_function(&ctx, &query("f64_digits")).expect("f64_digits compiles");
        let exp10 = j.compile_function(&ctx, &query("f64_exp10")).expect("f64_exp10 compiles");
        for (x, c, d, e) in [
            (1.5, 1, 15, 0),
            (-1.5, 1, 15, 0),
            (5e-324, 1, 5, -324),
            (1e21, 1, 1, 21),
            (2f64.powi(-25), 1, 29802322387695312, -8),
            (-0.0, 0, 0, 0),
            (f64::INFINITY, 2, 0, 0),
            (f64::NAN, 3, 0, 0),
        ] {
            assert_eq!(j.run(&class, &[Value::Float(x)]), Value::Int(c), "class({x:e})");
            assert_eq!(j.run(&digits, &[Value::Float(x)]), Value::Int(d), "digits({x:e})");
            assert_eq!(j.run(&exp10, &[Value::Float(x)]), Value::Int(e), "exp10({x:e})");
        }
        // A literal constant propagation folded into the operand.
        let lit = vec![
            CIRInstr::new("f64_digits", Some("q"), vec![CIROperand::Float(123.456)], "i64"),
            CIRInstr::new("ret_i64", None::<&str>, vec![var("q")], "i64"),
        ];
        let bin = j.compile(&lit).expect("f64_digits of a propagated float literal compiles");
        assert_eq!(j.run(&bin, &[]), Value::Int(123456));
    }

    /// A dest that is also a source is read before it is written; `ret_f64`
    /// hands back the float, bit for bit.
    #[test]
    fn ieee_ops_alias_their_dest_and_ret_f64_returns_the_float() {
        let cir = vec![
            fconst("x", 1.5),
            CIRInstr::new("f64_add", Some("x"), vec![var("x"), var("x")], "f64"),
            CIRInstr::new("f64_neg", Some("x"), vec![var("x")], "f64"),
            CIRInstr::new("f64_div", Some("x"), vec![var("x"), CIROperand::Float(0.0)], "f64"),
            CIRInstr::new("ret_f64", None::<&str>, vec![var("x")], "f64"),
        ];
        let (j, _) = f64_jit();
        let bin = j.compile(&cir).expect("aliased IEEE ops compile");
        assert_eq!(j.run(&bin, &[]), Value::Float(f64::NEG_INFINITY));
    }

    /// The PR6c ops still refuse anything that is not provably a float, and
    /// their float results stay out of integer code.
    #[test]
    fn ieee_ops_refuse_non_float_operands() {
        let one = || CIRInstr::new("const_i64", Some("n"), vec![CIROperand::Int(1)], "i64");
        let ret = || CIRInstr::new("ret_void", None::<&str>, vec![], "void");
        let refused: Vec<(&str, Vec<CIRInstr>)> = vec![
            ("f64_add of an integer register", vec![fconst("x", 1.0), one(), CIRInstr::new("f64_add", Some("r"), vec![var("x"), var("n")], "f64"), ret()]),
            ("f64_mul of an integer literal", vec![fconst("x", 1.0), CIRInstr::new("f64_mul", Some("r"), vec![var("x"), CIROperand::Int(2)], "f64"), ret()]),
            ("f64_neg of an integer", vec![one(), CIRInstr::new("f64_neg", Some("r"), vec![var("n")], "f64"), ret()]),
            ("f64_signbit of an integer", vec![one(), CIRInstr::new("f64_signbit", Some("s"), vec![var("n")], "i64"), ret()]),
            ("wrong arity", vec![fconst("x", 1.0), CIRInstr::new("f64_sub", Some("r"), vec![var("x")], "f64"), ret()]),
            ("a float result read as an integer", vec![fconst("x", 1.0), one(), CIRInstr::new("f64_add", Some("r"), vec![var("x"), var("x")], "f64"), CIRInstr::new("add_i64", Some("y"), vec![var("r"), var("n")], "i64"), ret()]),
            ("a signbit dest that is also a float", vec![fconst("x", 1.0), CIRInstr::new("f64_signbit", Some("x"), vec![var("x")], "i64"), ret()]),
            ("f64_class of an integer", vec![one(), CIRInstr::new("f64_class", Some("c"), vec![var("n")], "i64"), ret()]),
            ("f64_digits of an integer literal", vec![CIRInstr::new("f64_digits", Some("d"), vec![CIROperand::Int(15)], "i64"), ret()]),
            ("an f64_exp10 dest that is also a float", vec![fconst("x", 1.0), CIRInstr::new("f64_exp10", Some("x"), vec![var("x")], "i64"), ret()]),
            ("ret_f64 of an integer", vec![one(), CIRInstr::new("ret_f64", None::<&str>, vec![var("n")], "f64")]),
        ];
        for (what, cir) in refused {
            let (j, _) = f64_jit();
            assert!(j.compile(&cir).is_none(), "{what} must refuse JIT compilation");
        }
    }

    /// `int_to_real` of an integer parameter, compiled and run (no
    /// interpreter): Rust `as f64` on every boundary, including the first
    /// integer that rounds (2⁵³ + 1 → 2⁵³) and both ends of i64.
    #[test]
    fn int_to_real_converts_an_integer_register_to_a_float() {
        let params = [("n".to_string(), "i64".to_string())];
        let ctx = FunctionContext { name: "f", params: &params, return_type: "f64" };
        let cir = vec![
            CIRInstr::new("int_to_real", Some("x"), vec![var("n")], "f64"),
            CIRInstr::new("ret_f64", None::<&str>, vec![var("x")], "f64"),
        ];
        let (j, _) = f64_jit();
        let bin = j.compile_function(&ctx, &cir).expect("int_to_real of an i64 parameter compiles");
        let two53 = 1_i64 << 53;
        for (n, want) in [
            (0, 0.0),
            (-1, -1.0),
            (two53, 9_007_199_254_740_992.0),
            (two53 + 1, 9_007_199_254_740_992.0),
            (i64::MIN, -9_223_372_036_854_775_808.0),
            (i64::MAX, 9_223_372_036_854_775_808.0),
        ] {
            let got = j.run(&bin, &[Value::Int(n)]);
            assert_eq!(got, Value::Float(want), "int_to_real({n})");
            assert_eq!(got, Value::Float(n as f64), "int_to_real({n}) must be Rust `as f64`");
        }
        assert!(j.take_error().is_none());
        // An integer literal folded into the operand converts too.
        let lit = vec![
            CIRInstr::new("int_to_real", Some("x"), vec![CIROperand::Int(-7)], "f64"),
            CIRInstr::new("ret_f64", None::<&str>, vec![var("x")], "f64"),
        ];
        let bin = j.compile(&lit).expect("int_to_real of a propagated integer literal compiles");
        assert_eq!(j.run(&bin, &[]), Value::Float(-7.0));
    }

    /// The two narrowing ops, compiled and run: trunc rounds toward zero,
    /// floor toward −∞, and every failure is the interpreter tier's own
    /// typed `Trap.ConvRange` (vm-core's `real_to_i64_checked`), never a
    /// garbage integer.
    #[test]
    fn real_to_int_narrows_like_the_vm_and_traps_conv_range() {
        let params = [("x".to_string(), "f64".to_string())];
        let ctx = FunctionContext { name: "f", params: &params, return_type: "i64" };
        let two63 = 9_223_372_036_854_775_808.0_f64;
        for (op, cases) in [
            ("real_to_int_trunc", [(2.7, 2), (-2.7, -2), (-0.5, 0), (5.0, 5), (-two63, i64::MIN)]),
            ("real_to_int_floor", [(2.7, 2), (-2.7, -3), (-0.5, -1), (-3.0, -3), (-two63, i64::MIN)]),
        ] {
            let cir = vec![
                CIRInstr::new(op, Some("n"), vec![var("x")], "i64"),
                CIRInstr::new("ret_i64", None::<&str>, vec![var("n")], "i64"),
            ];
            let (j, _) = f64_jit();
            let bin = j.compile_function(&ctx, &cir).unwrap_or_else(|| panic!("{op} of an f64 parameter compiles"));
            for (x, want) in cases {
                assert_eq!(j.run(&bin, &[Value::Float(x)]), Value::Int(want), "{op}({x})");
                assert!(j.take_error().is_none(), "{op}({x}) left an error");
            }
            for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, two63, -1e30, 1e300] {
                j.run(&bin, &[Value::Float(x)]);
                let rounded = if op == "real_to_int_trunc" { x.trunc() } else { x.floor() };
                let vm = vm_core::dispatch::real_to_i64_checked(rounded).unwrap_err();
                let jit = j.take_error().unwrap_or_else(|| panic!("{op}({x}) must fail"));
                assert_eq!(format!("{jit:?}"), format!("{vm:?}"), "{op}({x}) must fail exactly as the VM does");
                assert!(matches!(&jit, VMError::Trap { kind } if kind == "Trap.ConvRange"), "{op}({x}): {jit:?}");
            }
            // A float literal folded into the operand narrows too.
            let lit = vec![
                CIRInstr::new(op, Some("n"), vec![CIROperand::Float(-2.5)], "i64"),
                CIRInstr::new("ret_i64", None::<&str>, vec![var("n")], "i64"),
            ];
            let bin = j.compile(&lit).expect("narrowing a propagated float literal compiles");
            let want = if op == "real_to_int_trunc" { -2 } else { -3 };
            assert_eq!(j.run(&bin, &[]), Value::Int(want), "{op}(-2.5 literal)");
        }
    }

    /// Integer → float → integer through the JIT, the shape BASIC's `INT`
    /// and Python's mixed arithmetic produce.
    #[test]
    fn conversions_compose_with_ieee_arithmetic() {
        let params = [("n".to_string(), "i64".to_string())];
        let ctx = FunctionContext { name: "f", params: &params, return_type: "i64" };
        let cir = vec![
            CIRInstr::new("int_to_real", Some("x"), vec![var("n")], "f64"),
            CIRInstr::new("f64_div", Some("y"), vec![var("x"), CIROperand::Float(2.0)], "f64"),
            CIRInstr::new("real_to_int_floor", Some("m"), vec![var("y")], "i64"),
            CIRInstr::new("add_i64", Some("r"), vec![var("m"), var("n")], "i64"),
            CIRInstr::new("ret_i64", None::<&str>, vec![var("r")], "i64"),
        ];
        let (j, _) = f64_jit();
        let bin = j.compile_function(&ctx, &cir).expect("a mixed int/float function compiles");
        // floor(-7 / 2) + -7 = -4 + -7
        assert_eq!(j.run(&bin, &[Value::Int(-7)]), Value::Int(-11));
        assert_eq!(j.run(&bin, &[Value::Int(9)]), Value::Int(13));
    }

    /// The conversions cross register classes, so each checks both sides: a
    /// source of the wrong class, or a destination claimed by both classes,
    /// refuses the function instead of reinterpreting bits.
    #[test]
    fn conversions_refuse_operands_of_the_wrong_class() {
        let one = || CIRInstr::new("const_i64", Some("n"), vec![CIROperand::Int(1)], "i64");
        let ret = || CIRInstr::new("ret_void", None::<&str>, vec![], "void");
        let refused: Vec<(&str, Vec<CIRInstr>)> = vec![
            ("int_to_real of a float register", vec![fconst("x", 1.0), CIRInstr::new("int_to_real", Some("r"), vec![var("x")], "f64"), ret()]),
            ("int_to_real of a float literal", vec![CIRInstr::new("int_to_real", Some("r"), vec![CIROperand::Float(1.0)], "f64"), ret()]),
            ("int_to_real onto its own integer source", vec![one(), CIRInstr::new("int_to_real", Some("n"), vec![var("n")], "f64"), ret()]),
            ("real_to_int_trunc of an integer register", vec![one(), CIRInstr::new("real_to_int_trunc", Some("r"), vec![var("n")], "i64"), ret()]),
            ("real_to_int_floor of an integer literal", vec![CIRInstr::new("real_to_int_floor", Some("r"), vec![CIROperand::Int(3)], "i64"), ret()]),
            ("a narrowing dest that is also a float", vec![fconst("x", 1.5), CIRInstr::new("real_to_int_trunc", Some("x"), vec![var("x")], "i64"), ret()]),
            ("an int_to_real result read as an integer", vec![one(), CIRInstr::new("int_to_real", Some("r"), vec![var("n")], "f64"), CIRInstr::new("add_i64", Some("y"), vec![var("r"), var("n")], "i64"), ret()]),
            ("wrong arity", vec![one(), CIRInstr::new("int_to_real", Some("r"), vec![var("n"), var("n")], "f64"), ret()]),
        ];
        for (what, cir) in refused {
            let (j, _) = f64_jit();
            assert!(j.compile(&cir).is_none(), "{what} must refuse JIT compilation");
        }
        // An `int_to_real` destination that is a non-f64 parameter is seeded
        // as an integer, so it is refused like any float op's (PR6c M1).
        let params = [("p".to_string(), "i64".to_string())];
        let ctx = FunctionContext { name: "f", params: &params, return_type: "void" };
        let (j, _) = f64_jit();
        let cir = vec![one(), CIRInstr::new("int_to_real", Some("p"), vec![var("n")], "f64"), ret()];
        assert!(j.compile_function(&ctx, &cir).is_none(), "an int_to_real into an i64 parameter must refuse");
    }

    /// A parameter's float-ness comes from its declared type. A non-`f64`
    /// parameter is seeded as an integer, so a float op or `const_f64` that
    /// writes it must refuse the function: otherwise `f64_add x <- x, 1.0`
    /// reads the integer's bits as a float (`f(Int(5))` and `f(Float(2.5))`
    /// both returned `Float(1.0)` before this check — PR6c review M1).
    #[test]
    fn a_non_f64_param_written_by_a_float_op_is_refused() {
        let add_one = || {
            vec![
                CIRInstr::new("f64_add", Some("x"), vec![var("x"), CIROperand::Float(1.0)], "f64"),
                CIRInstr::new("ret_f64", None::<&str>, vec![var("x")], "f64"),
            ]
        };
        let const_into = || {
            vec![
                fconst("x", 2.5),
                CIRInstr::new("ret_f64", None::<&str>, vec![var("x")], "f64"),
            ]
        };
        for ty in ["i64", "any"] {
            let params = [("x".to_string(), ty.to_string())];
            let ctx = FunctionContext { name: "f", params: &params, return_type: "f64" };
            for (what, cir) in [("f64_add into", add_one()), ("const_f64 into", const_into())] {
                let (j, _) = f64_jit();
                assert!(
                    j.compile_function(&ctx, &cir).is_none(),
                    "{what} a `{ty}` parameter must refuse JIT compilation"
                );
            }
        }
        // The same shape with an `f64` parameter is still compiled, and reads
        // the argument as a float.
        let params = [("x".to_string(), "f64".to_string())];
        let ctx = FunctionContext { name: "f", params: &params, return_type: "f64" };
        let (j, _) = f64_jit();
        let bin = j.compile_function(&ctx, &add_one()).expect("an f64 parameter still compiles");
        assert_eq!(j.run(&bin, &[Value::Float(2.5)]), Value::Float(3.5));
    }

    #[test]
    fn truncated_ieee_bytecode_sets_the_error_slot() {
        for tail in [
            &[opcode::ADD_F64, 0, 0][..],
            &[opcode::DIV_F64],
            &[opcode::NEG_F64, 0],
            &[opcode::SIGNBIT_F64, 0],
            &[opcode::RET_F64],
            &[opcode::CLASS_F64, 0],
            &[opcode::DIGITS_F64],
            &[opcode::EXP10_F64, 0],
            &[opcode::I64_TO_F64, 0],
            &[opcode::F64_TO_I64_TRUNC, 0],
            &[opcode::F64_TO_I64_FLOOR],
        ] {
            let (j, _) = f64_jit();
            let mut bin = 0u16.to_le_bytes().to_vec();
            bin.extend_from_slice(tail);
            j.run(&bin, &[]);
            assert!(j.take_error().is_some(), "{tail:?} is truncated");
        }
    }
}
