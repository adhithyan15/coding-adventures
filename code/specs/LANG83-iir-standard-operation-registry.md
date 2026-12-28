# LANG83 — IIR standard operation registry and backend lowering contract

See [LANG107](LANG107-iir-pipeline-validation.md) for how the IIR pipeline is validated.

**Status:** Draft, 2026-10-19. Contract slice (PR1a), first op family on
all nine backends (PR1b, see "PR1b — what landed") and the overflow-checked
arithmetic family (PR4, see "PR4 — the overflow family") and Python/JavaScript
shortest round-trip float output (PR6a, see "PR6a — shortest round-trip float
output") and non-trapping IEEE `f64` arithmetic with `f64_signbit` (PR6c, see
"PR6c — IEEE f64 arithmetic and the sign bit") under LANG78. PR7 (planned,
see "PR7 — language neutrality") removes every language-specific op, builtin
and trap kind. PR5 (planned, see "PR5 — runtime strings") makes the byte-string
family mean the same thing on all nine backends and adds `i64_to_str`.

## Why this exists

The dynamic-language frontends of LANG78 (JavaScript, Python, Ruby, Perl) need
far more than the scalar vocabulary the older frontends were built on: floor
division, overflow-checked arithmetic, output without a trailing newline,
defined runtime traps, string conversions, and later tagged dynamic values and
collections. Two directions were considered for supplying that vocabulary:

1. A **portable runtime** — a shared library of IIR helper functions (or IIR
   helper functions generated per frontend) that every backend would compile
   like user code.
2. **First-class operations** — every operation is an IIR instruction or a
   standard `call_builtin` name, and **every backend lowers it itself** into
   instructions it supports natively.

This spec adopts (2) and rejects (1). The direction, verbatim from the owner:

> "We should be able to support a rich array of operations in the frontend.
> And the backend should be able to convert these operations into instructions
> they support."
>
> "Do not do things like portable runtime."

So there is **no** shared IR-helper library and **no** per-frontend helper
generation. A frontend emits an operation from the registry; a backend either
lowers it or refuses it at compile time with a typed error. A refusal is
always a compile error, never a miscompile and never a silent fallback.

**Amended by PR7 (2026-10-26).** The owner later added: "the IIR should not
contain any language specific instructions. And IIR should be low level
enough. The IIR compiler is responsible for converting things." Both
directions still hold, and they divide the work as follows:

- A computation with **one language-independent definition** is a registry
  op that every backend lowers, such as shortest round-trip digits, floor
  division or I/O.
- A **language's rule** is code the IIR compiler emits from those ops, such
  as Python's `repr` thresholds, `Infinity` versus `inf`, or Lisp
  truthiness. When the code is long, the compiler emits it as a function in
  its own module.

What stays rejected is direction (1) proper: a *shared* helper library, and
helpers that stand in for an operation a backend should lower. See "PR7 —
language neutrality".

**Amended by A3 (2026-12-26).** For language-neutral builtins the rejection of
a shared helper library is reversed: they are defined once, in IIR, and back ends
run a small core. See "Amendment A3".

The consequence that makes this tractable is a *contract*: one registry that
names every standard operation, and one declaration per backend saying what it
does with each name. Adding an operation to the registry fails CI in every
backend crate until that backend lowers it or explicitly refuses it.

## Vocabulary

### Op versus Builtin

Every registry entry has a **kind**:

| Kind | IIR shape | Used for | Why |
| --- | --- | --- | --- |
| **Op** | `IIRInstr { op: "<name>", .. }` | arithmetic, comparison, conversion, strings, `trap` | Inline in every backend; visible to analyses (`has_side_effects`, `may_trap`, DCE) without decoding a call. |
| **Builtin** | `call_builtin "<name>", args…` | output (`print_i64`, `putchar`, `write_i64`) | Every backend already owns a builtin table and an output sink, and a builtin is the natural seam to a host stream. |

A registry entry is identified by its *name*. For an Op the name is
`instr.op`; for a Builtin it is the `Operand::Var` in `srcs[0]` of a
`call_builtin`. `interpreter_ir::op_registry::registry_name` performs that
extraction once, so no backend re-derives it.

### Naming rule: type first, never a dispatch prefix

New operation names are **type-first** (`i64_div_floor`, `f64_sin`), never
verb-first (`div_floor`). This is a correctness rule, not a style rule.

The native pipeline reaches the machine backends by name. `jit_core::specialise`
type-suffixes only the classic binary/unary IIR ops (`add` → `add_i64`), and
passes every other name through unchanged. Then `x86_64-backend`,
`aarch64-backend` and `jit-core`'s `GenericCirJit` dispatch on **prefixes**:
`op.starts_with("div_")` selects the hardware divide, `strip_prefix("add_")`
selects the adder, and so on for `add_ sub_ mul_ div_ mod_ neg_ not_ and_ or_
xor_ shl_ shr_ cmp_ ret_ mov_ const_ dyn_`.

A new op named `div_floor` therefore never reaches a "this op is unknown"
error. The x86_64 backend sees `div_floor`, matches `div_`, reads the suffix as
a type, and emits truncating `idiv` — a silent miscompile of every negative
quotient. A registry unit test (`op_registry::tests::names_avoid_dispatch_prefixes`)
rejects any registry name that starts with one of those prefixes, with an
explicit grandfather list for the six `cmp_*` comparison ops, which *are* the
family that prefix dispatches.

### Families

`Exists` = lowered by the standard backends today and registered in PR1a.
`PR1b` = registered in PR1a and lowered by **every** backend since PR1b
(`introduced_by: "LANG83 PR1b"`; the shared `NOT_YET_LOWERED_PR1B` reason is
no longer used by any backend). `PR4` = registered *and* lowered by every
backend in the same slice (`introduced_by: "LANG83 PR4"`). `PR6a` = the same,
for the float-output slice (`introduced_by: "LANG83 PR6a"`). `PR5a`–`PR5e` = planned
string slices (see "PR5 — runtime strings"). `PR6c` = registered in one
slice and lowered by every backend whose floats are IEEE-754 binary64; BEAM
declares the arithmetic `Refused` (see "PR6c"). `Later` = planned; enters the
registry before any frontend emits it. `Unregistered` = exists in IIR today but
is not yet in the registry (it keeps working exactly as before; the registry
does not gate it).

| Family | Name | Kind | Status | Semantics |
| --- | --- | --- | --- | --- |
| Integer arithmetic | `add` `sub` `mul` | Op | Exists | Wrapping two's-complement on integers, IEEE on `f64`. **Amended by A1: checked, traps `Trap.Overflow`.** |
| | `div` `mod` | Op | Exists | Truncating. Zero divisor and `MIN / -1` are **backend-dependent** today (see "Legacy edge behaviour"). **Amended by A1: defined edges.** |
| | `neg` | Op | Exists | Wrapping negation. **Amended by A1: checked, traps `Trap.Overflow`.** |
| | `i64_div_floor` `i64_mod_floor` | Op | PR1b | Floor division / modulo (Python `//` `%`, Ruby `/` `%`). `b == 0` → `Trap.DivZero`; `MIN / -1` → `Trap.Overflow` for div, `0` for mod. |
| | `i64_div_trunc` `i64_mod_trunc` | Op | Later | Truncating with *defined* traps (the legacy `div`/`mod` with the edges fixed). Not part of PR4: no frontend needs them yet (Python and Ruby divide with the floor ops). |
| | `i64_add_ovf` `i64_sub_ovf` `i64_mul_ovf` | Op | PR4 | Exact `a + b`, `a - b`, `a * b`; a result outside `[i64::MIN, i64::MAX]` → `Trap.Overflow` (bignum promotion is a frontend decision made by catching it, once traps are catchable). Deprecated alias (A1). |
| | `i64_neg_ovf` | Op | PR4 | Exact `-a`; only `-i64::MIN` overflows → `Trap.Overflow`. Deprecated alias (A1). |
| | `int_add_wrap` `int_sub_wrap` `int_mul_wrap` `int_neg_wrap` `int_shl_wrap` | Op | A1 | Reduce modulo 2^N of the type hint. Never trap, except `int_shl_wrap` on an amount outside `0..=N-1` (`Trap.Overflow`). |
| | `i64_add_overflows` `i64_sub_overflows` `i64_mul_overflows` `i64_neg_overflows` | Op | A1 | `bool`: whether the exact result is outside `i64`. Never trap. See "Amendment A1". |
| | `i64_pow` | Op | Later | Integer power (a `pow` builtin exists on four backends only and is unregistered). |
| | `and` `or` `xor` `not` `shl` `shr` | Op | Unregistered | Bitwise; LLVM lacks `shl`/`shr` and the generic JIT lacks all six. Registered in a follow-up with honest per-backend declarations. |
| Comparison | `cmp_eq` `cmp_ne` `cmp_lt` `cmp_le` `cmp_gt` `cmp_ge` | Op | Exists | 0/1 (or `bool`) result. |
| Float | `f64_sqrt` `f64_sin` `f64_cos` `f64_ln` `f64_exp` `f64_atan` `f64_tan` | Op | Exists | IEEE / libm. |
| | `f64_pow` | Op | Exists | libm `pow`. |
| | `f64_add` `f64_sub` `f64_mul` `f64_div` | Op | PR6c | IEEE-754 binary64 `+ - × ÷` with round-to-nearest-even. **Never traps**: `1/0` is `+Infinity`, `-1/0` is `-Infinity`, `0/0` and `Infinity - Infinity` are `NaN`, an overflowing result is `±Infinity`, and the sign of a zero result follows IEEE (`-1 × 0` is `-0`). Type-first twins of the classic `add`/`sub`/`mul`/`div` on `f64`, whose zero-divisor edge is backend-dependent (see "Legacy edge behaviour"). BEAM: `Refused`. |
| | `f64_neg` | Op | PR6c | IEEE negation: flips the sign bit only, so `f64_neg 0` is `-0` and `f64_neg -0` is `0` (unlike `0 - x`). BEAM: `Refused`. |
| | `f64_signbit` | Op | PR6c | The sign bit of an `f64` as an integer `0`/`1`: `1` for `-0`, `-Infinity` and every negative value; `0` for `0`, `+Infinity` and every positive value. The only way to tell `-0` from `0` without dividing by it. Lowered on all nine backends. |
| | `f64_div_floor` `f64_mod_floor` `f64_is_nan` | Op | Later | Python float `//` `%` (`fmod`, then a sign fix-up; `b == 0` → `Trap.DivZero`). Deferred to PR6b: WASM has no `fmod` instruction, so it needs its own exact remainder routine. `f64_is_nan` is superseded by PR7's `f64_class`. |
| Conversions | `int_to_real` | Op | Exists | Exact `i64 → f64`. |
| | `real_to_int_trunc` `real_to_int_floor` | Op | Exists | Non-finite or out-of-range → `Trap.ConvRange`. |
| | `f64_class` `f64_digits` `f64_exp10` | Op | PR7b | Class (`0` zero, `1` finite, `2` infinite, `3` NaN), shortest round-trip significand and leading-digit exponent. Each compiler builds its language's layout from these; see "PR7 — language neutrality". Lowered on all nine backends (BEAM: classes 0 and 1 only, its floats being finite). |
| | `i64_to_str` | Op | PR5c | `i64 → str`: decimal, `-` for a negative value, no padding, ASCII only. Planned for PR6b; moved to PR5c because every first string subset needs it (see "PR5 — runtime strings"). |
| | `f64_to_str_py` `_js` `_rb` `_pl` | Op | Later | **Withdrawn by PR7**: a layout is a language rule, so it belongs in a compiler-emitted helper (since PR5, one that builds a `str` from `f64_digits`, `i64_to_str`, `str_slice` and `str_concat`). One op per *layout*, not a flags operand; every backend uses one internal shortest-digits core. The oracle is host `python3` / `node`. Rust `format!("{:e}")` gives the same digit *length* but rounds an exact tie up, not to even (see "PR6a"). |
| Output | `print_i64` | Builtin | Exists | Decimal value **plus `\n`**. Kept: BASIC, Oct, ALGOL and Ruby `puts` depend on it. |
| | `putchar` | Builtin | Exists | Low byte of the argument. |
| | `print_str` | Op | Exists | String bytes, no newline. |
| | `write_i64` | Builtin | PR1b | Decimal value, **no** newline (Perl `print`, Python `end=""`). |
| | `write_f64_py` | Builtin | PR6a | **Removed in PR7e** (language-specific). Python `repr(float)` (= `str` = what `print` writes), **no** newline: shortest round-trip digits; fixed notation when the decimal exponent `e` satisfies `-4 <= e < 16`, else `d.ddde±XX` (at least two exponent digits); integral values keep `.0`; `-0.0`, `inf`, `-inf`, `nan`. |
| | `write_f64_js` | Builtin | PR6a | **Removed in PR7e** (language-specific). JavaScript `Number.prototype.toString()` (what `console.log` writes for a number), **no** newline: the same digits; fixed when `-7 < e < 21`, else `d.ddde±X` (no padding); integral values print bare (`1`, not `1.0`); `-0` → `0`, `Infinity`, `-Infinity`, `NaN`. |
| | `write_f64_rb` | Builtin | Later | **Withdrawn by PR7**: the Ruby compiler emits a helper. Ruby `Float#to_s` (fixed when `-4 <= e < 16`, `1.0e+16` style otherwise). |
| Strings | `str_const` `str_len` `str_index` `str_slice` `str_concat` `str_eq` `str_cmp` | Op | Exists | LANG-FULL E4 byte strings; `str_index`/`str_slice` out of range → `Trap.Bounds`. Declared `Lowered` on eight columns. Since PR5a every column reports `Trap.Bounds` (and `str_concat` `Trap.Overflow` past the string ceiling); since PR5b every column is byte-exact and a literal may be `Operand::Bytes`, and PR5d lowers them on the JIT (see "PR5 — runtime strings"). |
| | `str_from_byte`, `str_builder_*`, `str_to_i64` | Op | Later | Defined in "PR5 — runtime strings" ("Not in the family, and why"); each enters with the first frontend that needs it. |
| Errors | `trap` | Op | PR1b | Terminator; no dest; `srcs = [Str(kind)]` with `kind` from the closed table below. |
| | `trap_msg` | Op | Later | `trap` plus a `str` message. |
| | `throw` `catch` `landingpad` | Op | Unregistered | AOT00 T2; defined, lowered by no backend. Once exceptions land, `trap k` is sugar for an uncaught `throw k`. |
| Move | `mov` | Op | Unregistered | Copies a value or a reference. Semantics: amendment A2, as for the rows below down to `box`/`unbox`. |
| Cells | `alloc` `field_load` `field_store` `is_null` | Op | Unregistered | Fixed slot count; `Trap.Null`, `Trap.Type`, `Trap.Bounds`. |
| Arrays | `alloc_array` `array_len` `array_get` `array_set` | Op | Unregistered | Fixed length, one element type. |
| Globals | `global_load` `global_store` | Op | Unregistered | Module-wide slots named by a literal. |
| Byte buffers | `alloc_bytes` `load_byte` `store_byte` | Op | Unregistered | Distinct, bounds-checked buffers. |
| Flat memory | `load_mem` `store_mem` | Op | Unregistered | 65,536 bytes per run. Deprecated in favour of byte buffers (A2). |
| Ports | `io_in` `io_out` | Op | Unregistered | Port traffic through the injected `Ports` interface (LANG108 DE11); observable. Not a print. |
| Conversion and guard | `cast` `type_assert` | Op | Unregistered | Truncating conversion; kind and range guard that traps `Trap.Type`. |
| Lowered-only | `box` `unbox` `load_reg` `store_reg` | Op | Unregistered | No portable meaning (LANG108 §6.5). |
| Dynamic / closures | `dyn_*`, LANG34 closures | — | Unregistered | Each new tagged-value, hash or list op enters the registry before any frontend uses it. |

### Legacy edge behaviour (why new ops exist instead of fixing `div`)

The legacy `div`/`mod` disagree across backends on their edges, and programs
already depend on some of those behaviours:

| Backend | `x / 0` | `MIN / -1` |
| --- | --- | --- |
| WASM | `i64.div_s` traps | traps |
| JVM | `ArithmeticException` | `MIN` |
| CLR | `DivideByZeroException` | `OverflowException` |
| BEAM | `badarith` | bignum `2^63` |
| vm-core | `VMError::DivisionByZero` | wraps to `MIN` (`mod`: `0`); a Rust panic before PR1b |
| GenericCirJit | `VMError::DivisionByZero` (via the error slot; was fail-open before the PR1b security review) | `wrapping_div` |

Rather than silently change those programs, LANG83 adds new ops whose edges are
*defined* and identical everywhere. `i64_div_trunc` (Later) is the defined twin
of `div`.

A language that needs defined edges before `i64_div_trunc` exists writes them
itself. Twig on the VM and JIT columns does (#18470): `iir-builtin-lowering::
vm_lisp` puts a `Trap.DivZero` check and a `Trap.Overflow` check for
`MIN / -1` in front of every `div` and `mod` in a Twig module, typed or from a
dynamic `/` / `quotient` / `remainder` / `modulo`, matching twig-vm. vm-core's
own `div` / `mod` keep the legacy edges in the table.

### Trap semantics

A trap terminates the program. It is a **terminator**: control never falls
through a `trap`, exactly like `ret`. Before the process ends, every backend
must **flush all output written so far** in program order (see "Ordered
output"), then report the trap kind on stderr, then exit non-zero. A trap is
not catchable in PR1a/PR1b; when AOT00 T2 exceptions land, an uncaught `throw`
of the same kind must behave identically, so `trap` becomes sugar for it.

`interpreter_ir::exception_kind` holds the **closed** kind table. A `trap`
whose kind is not in the table is malformed IR.

How each column reports a trap (PR1b). Every one flushes earlier output first:

| Column | Trap sequence | Kind observable as |
| --- | --- | --- |
| native x86-64 / AArch64 | `mov edi/w0, id; call/bl __twig_trap; ud2/udf` — runtime does `fflush(stdout)`, `trap: <kind>` to stderr, `abort()` | stderr `trap: <kind>`, signal exit |
| LLVM | `call @__iir_trap(msg, len); unreachable` — module-local `linkonce_odr`: `fflush(NULL)`, `write(2, …)`, `abort()` | stderr `trap: <kind>` |
| WASM | `i32.const id; call $env.__trap; unreachable` | the host's `__trap` argument; the module traps even if the host returns |
| JVM | `System.out.flush(); throw new RuntimeException("<kind>")` | stderr `java.lang.RuntimeException: <kind>`, exit 1 |
| CLR | `Console.Out.Flush(); throw new System.Exception("<kind>")` | stderr `Unhandled exception. System.Exception: <kind>` |
| BEAM | `erlang:error('<kind>')` — the reason is the kind **atom** | the uncaught error's reason |
| VM | `VMError::Trap { kind }` | the error value |
| JIT | `TRAP <id>` bytecode; error slot `trap: <kind>`, drained by `JITCore` after every run | `VMError::Trap { kind }` from `JITCore::execute` / `execute_with_jit` |

**JIT traps fail closed (PR1b security review).** `Backend::run` returns a
plain `Value`, so `GenericCirJit` records a trap in its error slot. The first
PR1b cut stopped there: the JIT handler vm-core called returned the placeholder
`Value::Null`, nothing on the call path read the slot, and an *interpreted*
caller of a trapping JIT-compiled function kept running (and `execute_with_jit`
returned `Ok`). vm-core JIT handlers are now fallible
(`Fn(&[Value]) -> Result<Value, VMError>`); after every run `JITCore` drains
the slot through `Backend::take_error` (`trap: <kind>` → `VMError::Trap`,
`div_*` by zero → `VMError::DivisionByZero`, anything else →
`VMError::Custom`), and `call` propagates it with `?`. A JIT trap therefore
stops the whole program exactly like an interpreted one.

**Divergence from the PR1b plan:** the plan proposed
`erlang:error({iir_trap, Kind})` on BEAM. `iir-to-beam` has no
tuple-construction opcodes, and a registered kind atom (`'Trap.DivZero'`) is
already unambiguous, so the reason is the bare atom. A harness that needs to
tell a LANG83 trap from another error checks the atom against the closed table.

| Kind | Stable id | Raised by |
| --- | --- | --- |
| `Trap.Bounds` | 1 | `array_get`/`array_set`/`str_index`/`str_slice` out of range; since A2 also a slot index, byte index or flat-memory address out of range, a negative `alloc_array`/`alloc_bytes` length, and an `alloc` slot count outside `1..=65536` |
| `Trap.Null` | 2 | `unbox` of null; since A2 also `field_load`, `field_store`, `array_len`, `array_get`, `array_set`, `load_byte` and `store_byte` given `Null` for the object |
| `Trap.DivZero` | 3 | integer division by zero |
| `Trap.ConvRange` | 4 | `real_to_int_*` of a non-finite / out-of-range value |
| `Trap.Overflow` | 5 | `i64_div_floor` `MIN / -1`; the PR4 `i64_*_ovf` family; `str_concat` past the string ceiling (PR5a); since A1 also checked `add` `sub` `mul` `neg` `div` `shl` and an out-of-range `shl`/`shr` amount; since A2 also an integer outside the range of a narrow definition (NR2), and a narrow `shr` or `mod` result |
| `Trap.User` | 6 | a frontend's explicit abort (`die`, `raise` without a class, …) |
| `Trap.Unbound` | 7 | reading a name that is not bound yet or at all (JavaScript's `ReferenceError`, Python's `NameError`; LANG84 phase 6e). Named `Trap.ReferenceError` until **PR7d renamed it**, same id. |
| `Trap.Type` | 8 | (A2) an operand of the wrong kind; a failed `type_assert`; a `cast` of a value it does not accept |

The ids are what native backends pass to the runtime (`mov edi, id; call
__twig_trap`); they are append-only and never renumbered. Language-specific
kinds (for example `Ruby.ZeroDivisionError`) were once to be added to a
`LANGUAGE_TRAP_KINDS` table in the same file, with append-only ids starting
at 1000. **PR7d retired that table** before anything used it: a compiler
maps its language's error onto the neutral kind for its condition (Python's
`ZeroDivisionError` is `Trap.DivZero`; JavaScript's `ReferenceError` and
Python's `NameError` are `Trap.Unbound`), and a catchable language exception
is a frontend-built value, never a trap kind (see "PR7 — language
neutrality"). `exception_kind::is_trap_kind` is the whole closed table.
Nothing else may be emitted as a trap kind.

### Analysis predicates

`interpreter_ir::opcodes` gains:

- `may_trap(op)` — true for every op whose registry entry lists a trap kind,
  plus the pre-registry trap sites (`array_get`, `array_set`, `unbox`).
- `trap_kinds(op)` — the kinds an op may raise (from the registry).
- `is_terminator(op)` — `jmp`, `ret`, `ret_void`, `throw`, `trap`.
- `has_side_effects` now includes `trap`, `i64_div_floor` and `i64_mod_floor`
  (and, since PR4, the four `i64_*_ovf` ops), so a dead-code pass must keep
  them even when their result is unused (a removed trapping divide or add
  would change observable behaviour).
  **Divergence kept deliberately in PR1a:** the legacy `div`/`mod` are *not*
  added to `has_side_effects`, because the existing optimisers rely on them
  being pure and their trap behaviour is backend-dependent anyway.
- `is_value_producing` includes `i64_div_floor` and `i64_mod_floor` (and
  every other registry Op with a dest, so the PR4 ops with no edit).
- `is_known_op` accepts every registry entry of kind Op (this also makes the
  long-standing `f64_*` ops "known" to the module validator; they were already
  emitted by ALGOL and lowered everywhere).

## Backend contract

### 1. Registry

`interpreter-ir/src/op_registry.rs`:

```rust
pub enum OpKind { Op, Builtin }
pub enum OpSupport { Lowered, Refused(&'static str) }
pub struct OpSpec {
    pub name: &'static str,
    pub kind: OpKind,
    pub family: OpFamily,
    pub arity: usize,                         // value operands (Builtin: excluding the name)
    pub dest: bool,
    pub operand_types: &'static [&'static str],
    pub may_trap: &'static [&'static str],    // kinds from exception_kind
    pub terminator: bool,
    pub introduced_by: &'static str,          // the spec slice that defined it
}
pub const STANDARD_OPS: &[OpSpec];
```

PR1a registers every `Exists` and `PR1b` row of the vocabulary table. The
registry's unit tests enforce: unique names; the type-first name rule; Builtin
entries never collide with an IIR mnemonic; every `may_trap` kind is in the
closed kind table; terminators have no dest.

### 2. Per-backend `op_support`

Each backend crate exports

```rust
pub const OP_SUPPORT: &[(&str, OpSupport)];
pub fn op_support(name: &str) -> OpSupport;
```

| Crate | Column | What "Lowered" means |
| --- | --- | --- |
| `x86_64-backend` | native x86-64 | The native AOT pipeline (`twig-aot`'s IIR rewriting + this backend's CIR lowering) compiles it. |
| `aarch64-backend` | native AArch64 | Same, for AArch64. |
| `iir-to-llvm` | LLVM | `lower_iir_to_llvm` emits it. |
| `iir-to-wasm` | WASM | `lower_iir_to_wasm` emits it. |
| `iir-to-jvm-class-file` | JVM | `lower_iir_to_jvm` emits it. |
| `iir-to-cil-bytecode` | CLR | The textual `emit_il` path (real CoreCLR, the matrix's CLR column) emits it. The binary `lower_iir_to_cil` path targets the 32-bit simulator and is narrower. |
| `iir-to-beam` | BEAM | `lower_iir_to_beam` emits it. |
| `vm-core` | VM | The dispatch table has a handler, or the default `BuiltinRegistry` registers the builtin. **Derived**, not hand-listed. |
| `jit-core` | JIT | `GenericCirJit` compiles it to JIT bytecode. An op that only runs because `JITCore` fell back to the vm-core interpreter tier is declared `Refused`, so interpreter fallback cannot masquerade as JIT support. |

`op_support` is **name-granular**. Operand-type refusals (for example the
generic JIT refusing `add` on `f64`, or BEAM refusing a `ref<…>` it has no
layout for) remain the job of each backend's validator, which already reports
them as typed errors.

Each crate has a unit test that runs `op_registry::check_op_support_table`
over its table: every `STANDARD_OPS` entry must be declared exactly once and
no undeclared name may appear. Adding a registry op therefore fails CI in all
nine crates until each one declares it.

**Derivation, not mirroring.** A hand-maintained list that mirrors code drifts
(see the lesson *"A hand-maintained list that mirrors what code does will
drift"*). Where a backend already owns an authoritative table, the Builtin rows
of `OP_SUPPORT` are checked against it by a unit test (native `V1_BUILTINS`,
LLVM `SUPPORTED_BUILTINS`, WASM/JVM/CIL/BEAM `CALL_BUILTIN_SUPPORTED_NAMES`),
and vm-core derives its answer from the dispatch table outright. Op rows are
checked behaviourally by `lang-aot/tests/op_conformance.rs`, which compiles a
case for every Lowered op through every code-generation backend. Replacing the
older tables with derivations from `OP_SUPPORT` (rather than checking agreement)
is incremental work for later PRs.

### 3. Compile-time refusal in `lang-aot`

`lang_aot::Backend` names the nine columns (`X86_64`, `Aarch64`, `Llvm`,
`Wasm`, `Jvm`, `Clr`, `Beam`, `Vm`, `Jit`) and maps each to its crate's
`op_support`. `lang_aot::check_module_for(backend, &IIRModule)` walks every
instruction, resolves its registry name, and collects every `Refused` entry
into `LangAotError::UnsupportedOps(UnsupportedOps { backend, refusals })`,
where each refusal names the function, the op and the backend's reason.
Instructions that are not registry entries are not gated (their existing
validators still apply).

Every code-generation entry point calls it **first**, before any lowering
pass: the IIR-level entry points `compile_iir_to_llvm`, `compile_iir_to_wasm`,
`compile_iir_to_jvm_class`, `compile_iir_to_cil_artifact`,
`compile_iir_to_cil_text`, `compile_iir_to_beam` and
`compile_iir_to_host_executable`, through which every `compile_source_to_*` /
`compile_file_to_*_executable` path now routes. The VM and JIT have no
lang-aot compile path; their harnesses call `check_module_for` directly.

### 4. Conformance suite

`lang-aot/tests/op_conformance.rs` holds an IIR-built case corpus (one or more
cases per registry entry) and three gates:

- `every_registry_op_has_cases` — no registry entry without a case.
- `every_lowered_op_runs_on_every_backend` — each case of a `Lowered` op
  compiles on every code-generation backend that declares it, and the output
  cases execute on every available column. Skip policy as
  `proven_columns_do_not_silently_skip`: WASM, VM and JIT are in-process and
  never skip; a toolchain column skips only when its tool is absent.
- `refused_ops_are_rejected_at_compile_time` — a case of a `Refused` op is
  rejected by `check_module_for` *and* by the backend's own compile entry point
  with `LangAotError::UnsupportedOps`, never compiled.

Expected outcomes are `Stdout`, `Exit` and `StdoutThenTrap(stdout, kind)`, and
the conformance runner's `Trapped` result carries the stdout written before the
trap, so "print, then trap" is checkable. (The older `lang_matrix` keeps its
data-less `Trapped` until the first language row that emits a PR1b op —
LANG83 PR2 — ports it.)

### 5. Ordered output stream

All output of a program — `print_i64`, `write_i64`, `putchar`, `print_str` —
is **one ordered byte stream**. A backend or harness may not keep a separate
buffer per builtin and pick one. PR1a fixes the three places that did:

- WASM harness (`lang_matrix::PrintHost`): `env.__print_i64` appended to an
  integer list while `putchar`/`__print_str` appended to bytes, and the bytes
  *won* whenever any existed, so a program mixing them lost every integer. Now
  `__print_i64` writes its decimal text and `\n` into the same byte buffer.
- VM/JIT harness runners: same either/or, same fix; and `vm-core`'s default
  `BuiltinRegistry` now provides `print_i64` and `putchar` (writing to the
  process stdout through the same `std::io::stdout()` handle as `print_str`),
  so an embedder no longer has to register them for a program to run.
- BEAM: `print_i64` used `erlang:display/1`, which writes straight from the
  emulator and bypasses the `io` server that `putchar`/`print_str` use. It now
  calls `io:format("~w~n", [X])`, byte-identical output for integers, through
  the same `io` server.

Native (`printf`/`fputc` on one `FILE*`), LLVM (`printf`/`putchar`), JVM
(`System.out`) and CLR (`Console.Out`) were already ordered.

### 6. Flush before trap

Every trap path flushes buffered output before terminating (PR1b): native
`__twig_trap` calls `fflush(stdout)`; LLVM emits `fflush(NULL)` before
`abort`; JVM/CLR flush their standard output object before throwing; BEAM's
`io` server is synchronous; WASM/VM/JIT harnesses already hold output in
memory. Test cases print, then trap, and assert both the stdout prefix and
the kind (`Expect::StdoutThenTrap`). One of them writes with `write_i64` and
`putchar`, which do not flush per call natively. The gate
`flush_before_trap_is_proven_on_every_executable_column` requires the proof on
WASM, VM and JIT always, and on LLVM, native and JVM whenever their toolchain
is present. Removing the `fflush` from `__twig_trap` makes the native proof
fail. This was checked by mutation.

## Amendment A1 (2026-12-25, owner decision on #22579): integer overflow traps

`add`, `sub`, `mul` and `neg` on integers now trap `Trap.Overflow` (kind id 5)
instead of wrapping, and a new `int_*_wrap` family is registered. This
supersedes the wrapping rows of "Families", the `div`/`mod` behaviour of
"Legacy edge behaviour" and the narrow-width wrap rule of LANG-FULL E2 for
`add`, `sub`, `mul`, `neg` and `shl`. No code has landed for it: the table
in "Legacy edge behaviour" still describes what the back ends do.

The pipeline rules around this amendment are in
[LANG107](LANG107-iir-pipeline-validation.md) §3.5.

### Three families

| Need | Ops | Users |
| --- | --- | --- |
| trap (the default) | the plain ops | ALGOL, COBOL, BASIC, typed Twig |
| wrap | `int_*_wrap` | Nib, Oct, Tetrad, Lua, Brainfuck |
| promote check | `i64_*_overflows` | Smalltalk, Python, Ruby and Lisp promotion to bignums |

A front end that promotes emits an explicit check-then-promote sequence. The
plain ops never change their trap behaviour for it.

### Checked ops

Let `T` be the instruction's `type_hint`: `u4 u8 u16 u32 i8 i16 i32 i64`
(`any` or untyped means `i64`). Float operands follow IEEE and never trap.

| Op | Traps |
| --- | --- |
| `add` `sub` `mul` `neg` | `Trap.Overflow` if the exact result is outside `T` |
| `div` | `Trap.DivZero` for a zero divisor; `Trap.Overflow` for `MIN / -1` or any quotient outside `T` |
| `mod` | `Trap.DivZero` for zero; `MIN mod -1` is 0 (as `i64_mod_floor`); since A2, `Trap.Overflow` if the result is outside `T` |
| `shl` | `Trap.Overflow` if the amount is outside `0..=N-1` or the result is outside `T` |
| `shr` | `Trap.Overflow` if the amount is outside `0..=N-1`; arithmetic shift of the exact value; since A2, `Trap.Overflow` if the result is outside `T` (equal to a logical shift for unsigned narrow types when the operand is in range; see amendment A2) |

`u64` is not a valid hint on integer arithmetic, compare or shift ops until an
unsigned family exists. `i64_div_floor` and `i64_mod_floor` are unchanged.
`i64_add_ovf`, `i64_sub_ovf`, `i64_mul_ovf` and `i64_neg_ovf` are now
**deprecated aliases** of `add`, `sub`, `mul` and `neg` at hint `i64`.

`add` `sub` `mul` `neg` `shl` `shr` list `Trap.Overflow` in their `may_trap`
sets, `div` lists `Trap.DivZero` and `Trap.Overflow`, and `mod` lists
`Trap.DivZero` and, since A2, `Trap.Overflow`. `int_shl_wrap` lists `Trap.Overflow`; the other wrap ops and
the promote checks list none. So dead-code elimination must keep an unused
checked op.

### The wrap family

| Registry name | Result |
| --- | --- |
| `int_add_wrap` `int_sub_wrap` `int_mul_wrap` | the exact result modulo 2^N |
| `int_neg_wrap` | `-a` modulo 2^N |
| `int_shl_wrap` | `a << n` modulo 2^N; the amount rule of `shl` still applies |

N is the width of the type hint, which **must be a concrete integer type**,
never `any`. Unsigned results are zero-extended and signed results
sign-extended. The names are type-first. `add_wrap` would be illegal:
`add_` is in `DISPATCH_PREFIXES`, so the native back ends would read it as
`add` with the type suffix `wrap` (see "Naming rule"). Nib's `+ - *` lower to
these ops, and so does Brainfuck's cell arithmetic (with a `u8` hint), which
replaces the VM's `u8_wrap` configuration flag. A module's meaning must not
depend on VM configuration.

### The promote checks

`i64_add_overflows a, b`, `i64_sub_overflows a, b`, `i64_mul_overflows a, b`
and `i64_neg_overflows a` return `bool`: true exactly when the matching plain
`i64` op would trap. They never trap. The width is in the name because the
result hint is `bool`.

### Lowering

Each back end uses the cheapest sequence that gives identical results.

- **Checked, every back end but BEAM:** the `i64_*_ovf` shape of "Shared
  lowering shape". For N < 64, add two signed compares against `T`'s bounds,
  then `trap 5`.
- **Checked, BEAM:** the exact bignum op, then one range check against `T`.
- **Promote checks:** the same detection, stored as a `bool` instead of
  branching to the trap.
- **Wrap:** the native wrapping instruction. For N < 64, `and mask`
  (unsigned) or `shl; sar` (signed).
- **Wrap, BEAM:** `band (2^N - 1)`, then for a signed type subtract 2^N if
  the result is at least 2^(N-1).
- **Shift amounts:** one unsigned compare, `amt >u N-1`.

## Amendment A2 (2026-12-25, #22861): data ops and the narrow-range invariant

This amendment gives normative meaning to the ops that had none outside
`vm-core`: `mov`, cells, arrays, globals, byte memory, ports, `cast` and
`type_assert`. It also defines the narrow-range invariant that A1 and
[LANG107](LANG107-iir-pipeline-validation.md) §3.5 defer to it. No code has
landed for it.

The meaning below is what a program can observe. It names no representation.
Handles, addresses, word tags, allocation order and collection are unspecified,
so an engine can be replaced without any program noticing.

### Common rules

**Values.** The abstract values are those of LANG107 §3.3. A *reference* is
`Null` or an opaque object (record, array, byte buffer, closure). It has identity
and nothing else. A program cannot turn it into an integer, make one from an
integer, or order two of them.

**Nil spelling.** `const` with a `ref<…>` hint and the literal `0` produces
`Null`. A `ref<…>` `const` with any other integer literal is a verify error.
The integer `0` is never `Null`.

**Booleans and integers.** Where an integer is required, a `Bool` is accepted as `0` or `1`. Where a `bool` is required (`type_assert`, an `array<bool>` element), an `Int` `0` or `1` is accepted as `false` or `true`. No op distinguishes `Bool` from `Int` 0/1.

**Wrong kind.** An operand of the wrong kind traps `Trap.Type`: an array index
that is a string, a field op on an array, an integer where a reference is
required. A column that keeps no run-time kinds MUST establish each kind check statically. Where it cannot, it MUST refuse the module before the first effect (`Ending::Refused`, unsupported type). It MUST NOT run the op unchecked. Such a refusal is a ledger gap against HL16, not a permitted limit.

**Check order.** An op checks its object operands left to right for `Null`
(`Trap.Null`), then for kind (`Trap.Type`), then bounds (`Trap.Bounds`), then
the value being stored (`Trap.Type`, then `Trap.Overflow`). A trapping op has no
effect: nothing is written or consumed, and `dest` is not defined. The one
exception is `io_in`, which has consumed its input when its result fails the
range check.

**Out of memory** is not a trap. An allocation that exceeds
`Limits::max_heap_bytes`, or that the engine cannot satisfy, ends the run as
`Ending::HeapLimitExceeded` (LANG107 §3.2), after earlier output is flushed.
The allocation at which this happens is unspecified. A compiled artifact MUST
fail closed: non-zero exit, and never a partial or overlapping block.

**A new trap kind.** The closed table gains one row. Ids are append-only.

| Kind | Stable id | Raised by |
| --- | --- | --- |
| `Trap.Type` | 8 | an operand of the wrong kind; a failed `type_assert`; a `cast` of a value it does not accept |

`Trap.Null` now also covers any op below that requires an object and gets
`Null`.

### `mov`

`dest <- mov v`. `srcs`: one value (variable or literal). `dest` receives `v`
unchanged. A reference is copied, not the object, so both names then denote the
same object. Trap: `Trap.Overflow` or `Trap.Type` under the narrow-range rule
only. Portable.

### Cells

A *cell* (record) is a fixed number of slots. Each slot holds any value: a full
`i64`, `f64`, `bool`, `str`, symbol, dynamic value or reference. A column that
cannot store some value refuses it as a published limit (`Ending::Refused`,
LANG108 §4.3). It MUST NOT truncate it or report `Trap.Overflow`.

| Op | `srcs` | `dest` | Meaning | Traps |
| --- | --- | --- | --- | --- |
| `alloc` | `n` | the new cell | A cell of `n` slots. `n` counts slots, **not bytes**. | `Trap.Bounds` if `n` is outside `1..=65536` |
| `field_load` | `obj, i` | slot `i` | Read slot `i`. | `Trap.Null`, `Trap.Type`, `Trap.Bounds` unless `0 <= i < n` |
| `field_store` | `obj, i, v` | none | Write `v` to slot `i`. | the same |
| `is_null` | `v` | `bool` | True exactly when `v` is `Null` (the null reference or dynamic nil). Never traps. An integer `0`, `false` and `""` are not null. | none |

`alloc` takes exactly one operand. The form with no operand is `deprecated`: it is
still accepted and means `n = 2`, a cons-cell legacy that front ends are to stop
emitting. The cap of 65,536 slots is a constant of this spec, not an engine limit:
every engine traps `Trap.Bounds` above it. A huge `alloc_array` has no such cap and
ends as `HeapLimitExceeded`.

A slot that was never written reads as the **zero of the load's hint**: `0`,
`0.0`, `false`, `""`, and `Null` for `ref<…>`, `dyn` or any other hint. This suits
a column that keeps raw words. For `str` and `dyn` hints it costs such a column a
null check on the load or a map of unset slots, unless its empty string or nil is
the zero word. A slot written as one kind and loaded under another non-narrow hint
yields the stored value unchanged.

All four are portable (LANG108 §6.5). `gc_alloc`, `gc_field_load` and
`gc_field_store` are lowered-only; `gc_alloc`'s byte count is a column matter.

#### Native cell access (#22994)

The native runtime identifies cells by live allocation metadata. The two-word
pair path and the size-explicit cell path both identify their allocations as
cells. Each keeps its existing reference tracing layout. A cell's identity
travels with the allocation when the collector moves it.

A field operation first checks for the native null value, then resolves the
handle to the exact payload base of a live cell. A nonzero handle that fails
this lookup raises `Trap.Type`. A cell access raises `Trap.Bounds` unless the
index is nonnegative and the full slot fits in the payload. The runtime
checks the index against the number of whole slots before computing a byte
offset. A failed access leaves the heap and remembered set intact.

The current native lowerers admit nonnegative literal field indices. The
x86-64 and AArch64 lowering limit remains 4,095. The runtime slot check
applies to each operation that the lowerer accepts.

The heap remains locked from lookup through the load or store. A successful
store applies the collector's write barrier before unlocking. A successful
load can return any word, so the native ABI carries the trap status separately
from the loaded value. The runtime flushes prior output before raising a trap.

Compiler-generated string length reads use the native string runtime path.
Literal string initialization writes the header through byte-buffer operations.
Both retain the string representation's length and output behavior.

### Arrays

An array has a fixed length and one element type `T`, taken from the
`array<T>` hint of its `alloc_array`. `verify` requires that hint to be
`array<T>` (new rule V26).

| Op | `srcs` | `dest` | Meaning | Traps |
| --- | --- | --- | --- | --- |
| `alloc_array` | `n` | the new array | `n` elements, each the default of `T`. `n = 0` is valid. | `Trap.Bounds` if `n < 0` |
| `array_len` | `a` | `i64` | The length. | `Trap.Null`, `Trap.Type` |
| `array_get` | `a, i` | element `i` | | `Trap.Null`, `Trap.Type`, `Trap.Bounds` unless `0 <= i < len` |
| `array_set` | `a, i, v` | none | | the same; `Trap.Type` if `v` is not a `T`; `Trap.Overflow` if `T` is narrow and `v` is outside it |

Defaults: integers `0`, `f64`/`f32` `0.0`, `bool` `false`, `str` `""`,
`ref<…>` and `array<…>` `Null`, `dyn` nil. A `ref<…>`, `array<…>` or `dyn`
element type also accepts `Null`. Bounds are checked on the full `i64` before
any narrowing. An array too large for the heap limit is `HeapLimitExceeded`.
Portable.

**Native array allocation.** The x86-64, AArch64 and LLVM lowerings submit the
signed element count to a checked runtime allocator. Scalar arrays also pass
their element width (1, 2, 4 or 8 bytes). Reference arrays use a fixed 8-byte
width and a heap kind that traces the elements. The runtime rejects negative
counts with `Trap.Bounds` before requesting memory. It checks that the count
fits in `(PTRDIFF_MAX - 8) / element_width` before computing the payload size
`8 + count * element_width`. An unrepresentable size or an allocator refusal
flushes prior output and exits nonzero with `HeapLimitExceeded`. The runtime
writes the length header only after successful allocation, then returns the
array base. A zero-length array still has a header and its own identity.
An engine with a configured heap budget also applies that budget to the
allocation.

### Globals

A global is a module-wide slot named by a literal string. The name is written
as `Operand::Str` or `Operand::Var`; both mean the name itself and never read a
register. Globals are fresh for each run and shared by all its functions.

| Op | `srcs` | `dest` | Meaning |
| --- | --- | --- | --- |
| `global_load` | `name` | the value | The last value stored. Before any store, the zero of the load's hint (as for cell slots). |
| `global_store` | `name, v` | none | Store `v`, of any kind. |

`global_load` traps only under the narrow-range rule. It never traps
`Trap.Unbound`: a language with unbound names tracks that itself. Portable.

### Byte memory

There are two forms. Both hold bytes only, and both are separate from each
other, from globals, from cells and from ports.

**Byte buffers.**

| Op | `srcs` | `dest` | Meaning | Traps |
| --- | --- | --- | --- | --- |
| `alloc_bytes` | `n` | a new buffer | `n` zero bytes. Every call returns a distinct buffer. | `Trap.Bounds` if `n < 0` |
| `load_byte` | `buf, i` | `0..=255` | Byte `i`, zero-extended. | `Trap.Null`, `Trap.Type`, `Trap.Bounds` unless `0 <= i < len` |
| `store_byte` | `buf, i, v` | none | Store the low 8 bits of integer `v`. | the same |

The x86-64, AArch64, and LLVM native implementations use the allocation
metadata of a live byte buffer for the bound. They lower allocation, reads,
and writes to the same checked native runtime ABI. See
[LANG76](LANG76-byte-memory-ops-and-heap.md) for the native and simulator
contract.

**Flat memory.** One memory of 65,536 bytes per run, all zero at the start.

| Op | `srcs` | `dest` | Meaning | Traps |
| --- | --- | --- | --- | --- |
| `load_mem` | `a` | `0..=255` | The byte at `a`. | `Trap.Type`, `Trap.Bounds` unless `0 <= a < 65536` |
| `store_mem` | `a, v` | none | Store the low 8 bits of integer `v`. | the same |

A store truncates by definition, so `store_mem` and `store_byte` never trap on
the value's size. A load is subject to the narrow-range rule: `load_byte` with
hint `i8` traps on 200. All five ops are portable. `load_mem` and `store_mem`
are `deprecated` in favour of byte buffers, which the Brainfuck port is to use.
The size of 65,536 bytes is a constant of this spec. A lowering that maps flat
memory to a smaller tape MUST keep these bounds, or refuse. It may refuse the
module before the run. It may also refuse at run time, with `Ending::Refused`, an
address that is inside 65,536 but beyond its published memory limit (LANG108 §4.3).

### Ports

| Op | `srcs` | `dest` | Meaning |
| --- | --- | --- | --- |
| `io_in` | `port` | an integer | Calls `Ports::io_in(port)` on the injected `Ports` (LANG108 DE11). |
| `io_out` | `port, v` | none | Calls `Ports::io_out(port, v)` with integer `v`. |

`port` is any `i64`; the host decides which ports exist. A host failure is an
`EngineError`, not a trap. A non-integer port or value traps `Trap.Type`. A
non-integer result from `Ports::io_in` is a host fault: `EngineError::Host`.
`io_in` is subject to the narrow-range rule, so an integer outside a narrow hint
traps `Trap.Overflow`. Ports are not memory: `io_out` cannot be read back by `io_in` or
`load_mem` unless the host chooses to.

The ordered sequence of `(port, value)` writes and of `io_in` requests is
observable, like output bytes (LANG108 §8.2 gains this row). Its interleaving
with stdout and stderr is unspecified. Portable.

`io_out` is **not** a print. A front end or pass that wants decimal output uses
`print_i64` or `write_i64`.

### `cast`

`dest <- cast v [, "T"]`. The target `T` is `srcs[1]` (`Operand::Str`) when
present, else the `type_hint`. When both are present they MUST be equal (verify
rule V27). `T` is one of `u4 u8 u16 u32 u64 i8 i16 i32 i64 bool`; any other
name is a verify error (V27).

| Target | `Int` or `Bool` source |
| --- | --- |
| `u4 u8 u16 u32` | reduced modulo 2^N, zero-extended |
| `i8 i16 i32` | reduced modulo 2^N, sign-extended |
| `u64 i64` | unchanged |
| `bool` | `false` for 0, else `true` |

`cast` is the explicit conversion, so it truncates and never traps
`Trap.Overflow`. Any other source kind traps `Trap.Type`. Floats convert with
`int_to_real` and `real_to_int_*`; strings with `i64_to_str`. Portable.

### `type_assert`

`type_assert v [, "T"]`, no `dest`. `T` is chosen as for `cast`. It does
nothing if `v` is a value of `T`, and traps `Trap.Type` otherwise. A `T` that is
not in the table below is a verify error (V27).

| `T` | Values of `T` |
| --- | --- |
| integer types (`u4 u8 u16 u32 u64 i8 i16 i32 i64`) | an integer in the range of `T` (`Bool` counts as 0/1). `u64`, like `i64`, accepts every `Int` |
| `f32 f64` | a float |
| `bool` | a `Bool`, or an `Int` 0 or 1 |
| `str` `symbol` `closure` | a value of that kind |
| `ref<…>` | a record, or `Null`. `ref<A>` and `ref<B>` are not distinguished |
| `array<T>` | an array with element type `T`, or `Null` |
| `dyn` `any` | every value |

It is a guard with a trap, not a deoptimisation request. A JIT's own guards are
CIR and are not this op. Portable.

### Lowered-only ops

These never reach the oracle and have no portable meaning (LANG108 §6.5).

| Op | Note |
| --- | --- |
| `box`, `unbox` | Representation conversions. Value identity is preserved. `unbox` of null traps `Trap.Null` (#22832). |
| `load_reg`, `store_reg` | Frame registers by index, `0..=65535`. |

### The narrow-range invariant

The *narrow* types are `u4 u8 u16 u32 i8 i16 i32`. Their ranges are the usual
ones (`u4` is `0..=15`, `i8` is `-128..=127`, and so on). `i64`, `u64`, `any`
and non-integer hints are not narrow.

**NR1. Every definition is in range.** When an instruction with a narrow hint
`T` defines `dest`, or a parameter of type `T` is bound, the value is in the
range of `T`. A store op has no `dest`, so its hint checks nothing; typed
array elements are the one exception (see "Arrays").

**NR2. How each definition gets there.**

| Definition | Rule |
| --- | --- |
| `add sub mul neg div mod shl shr` | the exact result, or `Trap.Overflow` if outside `T` |
| `int_*_wrap`, `cast` | reduced modulo 2^N |
| `and or xor not` | computed in two's complement, then reduced modulo 2^N (sign-extended for signed `T`) |
| `const` | `verify` rejects a literal outside `T`, and a non-zero integer literal under a `ref<…>` hint (V28) |
| a parameter; every other op with a `dest` (`mov`, `field_load`, `array_get`, `array_len`, `global_load`, `load_mem`, `load_byte`, `io_in`, `call`, `call_closure`, `call_builtin`, the string, float-conversion and `dyn_*` ops) | **checked**: a non-integer traps `Trap.Type` (except from the host in `io_in`, which is `EngineError::Host`); an integer outside `T` traps `Trap.Overflow` |

`ret` in a function whose `return_type` is narrow checks its operand the same
way, before the caller checks the result against the hint of its `call`.

**NR3. Operands are exact.** An op reads its operands as their exact values. A
narrow hint does not promise that they fit `T`, because an op's hint can be
narrower than its operand's register type (Nib keeps `i64` registers and runs
`u8` ops on them). So no operand is ever undefined behaviour:
`shr` shifts the exact value and then applies NR2, and comparisons compare
exact values. For operands in range this is what A1 already says. This amends
A1 in two places: `shr` and `mod` can trap `Trap.Overflow` when an operand is
outside `T` and so is the result.

**Who checks.** `verify` inserts nothing and proves only V28. The engine checks
at each definition in NR2, including parameter binding: the entry function's
`args` as well as ordinary calls, whether the callee is interpreted or
compiled. A compiled column emits the check itself. A column MAY omit a check
it can prove redundant. A column that keeps narrow values in narrow registers
MUST NOT assume an operand is in range unless it has proved it.

Two cases are free, and columns should elide both:

- a `mov` or load whose source register type (for an array, its element type) is
  within `T`;
- a `call` result whose callee `return_type` equals `T`, already checked at `ret`.

A compiled callee can have a checked and an unchecked entry: callers that have
proved the arguments in range use the unchecked one.

**Traps and optimization.** A checked definition is a possible trap site.
"Can this instruction trap" is the registry row's `can_trap`, **or** the row is
*narrow-checked* and the hint is narrow. LANG108 OP12 applies to both, so a
narrow `mov` or load is not dead code unless it is proved in range.

**The oracle** holds integers as `i64` and has one function,
`admit(value, hint)`, called at every definition and parameter binding and
nowhere else. It computes checked arithmetic in `i128` before `admit`-style
range tests. `SemError::Undefined { case: NarrowOperandOutOfRange }` is removed
from LANG107 §3.5. For objects it keeps records as optional slots (unset until
written), arrays as an element type and a vector, buffers and flat memory as
bytes, and globals as an ordered map. It never frees, and charges each
allocation's payload bytes against `max_heap_bytes` cumulatively. A
`HeapLimitExceeded` from the oracle therefore means only "did not finish within
budget", like `OutOfFuel`.
Because the oracle never frees, a garbage-heavy loop that finishes on `vm-core` can
end `HeapLimitExceeded` on the oracle. Corpus programs need a generous
`max_heap_bytes`, or they become coverage gaps.

### Divergences (findings)

The divergences are tracked in #22978. "none yet" in the Issue column means that the row has
no issue of its own. The native bounds checks are #22958 and the one-operand `io_out` is #22959.

Rows 1 to 25 are where `vm-core` differs from the above. Lines are in
`code/packages/rust/vm-core/src/dispatch.rs` unless a file is named.

| # | Where | `vm-core` today | A2 | Issue |
| --- | --- | --- | --- | --- |
| 1 | `:281` | `const` ignores a `ref<…>` hint; nil stays `Int(0)` | produces `Null` | none yet |
| 2 | `:825`, `:919`, `:1933`, `:2066`, `:779`; `core.rs:485` | no range check on `mov`, loads, parameters, entry args or returns | NR1, NR2 | none yet |
| 3 | `:215-217` | `and or xor not` under a signed narrow hint are not reduced | reduced and sign-extended | none yet |
| 4 | `:1308` | `is_null` of integer `0` is true | false | none yet |
| 5 | `:1416-1423` | `alloc`'s operand is a byte count | a slot count | none yet |
| 6 | `:1238-1248`, `:1442-1463`, `:892`, `:1200` | heap and entry caps are `VMError::Custom` strings | `HeapLimitExceeded` | #22838 (in part) |
| 7 | `:1606-1627`, `:1661-1665` | field null, kind and bounds failures are `Custom` | `Trap.Null`/`Type`/`Bounds` | none yet |
| 8 | `:1731`, `:1746` | a cell refuses `f64`, `str` and integers beyond 61 bits | any value, or a published-limit refusal | none yet |
| 9 | `:1536` | an unwritten slot reads `Int(0)` whatever the hint | zero of the hint | none yet |
| 10 | `:1260`, `:1971` | an array handle is an `Int`: forgeable and usable in arithmetic; a null or bad handle is `Custom` | opaque reference; `Trap.Null`/`Type` | none yet |
| 11 | `:1228`, `:1980-1986` | negative length and out-of-range index are `Custom` | `Trap.Bounds` | none yet |
| 12 | `:1252-1256` | `bool`, `str` and reference arrays default to `Int(0)` | per-type default | none yet |
| 13 | `:910-916` | a global name must be `Str` | `Str` or `Var` | none yet |
| 14 | `:921` | an unwritten global reads `Int(0)` whatever the hint | zero of the hint | none yet |
| 15 | `:875`, `:897` | flat memory holds any value at any `i64` address, with no bounds trap | 65,536 bytes; `Trap.Bounds` | none yet |
| 16 | `:1157-1165` | `alloc_bytes` returns `0`; all buffers alias | distinct sized buffers | none yet |
| 17 | `:1171-1205` | `load_byte`/`store_byte` check no bounds, null or kind | trap | none yet |
| 18 | `:873`, `:885`, `:1174-1175`, `:1193-1195`, `:2106`, `:2118` | a non-integer address, index, value or port becomes `0` | `Trap.Type` | none yet |
| 19 | `:875`, `:1205`, `:2108`, `:2128` | flat memory, byte buffers and ports share one map | three separate spaces | none yet |
| 20 | `:2103-2130` | `io_in`/`io_out` read and write that map; no host | `Ports::io_in`/`io_out` | none yet |
| 21 | `:2139` | `cast`/`type_assert` read the type name with `as_var()`, so a `Str` name is ignored | `Operand::Str` | none yet |
| 22 | `:2145-2151` | `cast`: `u4 i8 i16 i32` and unknown targets are identity; non-integers become `0`; `str` formats the value | table above; `Trap.Type` | none yet |
| 23 | `:2169`; `value.rs:253-267` | `type_assert` compares a name chosen by magnitude, so `i64` never matches | kind and range test | none yet |
| 24 | `:2171` | a failed assert is `VMError::TypeError` | `Trap.Type` | none yet |
| 25 | `:2541-2542` | `unbox` is a copy; null does not trap | `Trap.Null` | #22832 |
| 26 | `iir-builtin-lowering/src/global_io.rs:220-226`; `aarch64-backend/src/lib.rs:1427` | `print` is rewritten to a **one-operand** `io_out`, and the compiled back ends treat that as printing. This conflicts with LANG01, LANG107's `v, v` shape and `vm-core`, which fails on the missing operand | emit `print_i64` | #22959 |
| 27 | `x86_64-backend/src/lib.rs:1371-1420` | `load_byte`/`store_byte` have no bounds check: memory-unsafe for a tape program that leaves the tape | `Trap.Bounds` | #22958 |
| 28 | `aarch64-backend/src/lib.rs:1538-1586` | the same: `load_byte`/`store_byte` have no bounds check | `Trap.Bounds` | #22958 |
| 29 | `brainfuck-iir-compiler/src/vm.rs:366-440` | overrides `load_mem`/`store_mem` with a 30,000-cell tape, where an out-of-range load returns `0` and a store errors | 65,536 bytes; `Trap.Bounds` | none yet |

Rows 26 to 29 are outside `vm-core`; they are not an exhaustive survey of the
columns.

### Changes this requires elsewhere

| Document | Change |
| --- | --- |
| LANG83 | `Trap.Type` in the trap table and `exception_kind`; `Trap.Null` and `Trap.Bounds` 'Raised by' cells gain the A2 ops; `may_trap` sets below, and `mod` gains `Trap.Overflow`; family rows for these ops |
| LANG107 | §2.4: `alloc` takes 0 or 1 operand (not 0 to 2), `alloc_bytes` exactly 1; rules V26 to V28; §3.5: drop `NarrowOperandOutOfRange`; §3.6: add `Trap.Type` to the closed list; §3.9: cite A2 |
| LANG108 | §8.2: port traffic is observable |
| LANG01 | `io_in`/`io_out`, `cast`, `type_assert`: point here; drop "deopt" |

### Registry rows

`dest` is Required, Forbidden or Optional. `may_trap` abbreviates the `Trap.`
prefix. "Narrow" marks a narrow-checked row (NR2); it is not an `OpSpec` field
today and #22812 adds it or derives it from `dest`. `can_trap` is the answer
for a non-narrow hint.

`feature`, `since` and `lifecycle` are the fields LANG107 §2.4 requires; features
follow LANG108 §4.1. `since` 1 is the first `REGISTRY_VERSION`, which #22812
introduces. The `deprecated` operand-less form of `alloc` is a form, not a row, so
the `alloc` row stays `stable`.

| Name | Operand codes | `dest` | `may_trap` | `lowered_only` | `can_trap` | `has_effect` | Narrow | `feature` | `since` | `lifecycle` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `mov` | `v` | Required | none | false | false | false | yes | `Core` | 1 | `stable` |
| `alloc` | `v` (`v*`, 0 or 1, while the deprecated form is accepted) | Required | Type, Bounds | false | true | false | no | `Closures` | 1 | `stable` |
| `field_load` | `v, v` | Required | Null, Type, Bounds | false | true | false | yes | `Closures` | 1 | `stable` |
| `field_store` | `v, v, v` | Forbidden | Null, Type, Bounds | false | true | true | no | `Closures` | 1 | `stable` |
| `is_null` | `v` | Required | none | false | false | false | no | `Closures` | 1 | `stable` |
| `alloc_array` | `v` | Required | Type, Bounds | false | true | false | no | `Core` | 1 | `stable` |
| `array_len` | `v` | Required | Null, Type | false | true | false | yes | `Core` | 1 | `stable` |
| `array_get` | `v, v` | Required | Null, Type, Bounds | false | true | false | yes | `Core` | 1 | `stable` |
| `array_set` | `v, v, v` | Forbidden | Null, Type, Bounds, Overflow | false | true | true | no | `Core` | 1 | `stable` |
| `global_load` | `name` | Required | none | false | false | false | yes | `Core` | 1 | `stable` |
| `global_store` | `name, v` | Forbidden | none | false | false | true | no | `Core` | 1 | `stable` |
| `alloc_bytes` | `v` | Required | Type, Bounds | false | true | false | no | `Core` | 1 | `stable` |
| `load_byte` | `v, v` | Required | Null, Type, Bounds | false | true | false | yes | `Core` | 1 | `stable` |
| `store_byte` | `v, v, v` | Forbidden | Null, Type, Bounds | false | true | true | no | `Core` | 1 | `stable` |
| `load_mem` | `v` | Required | Type, Bounds | false | true | false | yes | `Core` | 1 | `deprecated` |
| `store_mem` | `v, v` | Forbidden | Type, Bounds | false | true | true | no | `Core` | 1 | `deprecated` |
| `io_in` | `v` | Required | Type | false | true | true | yes | `Core` | 1 | `stable` |
| `io_out` | `v, v` | Forbidden | Type | false | true | true | no | `Core` | 1 | `stable` |
| `cast` | `v`, optional `type` | Required | Type | false | true | false | no | `Core` | 1 | `stable` |
| `type_assert` | `v`, optional `type` | Forbidden | Type | false | true | false | no | `Core` | 1 | `stable` |
| `box` | `v` | Required | none | true | false | false | yes | `Dyn` | 1 | `stable` |
| `unbox` | `v` | Required | Null | true | true | false | yes | `Dyn` | 1 | `stable` |
| `load_reg` | `v` | Required | none | true | false | false | yes | `Core` | 1 | `stable` |
| `store_reg` | `v, v` | Forbidden | none | true | false | true | no | `Core` | 1 | `stable` |

Rows marked "yes" also list `Overflow` and `Type` in `may_trap`, reachable only
under a narrow hint. A load with `has_effect` false still reads mutable state:
no pass may move it across a store that could alias it. `alloc*` rows have no
effect because `HeapLimitExceeded` is a budget outcome, not program behaviour.

### Open questions

Each has a default, which stands unless the owner or review overrides it.

1. **A new `Trap.Type` kind.** Default: add it. The alternative, `Trap.User`,
   would make a compiler error indistinguishable from a program's own abort.
2. **Byte buffers or flat memory.** Default: keep both, flat memory
   `deprecated`.
3. **Flat memory size.** Default: 65,536. A front end with a shorter tape
   checks its own bound.

## Amendment A3 (2026-12-26, owner decision): host calls, the core prelude and intrinsics

The owner decided on 2026-12-26 that back ends are dumb: they run a small,
precise IIR core, fast, and they carry no language feature and no builtin. Rich
behaviour is lowered above them by one shared, language-blind layer. The rules
of that shape are [LANG108](LANG108-iir-universal-target.md) §17 (DE, CL, IN and
CO rules). This amendment says what it means for the registry. No code has
landed for it.

The reason is evidence. Almost every cross-engine divergence found so far is in
a builtin or a special-case op, not in core arithmetic or control flow: the
input builtins disagree on end of input, parsing, overflow, line limits and peek
(#23334); `getchar` is not registered, so `verify` rejects Brainfuck `,`
(#23327); the CLR decoded its input as UTF-8 (#23323); and each builtin is
written again in about ten places.

**What this supersedes.** "Why this exists" rejected a shared library of IIR
helper functions, and PR7 kept that rejection ("What stays rejected is direction
(1) proper"). Both are reversed for **language-neutral** builtins only: they
become functions of one shared **core prelude**. PR7's rule for a language's own
behaviour is unchanged: it is code that language's compiler or prelude writes.
"Op versus Builtin" is superseded too: back ends have no builtin table.

**No compatibility.** The owner also decided: "Take a sledgehammer to it and remove
the existing built ins and move them to the compiler and other places," and "None of
this code is released. So, I am fine with taking the risk. It might break. But that
is okay." Every builtin is removed from every engine in one cutover, with no
transitional tier (LANG108 §17.5).

### Three classes of registry row

`OpSpec` gains `tier`, and `capabilities`: the **set** of host capabilities a row needs, empty for
all but `host` rows (read input, write stdout, write stderr, port read, port write; LANG108 DE12).
`host_call` is the one row whose set is per module: one entry for each declared function.

| Tier | Meaning | May reach a back end | Lowered by |
| --- | --- | --- | --- |
| `core` | one bit-exact meaning, traps included (but see the LANG108 DE02 exceptions) | yes | every back end, or a typed refusal |
| `host` | a call that leaves the program | yes | every back end that has the facility, or a typed refusal |
| `rich` | a form front ends may emit, with a core prelude definition in force | no | the shared lowering layer |

| Tier | Rows after the cutover |
| --- | --- |
| `core` | every `Op` row except `print_str`, `i64_to_str` and the port ops, including the A1 and A2 rows, `str_from_bytes` (below) and `trap`; the `dyn_*` rows, re-spelled as ops; the control-flow and call ops of LANG107 §2.4 |
| `host` | `host_read_byte`, `host_write_byte`, `host_call` (new, below); `io_in`, `io_out` (A2) |
| `rich` | `putchar`, `write_i64`, `print_i64`, `print_str`, `i64_to_str`, `getchar`, `input_more`, `input_i64`, `input_str` |

A language's own builtins (`py_*` and the like) have **no row**: each becomes code in that
language's front end or language prelude (LANG108 §17.5).

Lowered-only `core` rows (LANG108 §6.5) keep that restriction. The `dyn_*` rows
stay `core`: they are neutral value and heap primitives, implemented in a shared
runtime crate and never inside one engine (LANG108 DE06). Until now they are
spelled as builtins; at the cutover each becomes an `Op` row, a mechanical change.

### Host calls are ops

The two byte calls are **ops** (`instr.op`), not registered builtins with a
"host" class, for three reasons.

1. The contract is then checkable by mnemonic. `call_builtin` is an open string
   namespace, which is where the drift came from. A `Core` module holds none
   (LANG108 DE08).
2. A registered op cannot be shadowed. An extension op may not take a registry
   name (LANG107 §2.4), while today's builtin tables accept an embedder's
   registration under any name, which is how a language-specific host behaviour
   gets in unnoticed. The cutover removes those tables and their registration
   APIs.
3. Analyses see the effect without decoding a call (the "Op versus Builtin"
   table).

| Name | Operand codes | `dest` | `may_trap` | `can_trap` | `has_effect` | `feature` |
| --- | --- | --- | --- | --- | --- | --- |
| `host_read_byte` | `v*`: 0 or 1, an `Int` literal | Required | none | false | true | `Core` |
| `host_write_byte` | `v` | Forbidden | Type, Overflow | true | true | `Core` |

Both are `stable` once landed, with `since` set to the registry version that
adds them.

**`dest <- host_read_byte [eof]`.** Takes the next byte of the program's input stream.

- The result is the byte unchanged, `0..=255`. At end of input it is `-1`, or `eof` when the operand
  is given. No decoding, no newline translation, no text mode: a host MUST open the stream in binary
  mode (a Windows text-mode stdin would rewrite CR LF).
- The type hint MUST hold every possible result, so this call can never trap under the narrow-range
  rule. The verifier enforces it (`BadTypeHint`):

| Form | Allowed hints |
| --- | --- |
| no operand | those that hold `-1..=255`: `i16`, `i32`, `i64` |
| `eof` | those that hold `0..=255` and `eof`: `u8`, `u16`, `u32`, `i16`, `i32`, `i64` |

- `u8` cannot hold `-1`, so a `u8`-only column (the tiny column, LANG108 §12.5) uses the operand
  form. With hint `u8`, `eof` is in `0..=255` and is then the same as a data byte; that is the
  program's choice. Brainfuck `,` is `host_read_byte 0` with hint `u8`. `u4` cannot hold a byte and
  is never allowed.
- End of input is **sticky**: after the first end of input, every later read in the run reports end
  of input, even if a terminal could supply more.
- The call blocks until a byte or end of input is known. It never yields
  "nothing yet".
- Output the program wrote before the call, to stdout or stderr, MUST reach the
  host's sink before the call can block (LANG108 DE13). `io_in` is a read in the
  same sense.
- How far the engine reads ahead from the underlying stream is unspecified.

**`host_write_byte v`.** Appends one byte to the program's output stream, the
ordered stream of §5.

- `v` is an integer in `0..=255`, written unchanged.
- A non-integer traps `Trap.Type`. An integer outside the range traps
  `Trap.Overflow`: truncation is never implicit. A form that truncates says so
  in IIR (`and v, 255`).
- Buffering is unspecified, but all written bytes MUST reach the sink before a
  read that blocks and before the run ends, however it ends (LANG108 DE13).
- An engine that checks the kind of `v` at run time (the VM, the oracle, BEAM)
  traps `Trap.Type` as above. An engine that compiles `v` to a raw machine word
  MUST know `v` is an integer before it runs: the operand's type is `bool` or an
  integer type, it is a comparison result, or it is a call result whose callee
  returns one. If `v` is provably a float or a string, the write traps
  `Trap.Type` as above. Otherwise (`any`, a reference, an unknown hint, or
  definitions that disagree) the engine refuses the module before the first
  effect with a typed refusal; it never writes the raw word. An `any` argument
  passed into an integer parameter is a known gap in this proof (#23602).

**No mixing with the old I/O builtins.** Until the cutover deletes them (LANG108
CO rules), the old I/O builtins (`putchar`, `print_i64`, `write_i64`,
`print_str`, `print_string`, `print`, `getchar` and `input_*`) and the port ops
`io_in` and `io_out` do not go through the injected streams of LANG108 DE11.
A module that holds both a host byte op and any of them would interleave two
streams, so its output order could differ between engines. Every engine
refuses such a module before the first effect with a typed refusal.

**Failures.** End of input is a value, not a failure. Every other failure ends
the run with a typed host error, not a trap; a program cannot catch it, and the
op has no result.

| `HostError` code | When |
| --- | --- |
| `ReadFailed` | the input stream reports an error other than end of input |
| `WriteFailed` | a write or flush fails: closed pipe, full disk, short write that cannot be completed |
| `Denied` | the host was not granted the capability the call needs |

Through `IirEngine` this is `EngineError::Host` with the code and location
(LANG107 §3.2). On a read or port failure the engine first flushes the output
already written, and reports that first failure even if the flush fails too. After
`WriteFailed` it makes no further write or flush. A compiled artifact writes
`host: <code>` to stderr and exits non-zero; it MUST NOT report success after a
failed flush, or die silently on `SIGPIPE`. There is no stderr byte call yet; one
is added by amendment when a front end needs it.

**Capabilities.** Reading input and writing output are separate capabilities
(Spec 13 `stdin:read:*` and `stdout:write:*`, which covers stderr too; CLAUDE.md rules 16 to 19). A host
passes each as its own narrow interface, `ByteInput`, `ByteOutput` or `Ports`
(LANG107 §3.2), never as one bundle. The verifier derives a module's capability
manifest from the host ops it holds, and the driver refuses a
missing or denied capability before the first effect (LANG108 DE12). A runtime
`Denied` stays as defence in depth. No engine or runtime acquires a stream by
default. Clock and file calls are later amendments, each behind its own
capability.

**Embedder functions.** `host_call` is how a program calls a function that the embedding
application owns. The rules are LANG108 §17 HC01 to HC09.

| Name | Operand codes | `dest` | `may_trap` | `can_trap` | `has_effect` | `feature` |
| --- | --- | --- | --- | --- | --- | --- |
| `host_call` | `v`, then `v*`: the function name (a `Var`, not a register, as for `call`), then the arguments | Optional | Type, Overflow | true | true | `HostFunctions` |

It is `stable` once landed. `dest` is present exactly when the declared result is not `void`. The
arguments and the result follow the declaration (LANG107 V30). It calls the injected
`HostFunctions::call(id, args)` once and adds no meaning of its own.

| `HostError` code | When |
| --- | --- |
| `Unbound` | a declared function has no binding; raised before the first effect |
| `SignatureMismatch` | a declared function's binding has a different signature; raised before the first effect |
| `Denied` | the function was not granted |
| `CallFailed` | the function reports a failure |
| `BadResult` | the result does not match the declared result type, including a value for `void` or none for a non-`void` result |

A name in the `__prelude_` namespace, one that is a registry op or builtin, or one in
`REMOVED_BUILTINS` is refused. No language builtin is ever a host function (LANG108 HC08).

**Ports.** `io_in` and `io_out` keep their A2 meaning and are reclassed `host`.
They are not streams and do no printing.

### Rich rows become core prelude functions

A front end emits these names, each with the spelling it has today (`call_builtin`,
or `instr.op` for `print_str` and `i64_to_str`). The shared lowering layer rewrites
each into a `call` of a core prelude function, written once in portable IIR from
`core` and `host` rows only. That definition is the meaning of the name, and no
engine has code for it. The four input forms move together, because they share one
input position.

| Rich form | Core prelude function | Meaning |
| --- | --- | --- |
| `putchar v` | `__prelude_putchar(v: i64) -> void` | `b = and v, 255` with hint `u8`, then `host_write_byte b` |
| `write_i64 v` | `__prelude_write_i64(v: i64) -> void` | the decimal text of `v`: `-` for a negative value, no leading zeros, `MIN` exact; no newline |
| `print_i64 v` | `__prelude_print_i64(v: i64) -> void` | `write_i64 v`, then byte 10 |
| `print_str s` | `__prelude_print_str(s: str) -> void` | each byte of `s` in order; no newline |
| `dest <- getchar` | `__prelude_next_byte() -> i64` | the next unconsumed byte, or `-1`; the `dest` hint is as for `host_read_byte` with no operand |
| `dest <- input_more` | `__prelude_input_more() -> i64` | `1` if an unconsumed byte exists, else `0`; consumes nothing |
| `dest <- input_i64` | `__prelude_input_i64() -> i64` | one line parsed as an `i64` (below) |
| `dest <- input_str` | `__prelude_input_str() -> str` | one line as a `str` (below) |
| `dest <- i64_to_str v` | `__prelude_i64_to_str(v: i64) -> str` | the same text as `write_i64 v`, as a `str` |

A parameter or result typed `i64` or `str` follows the checked rule of "Narrow ranges": a narrower
integer operand is accepted unchanged, an operand of another kind traps `Trap.Type`, and a narrow
`dest` hint on the rich form applies to the call's `dest`, so a value outside it traps
`Trap.Overflow`. `__prelude_putchar` therefore truncates any `i64` and never traps in
`host_write_byte`.

**One input position.** `input_more` needs a byte of lookahead, so the prelude
keeps at most one peeked byte in a global, and every input form, including a
`host_read_byte` a front end wrote itself, is lowered through
`__prelude_next_byte` in a module that uses `input_more` (an `eof` operand becomes
a test for `-1` after the call). No byte is skipped or read twice when the forms
are mixed.

**Lines.** A line is the bytes up to the next byte 10, which is consumed and not
part of the line. End of input also ends a line. No other byte is special: CR
and NUL are data.

**`input_i64`.** The line MUST match: optional spaces or tabs, an optional `+`
or `-`, one or more digits `0` to `9`, optional spaces or tabs, an optional CR.

- The line is parsed from left to right. **As soon as** the value of the digits
  read so far leaves `i64` (with the sign, so `-9223372036854775808` is valid),
  the call traps `Trap.Overflow`, without reading further. So an overlong digit
  run followed by garbage is `Trap.Overflow`, not `Trap.ConvRange`.
- Any other line that does not match, an empty line, and end of input with no
  bytes trap `Trap.ConvRange`. `Trap.ConvRange` therefore also means "this input
  has no value of the target type". No new kind is added.
- That conflates end of input with a malformed line, so a program that must tell
  them apart calls `input_more` first; it is the guard.
- The result is never a silent `0`. A language that wants `0`, or a re-prompt,
  reads a string and parses it in its own code. Today's engines give `0` or a
  prefix, so this is a behaviour change.
- A leading run of zeros or blanks of any length is accepted, and the parse uses
  bounded memory.

**`input_str`.** The result is the line's bytes. At end of input with no bytes it
is `""`; `input_more` tells the two apart. The limit is the module's string
ceiling (PR5, "Bounds, traps and the ceiling"): a line longer than it ends the
run with that typed limit, kind `Trap.Overflow`, raised at the first byte past
the ceiling, without buffering the rest of the line. A smaller heap limit may end
the run first as `HeapLimitExceeded`.

**A new core op.** `dest <- str_from_bytes buf, n` yields a new `str` holding a
**copy** of the first `n` bytes of byte buffer `buf`: a later write to `buf` does
not change it. It does **no validation** of the bytes. A `str` has no encoding
(see "What a string is in the IIR"), so bytes that are not valid UTF-8 are not an
error. A literal can already spell any byte (`Operand::Bytes`, PR5b); the need
here is to **build** a string at run time, which `input_str` must do.

| Name | Operand codes | `dest` | `may_trap` | `lowered_only` | `can_trap` | `has_effect` | Narrow | `feature` | `since` | `lifecycle` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `str_from_bytes` | `v, v` | Required | Null, Type, Bounds, Overflow | false | true | false | no | `Core` | the version that adds it | `stable` |

It is tier `core`, its `dest` hint is `str`, and it traps `Trap.Null` for a null
`buf`, `Trap.Type` for an operand of the wrong kind, `Trap.Bounds` unless
`0 <= n <= len`, and `Trap.Overflow` above the string ceiling. It reads mutable
memory, so no pass moves it across a store that could alias `buf`.

**Reserved names.** Names beginning `__prelude_` belong to the core prelude,
for **functions and globals**. A front end that defines, imports, exports, calls,
loads or stores one is rejected, so user code cannot write prelude state such as
the peeked byte.

### Intrinsics at the registry level

A back end MAY run a native sequence in place of one core prelude function. It
declares each one beside its `OP_SUPPORT`:

```rust
pub struct Intrinsic {
    pub function: &'static str,          // a core prelude function
    pub definition: Digest,              // the closure digest it was proven against
    pub proof: &'static ProofRecord,     // the committed proof artifact
}
pub struct ProofRecord {
    pub definition: Digest,              // the digest the run actually compared
    pub test: &'static str,              // the differential test
    pub seed: u64,
    pub sequences: u32,                  // fuzzed call sequences run
}
pub const INTRINSICS: &[Intrinsic];
```

`Digest` covers the canonical form of the function, of the transitive closure of
the prelude functions it calls and of the prelude globals they use, plus
`REGISTRY_VERSION`. A registry bump therefore invalidates every proof, on
purpose (LANG108 IN05). The proof test writes the record and fails if the committed
one differs. A registry test MUST reject an entry that names no core prelude
function, or whose `definition` or `proof.definition` is not the shipped digest.
A rich row never appears in `OP_SUPPORT`, and `check_op_support_table` ranges over
`core` and `host` rows. The equivalence rule itself, over call
sequences and post-state, is LANG108 §17 (IN rules).

### Changes this requires elsewhere

| Document | Change |
| --- | --- |
| LANG83 | `tier` and `capabilities` on `OpSpec`; rows for `host_read_byte`, `host_write_byte`, `host_call`, `str_from_bytes`, `getchar`, `input_more`, `input_i64` and `input_str`; `dyn_*` rows become `Op`; conformance cases for every row |
| LANG83 trap table | 'Raised by' gains: `Trap.Bounds`, `str_from_bytes` with `n` outside `0..=len`; `Trap.Null`, `str_from_bytes` of a null buffer; `Trap.ConvRange`, `input_i64`; `Trap.Overflow`, `host_write_byte` outside `0..=255`, `input_i64` outside `i64`, and `input_str` and `str_from_bytes` past the string ceiling; `Trap.Type`, `host_write_byte` of a non-integer and `str_from_bytes` given an operand of the wrong kind |
| LANG107 | §2.11: a `Core` stage; §3.2: `Host` is replaced by `ByteInput`, `ByteOutput` and `Ports`, `read_input` by `read_byte() -> Result<Option<u8>, HostError>`, and `IirEngine::run` takes `&VerifiedModule<Core>`; `HostError` codes above |
| LANG107, for `host_call` | rules V29 and V30; `HostFunctions`; `HostSignature` and `HostType`; the `HostError` codes `Unbound`, `SignatureMismatch`, `CallFailed` and `BadResult` |
| LANG108 | §17 |

## PR plan

- **PR1a — contract (this slice).** This spec; `op_registry.rs`; the
  `opcodes.rs` predicates; `Trap.Overflow`, `Trap.User`, stable kind ids and the
  language-kind table; `op_support` in all nine backend crates; vm-core default
  output builtins; `lang_aot::Backend`, `check_module_for` and the IIR-level
  entry points; `op_conformance.rs`; the ordered-output fixes with a mixed
  `print_i64`/`print_str` ALGOL matrix test and an IIR-level `print_i64` +
  `putchar` ordering case.
- **PR1b — first op family on every backend.** `write_i64`, `i64_div_floor`,
  `i64_mod_floor`, `trap`. Shared lowering shape: pre-check `b == 0` → trap
  `DivZero`; `b == -1 && a == MIN` → trap `Overflow` (mod: result `0`); then
  `q = a / b; r = a % b; if r != 0 && (r ^ b) < 0 { q -= 1; r += b }`. Native
  runtime gains `__twig_write_i64` and `__twig_trap(int32)` (flush, kind name to
  stderr, `abort`); LLVM emits self-contained `linkonce_odr` definitions so the
  harness C runtime becomes unnecessary; WASM imports `env.__write_i64` and
  `env.__trap`; JVM uses `Math.floorDiv/floorMod` after the pre-check and
  `RuntimeException(kind)`; CLR `Console.Write(int64)` and `Exception(kind)`;
  BEAM `io:put_chars(integer_to_list(X))` and `erlang:error({iir_trap, K})`;
  vm-core `VMError::Trap { kind }` (also fixing the `MIN / -1` panic); JIT
  `DIV_FLOOR_I64`/`MOD_FLOOR_I64`/`TRAP`. Cases: sign table (±7, ±2), zero
  divisor, `MIN / -1`, `MIN / 1`, print-then-trap. May split per backend.
- **PR2 — Ruby frontend** on these ops (`rb_int_div` = `i64_div_floor`, `puts`
  = `print_i64`, `StdoutThenTrap` rows).
- **PR3 — Perl** (`print` = `write_i64`). Landed as LANG84 phase 4a: the
  Perl frontend emits `call_builtin write_i64` (no more `pl_print_int`), and
  eleven `lang_matrix` rows run it; the matrix WASM host and VM/JIT runners
  now provide `write_i64` on the ordered sink. No Perl row emits a floor op
  or traps yet (the subset has no `/`, `%` or `int()`).
- **PR4 — overflow family** (`i64_add_ovf`, `i64_sub_ovf`, `i64_mul_ovf`,
  `i64_neg_ovf`), registered and lowered on all nine backends in one slice;
  see "PR4 — the overflow family". `i64_div_trunc` / `i64_mod_trunc` stay
  `Later`.
- **PR5 — runtime strings** (PR5a and PR5b landed; PR5c–PR5e planned): the E4 byte-string family
  fails closed with registered traps and a size ceiling (5a), is byte-exact on
  every column (5b), gains `i64_to_str` (5c), compiles on the JIT (5d), and is
  a binary on BEAM (5e). It unblocks LANG84 Perl 4d, Python 7d, JavaScript 6f
  and Ruby `rb-str-puts`. See "PR5 — runtime strings".
- **PR6 — floats + Python/JavaScript formatting.** PR6 is
  split: **PR6a** (`write_f64_py`, `write_f64_js` and each backend's
  shortest-digits core; see "PR6a — shortest round-trip float output") and
  **PR6b** (`f64_div_floor`, `f64_mod_floor`; `f64_is_nan` is superseded by
  PR7's `f64_class`, `i64_to_str` moved to PR5c, and the `f64_to_str_*`
  family was withdrawn by PR7).
- **PR6c — IEEE `f64` arithmetic and the sign bit** (`f64_add`, `f64_sub`,
  `f64_mul`, `f64_div`, `f64_neg`, `f64_signbit`), the prerequisite for
  LANG84 JavaScript 6e (`console.log(-0)` prints `-0`; `1/0` prints
  `Infinity`). See "PR6c — IEEE f64 arithmetic and the sign bit".
- **PR7 — language neutrality** (PR7a–PR7h): `write_f64_py`/`write_f64_js`
  give way to the neutral `f64_class`/`f64_digits`/`f64_exp10` plus
  compiler-emitted layout helpers; `Trap.ReferenceError` becomes
  `Trap.Unbound` (landed, PR7d); Lisp-family semantics leave the `dyn_*` runtime; a
  registry test forbids language names. See "PR7 — language neutrality".

## PR1b — what landed

All four PR1b operations are `Lowered` on all nine backends. The shared
lowering shape is "test the edges, then divide." No backend lets a hardware or
library divide see a zero divisor or `MIN / -1`. On those edges x86 raises
SIGFPE, LLVM has undefined behaviour, AArch64 returns 0 or `MIN`, WASM traps
without a kind, the JVM returns `MIN` or throws `ArithmeticException`, the CLR
throws, and BEAM returns a bignum or raises `badarith`.

| Backend | `i64_div_floor` / `i64_mod_floor` | `write_i64` |
| --- | --- | --- |
| x86-64 | `test`/`cmp` guards, `cqo; idiv`, fix-up via `xor`-sign test (R8 scratch) | `__twig_write_i64` (`printf("%lld")`, no per-call flush) |
| AArch64 | `cbnz`/`add #1`+`cbnz`/`cmp` guards, `sdiv`+`msub`, `eor`+`cmp #0` fix-up | `__twig_write_i64` |
| LLVM | `icmp`+`br` to trap blocks, `sdiv`/`srem`, `select` fix-up; mod divides by 1 for `b = -1` | module-local `@__iir_write_i64` |
| WASM | `i64.eqz`/`i64.eq` + `if` guards, `div_s`/`rem_s` with recomputed remainder (no scratch locals) | `env.__write_i64` |
| JVM | `lcmp`/`ifne` guards, then `Math.floorDiv`/`floorMod` | `System.out.print(J)V` |
| CLR (textual) | `bne.un` guards, `div`/`rem` fix-up; mod stores 0 for `b = -1` | `Console.Write(int64)` |
| BEAM | `is_eq_exact` guards, branchy fix-up over truncating `div`/`rem`, temp in an allocated (GC-rooted) register | `io:format("~w", [X])` |
| VM | `floor_divmod` handler | default builtin, same stdout handle |
| JIT | `DIV_FLOOR_I64` / `MOD_FLOOR_I64` bytecodes | `CALL_BUILTIN` to the embedder sink |

Supporting changes:

- `jit_core::CIRInstr::is_pure` treats `trap` and the floor ops as impure, so
  dead-code elimination keeps an unused trapping divide. A conformance case
  pins that.
- `lang_aot::concretize_scalar_any_for_jvm` keeps a module that uses
  `write_i64`, `i64_div_floor` or `i64_mod_floor` on the wide i64 model. These
  ops are defined on i64.
- vm-core's legacy `div`/`mod` wrap on `MIN / -1` instead of panicking the
  host.
- The binary CLR path, `lower_iir_to_cil` for the 32-bit simulator, does not
  lower the PR1b ops. It returns a typed `UnsupportedOp`. `op_support`
  describes the textual path (§2).
- `op_conformance` gains a JVM execution column: real `java`, verifier on,
  class files at version 49. It also adds the gates
  `pr1b_ops_are_lowered_on_every_backend` and
  `flush_before_trap_is_proven_on_every_executable_column`. A column that
  traps must report the kind; `None` is a failure.

Local evidence and its limits: native x86-64, LLVM (clang), WASM, JVM (JDK 21),
VM and JIT execute every case. CLR and BEAM are compile-only locally, with no
`dotnet` or `erl`, and CI executes them. Their unit tests pin the emitted
IL/BEAM. The BEAM tests also execute the emitted floor sequence on a model of
the opcodes it uses. AArch64 is structural: each expected word comes from
`aarch64-encoder`. The macOS ARM64 CI leg runs it.

`lang_matrix` keeps its data-less `RunResult::Trapped`, and its WASM/VM/JIT
hosts do not yet provide `write_i64`/`__trap`. No language row emits a PR1b op
yet. LANG83 PR2 (Ruby), the first that does, ports `StdoutThenTrap` and those
host imports. (Done: see "PR2 — what landed".)

## PR2 — what landed

LANG84 phase 5a. `ruby-iir-compiler` emits `i64_div_floor` for `/`,
`i64_mod_floor` for `%` and `print_i64` for `puts` (plus `putchar 10` for
`puts()`); the Ruby-named builtins (`rb_int_div`, `rb_puts_int`, …) are gone.
A zero divisor is a run-time `Trap.DivZero`, as Ruby's `ZeroDivisionError` is,
not a compile error. `Language::Ruby` has thirteen `lang_matrix` rows on all
eight executable columns, and `check_module_for` passes on all nine backends.

The matrix now carries the trap data the conformance suite already had:

- `Expect::StdoutThenTrap(stdout, kind)` and `RunResult::TrappedAfter {
  stdout, kind }`. The data-less `Expect::Trap` / `RunResult::Trapped` stay
  for the older rows (bounds traps whose kind no row asserts yet).
- Kind sources: native, LLVM, JVM and CLR stderr (the first `Trap.` word);
  WASM's `env.__trap` id through `exception_kind::trap_kind_name` (the matrix
  `PrintHost` now resolves `env.__trap`); `VMError::Trap { kind }` on the VM
  and JIT; on BEAM a `try … catch error:K` launcher prints the reason atom
  between sentinels.
- Four Ruby rows trap: output then a zero divisor, a zero modulus, a zero
  divisor in a second `puts` argument (nothing printed, because Ruby evaluates
  every argument first), and a divisor that is zero only after evaluation.

Local evidence: native x86-64, LLVM, WASM, JVM, VM and JIT executed all 78 of
their Ruby cells, 24 of them trapping with the right stdout and kind. CLR and
BEAM are compile-checked locally and execute in CI.

## PR4 — the overflow family

Python's and Ruby's integers are unbounded. A frontend that keeps small
integers in an `i64` needs to know, *exactly*, when an operation leaves the
`i64` range, so it can promote to a bignum (later, by catching the trap) or
report an error. PR4 adds the four checked operations that make that
observable on every backend:

| Op | Result | Traps `Trap.Overflow` when |
| --- | --- | --- |
| `i64_add_ovf a, b` | `a + b` | the exact sum is outside `[MIN, MAX]` |
| `i64_sub_ovf a, b` | `a - b` | the exact difference is outside the range |
| `i64_mul_ovf a, b` | `a * b` | the exact product is outside the range (`MIN * -1` included) |
| `i64_neg_ovf a` | `-a` | `a == MIN` |

They are type-first (`i64_add_ovf`, never `add_ovf`): the native backends and
the generic JIT dispatch on `add_`, `sub_`, `mul_` and `neg_` prefixes, and an
`add_ovf` would be lowered as a *wrapping* add with a nonsense type suffix. The
registry test `names_avoid_dispatch_prefixes` already lists `add_ovf` and
`neg_ovf` as names it must reject. They pass through `jit_core::specialise`
unchanged (it type-suffixes only the classic `add`/`sub`/`mul`/`neg`).

No other trap kind is possible, and no operand edge is undefined, so the
registry entries list `may_trap: [Trap.Overflow]`. Like the PR1b ops they are
side-effecting (`has_side_effects`, `CIRInstr::is_pure` → impure), so
dead-code elimination keeps an unused checked add whose only observable effect
is its trap, and they are wide-model evidence for
`concretize_scalar_any_for_jvm` (an op *defined* on i64 must not be narrowed to
`int`). That evidence is now derived from the registry — every Op with an
`i64` operand type — instead of a hand-kept name list.

### Shared lowering shape

"Detect, then trap; never let a wrapped value escape." Each backend computes
the overflow condition with whatever its target offers, branches to the same
trap sequence PR1b established (flush, report the kind, terminate), and only
then writes the destination. A destination that aliases an operand
(`x = i64_add_ovf x, y`) is therefore safe everywhere: the operands are read
before the store.

| Backend | `i64_add_ovf` / `i64_sub_ovf` | `i64_mul_ovf` | `i64_neg_ovf` |
| --- | --- | --- | --- |
| x86-64 | `add`/`sub r64` sets OF; `jno` over the trap | `imul r64, r64` sets OF exactly when the signed 128-bit product does not fit; `jno` | `neg r64` sets OF only for `MIN`; `jno` |
| AArch64 | `adds`/`subs` set V; `b.vc` over the trap | `mul` (low half) + `smulh` (high half); `cmp hi, lo, asr #63`; `b.eq` over the trap | `negs` (= `subs xd, xzr, xm`) sets V only for `MIN`; `b.vc` |
| LLVM | `@llvm.sadd.with.overflow.i64` / `@llvm.ssub.with.overflow.i64`; `extractvalue` the flag; `br` to a trap block | `@llvm.smul.with.overflow.i64` | `@llvm.ssub.with.overflow.i64(0, a)` |
| WASM | no flag: sign test `((a ^ r) & (b ^ r)) < 0` for add, `((a ^ b) & (a ^ r)) < 0` for sub, with `r` recomputed (no scratch local) | no wide multiply: `a == -1 && b == MIN` → trap; else `a != 0 && (a * b) / a != b` → trap | `a == MIN` → trap; else `0 - a` |
| JVM | the WASM sign test on `long`, `ifge` over the trap | the WASM guards with `lmul`/`ldiv` | `lcmp` against `MIN` |
| CLR (textual) | the WASM sign test on `int64`, `bge` over the trap | the WASM guards (the `-1 × MIN` guard also keeps `div` from throwing) | `bne.un` against `MIN` |
| BEAM | exact bignum `+`/`-` (`gc_bif2`), then `is_lt` range checks against `MIN` and `MAX` | exact bignum `*`, same range checks | `0 - a`, same range checks |
| VM | `checked_add` / `checked_sub` / `checked_mul` / `checked_neg` → `VMError::Trap { kind: "Trap.Overflow" }` | | |
| JIT | `ADD_OVF_I64` / `SUB_OVF_I64` / `MUL_OVF_I64` / `NEG_OVF_I64` bytecodes (`checked_*`); error slot `trap: Trap.Overflow`, drained by `JITCore` | | |

Why the multiply guard is exact on WASM/JVM/CLR: if no overflow happened, the
wrapped product `p` equals `a * b`, so `p / a == b`. If it did, `p` differs
from `a * b` by a non-zero multiple of 2^64, which is larger than `|a|`, so
`p / a` cannot truncate back to `b`. The one product whose check would itself
overflow (`p = MIN`, divided by `a = -1`) is exactly the `-1 × MIN` case, which
is tested first.

**Divergences from the PR4 plan, and why.**

- *JVM:* the plan allowed `Math.addExact` / `subtractExact` /
  `multiplyExact` / `negateExact`. They throw `ArithmeticException`: no kind,
  and no `System.out` flush. Turning that into the LANG83 trap needs an
  exception-table entry, which `iir-to-jvm-class-file` does not emit. So PR4
  pre-checks, exactly as PR1b's floor division does. It needs no JDK 9+
  method (`Math.multiplyHigh`), so the class still runs on every JVM the
  backend targets.
- *CLR:* the plan allowed `add.ovf` / `sub.ovf` / `mul.ovf`, which throw
  `System.OverflowException`. Mapping that to the kind needs a `.try`/`catch`
  region, which the textual path has never emitted, and CoreCLR is stricter
  about protected-region stack shape than `ilasm` (Perl 4a). With no local
  `dotnet`, PR4 uses the branch-around shape PR1b already proved in CI. The
  observable result is identical: `Console.Out.Flush()`, then
  `System.Exception("Trap.Overflow")`.
- The binary CLR path (`lower_iir_to_cil`, the 32-bit simulator) refuses the
  PR4 ops with a typed `UnsupportedOp`, like the PR1b ops. `op_support`
  describes the textual path (§2).

### Conformance cases

`op_conformance` gains, for each op, cases at the edges of the range: `MAX + 0`,
`MAX - 1 + 1`, `MIN + (-1)`, `MAX + 1`, `MIN - 1`, `MAX - (-1)`, `MIN - 0`,
`MIN * 1`, `MIN * -1`, `-1 * MIN`, `2^32 * 2^31` (= `2^63`, one past `MAX`),
`-2^32 * 2^31` (= `MIN`, which fits), `3_037_000_500²` (just past `MAX`),
`neg MIN`, `neg MAX`, `neg 0`. Every trapping case prints first and then traps
(`Expect::StdoutThenTrap`), and one case discards its result (DCE must keep it).
One case uses no `print_i64`: it writes with `putchar` only, so the JVM narrowing
pass is actually exercised. The gate `pr4_ops_are_lowered_on_every_backend`
pins that every backend lowers all four.

Local evidence and its limits are those of PR1b: native x86-64, LLVM (clang),
WASM, JVM, VM and JIT execute every case. CLR, BEAM and AArch64 are structural
locally (IL text, BEAM instruction streams, and AArch64 words compared against
`aarch64-encoder`'s own encodings, which gains `adds`, `subs`, `negs`, `smulh`
and `cmp … asr #imm` for this PR), and execute in CI.

## PR4's first frontend: Python (LANG84 phase 7a)

`python-iir-compiler`'s release path is the first frontend to emit the PR4
ops. Python `+ - *` and unary `-` on `i64` are `i64_add_ovf`, `i64_sub_ovf`,
`i64_mul_ovf` and `i64_neg_ovf`. Where CPython would produce an `int`
outside `i64`, the program prints its output so far and stops with
`Trap.Overflow`. That is the frontend's stated divergence until traps are
catchable and it can promote to a bignum. `//` and `%` are the PR1b floor
ops. A divisor known to be `-1` is folded (`a // -1` is `i64_neg_ovf a`,
`a % -1` is `0`), so `MIN // -1` and `MIN % -1` never reach a backend's
divide.

`lang_matrix` carries the trap data through the same `StdoutThenTrap` port
as PR2 (Ruby). Five Python rows are the first matrix rows whose kind is
`Trap.Overflow`: `MAX + 1`, `MIN - 1`, `3037000500²`, `-MIN` and `MIN // -1`.
Each one checks the stdout before the trap and the kind on every column.
Locally, native, LLVM, WASM, JVM, VM and JIT reported the right kind for
all of them. CLR and BEAM run in CI.

## PR5 — runtime strings

**Status:** PR5a landed (2026-11-02; see "What PR5a landed"); PR5b
implemented (2026-11-03; see "What PR5b landed"); PR5c–PR5e planned. PR5 makes LANG-FULL E4's byte
strings a registry family that means the same thing on all nine columns, and
adds one op, `i64_to_str`. It unblocks the first string subsets of four
frontends: Perl 4d, Python 7d, JavaScript 6f and Ruby `rb-str-puts` (LANG84).

PR5 adds almost no vocabulary. The seven `str_*` ops and `print_str` have been
in the registry since PR1a (`introduced_by: "LANG-FULL E4"`). Eight columns
declare them `Lowered`; the JIT declares them `Refused(INTERPRETER_TIER_ONLY)`.
E4 and E4-dyn (`lang-full-e4-strings.md`, `lang-full-e4-dyn-strings.md`)
brought them to runtime operands on seven backends, BEAM came later, and BASIC,
ALGOL, COBOL and Twig rows use them on every column. What is missing is the
*contract*. The registry says an out-of-range `str_index` raises
`Trap.Bounds`, and no column reports that kind. The registry says a string is
bytes, and three columns hold UTF-16 or require valid UTF-8. A dynamic-language
frontend cannot build on that. Its first program prints `"héllo"`, and its
second indexes past the end.

### What a string is in the IIR

A `str` value is an **immutable sequence of bytes** whose length lies between 0
and the module's string ceiling (below). The IIR gives the bytes no encoding:
`str_len` counts bytes, `str_index` reads one byte (0–255), and `print_str`
writes the bytes unchanged. Every frontend in the repository stores its text as
UTF-8. A string literal is the UTF-8 encoding of its `Operand::Str`.

Characters (code points, UTF-16 units, graphemes) are a **language's rule**.
So, by PR7, they belong to the compiler, which emits them as module code over
the byte ops. The same five source characters show why no single character
op could serve all four languages:

| Program (UTF-8 source) | Bytes | Python `len` | JavaScript `.length` | Ruby `.length` | Perl `length` (no `use utf8`) |
| --- | --- | --- | --- | --- | --- |
| `"héllo"` | `68 C3 A9 6C 6C 6F` | 5 | 5 | 5 | 6 |
| `"😀"` (U+1F600) | `F0 9F 98 80` | 1 | 2 | 1 | 4 |
| `"a😀b"` | 6 bytes | 3 | 4 | 3 | 6 |

All four languages print the same bytes for each of these strings, so
`print_str` serves them all. (CPython must be told to write UTF-8 to a pipe
with `PYTHONIOENCODING=utf-8` when it is used as an oracle.) Python and Ruby
count code points, JavaScript counts UTF-16 code units, and Perl counts bytes.
Each count is a short loop over `str_index` that the compiler emits (see "What
a compiler writes itself").

Ordering is similar. For well-formed UTF-8, unsigned byte order *is* code-point
order (a property of the encoding), so `str_cmp` gives Python's, Ruby's and
Perl's `<` on strings. JavaScript compares UTF-16 units, which order U+E000–U+FFFF
above every supplementary character (`"￿" < "😀"` is `false` in JavaScript
and the code-point order says `true`). A JavaScript slice that compares
strings emits its own comparison helper. No backend learns that rule.

### Audit (main at 80f49073e5)

What each column does today, for the parts of the contract PR5 settles:

| Column | `str` value | Literals accepted | `str_index` / `str_slice` out of range | `i64` index narrowed? | Bytes 0x80–0xFF on output |
| --- | --- | --- | --- | --- | --- |
| native x86-64 / AArch64 | `[i64 len][bytes]` gc-core blob (`__twig_alloc_bytes`) | printable ASCII, `\t` `\n` `\r` (`twig-aot` `is_printable_ascii_str`) | runtime helpers `__twig_str_index` / `__twig_str_slice` call `abort()`: no flush, no kind; a folded literal index lowers to an always-failing `type_assert` | no | `fwrite`, transparent |
| LLVM | same layout; literals are `private` `{i64, [N x i8]}` constants | printable ASCII (`is_printable_ascii_str`) | literal path `@llvm.trap` (SIGILL, no flush); runtime path the C helpers' `abort()` | no | transparent |
| WASM | `[i32 len][bytes]` in linear memory, bump-allocated, never freed | ASCII (`validate.rs`) | bare `unreachable`, an untyped WASM trap | slice offsets are `i32.wrap`ped; to be audited | `env.__print_str`, transparent |
| JVM | `java.lang.String` | printable ASCII (`checked_jvm_string_literal`) | `StringIndexOutOfBoundsException` from `charAt` / `substring`: no flush, no kind | **yes**: `l2i`, so `str_index s, 4294967297` reads `s[1]` | `PrintStream.print(String)` encodes with the platform charset |
| CLR | `System.String` | printable ASCII (`il_text.rs`) | `IndexOutOfRangeException` / `ArgumentOutOfRangeException` | **yes**: narrowed to `int32` the same way | `Console.Write` encodes with the console encoding (UTF-8 on CI), so `putchar 0xFF` already writes `C3 BF` |
| BEAM | Erlang list of bytes (two heap words per byte; `length` and `lists:nth` are O(n)) | printable ASCII (`validate.rs`) | `str_slice`: `erlang:error(badarg)`; `str_index`: `function_clause` from `lists:nth` | no | `io:put_chars` under the harness's latin1 `standard_io`, transparent |
| VM | `Value::Str(String)`: must be valid UTF-8, cloned on every read | any UTF-8 | `VMError::Custom("… out of bounds …")` | no | transparent |
| JIT | every string op `Refused(INTERPRETER_TIER_ONLY)` | — | — | — | — |

Three more gaps sit outside the backends:

- `interpreter_ir::opcodes::has_side_effects` does not list `str_index` or
  `str_slice`, although both may trap. Dead-code elimination may delete an
  unused out-of-range read, and with it the trap.
- In `op_conformance`, every string case uses literals a backend can fold, and
  none of them traps. Output is compared through `String::from_utf8_lossy` and
  `trim()`, so a stray `0xA9` and a stray `0xFF` both read as U+FFFD. A
  trailing newline disappears too.
- `lang_matrix`'s Twig row `(string-ref "ABC" 3)` is a data-less
  `Expect::Trap`. It passes on every column because every column fails
  *somehow*, which is the point the PR2 matrix port left open.

The vm-core slice is worth a closer look. `str_slice "é", 1, 2` is the byte
`A9`, a valid IIR string. vm-core refuses it with "range does not preserve
UTF-8 boundaries", because a Rust `String` cannot hold it. The reference
interpreter disagrees with the byte contract it documents.

### The op family

Nine operations. Eight exist; PR5 re-specifies them so the definition is the
same everywhere. One is new.

| Op | Operands → result | Semantics | Traps | Why it is a primitive |
| --- | --- | --- | --- | --- |
| `str_const` | literal → `str` | the UTF-8 bytes of `Operand::Str` | — (a literal over the ceiling is a compile-time refusal) | Every backend stores constant data its own way (rodata, data segment, constant pool, literal table). |
| `str_len s` | `str` → `i64` | the byte count | — | O(1) on every representation. No other op can compute it. |
| `str_index s, i` | `str, i64` → `i64` | byte `i`, zero-extended (0–255) | `Trap.Bounds` unless `0 ≤ i < len` | The only way to read a byte. A frontend's character rules are loops over it. |
| `str_slice s, a, b` | `str, i64, i64` → `str` | a fresh string of bytes `[a, b)` | `Trap.Bounds` unless `0 ≤ a ≤ b ≤ len` | Produces a string, so it needs allocation, which no other op exposes. O(1) on BEAM (sub-binary), O(b − a) elsewhere. |
| `str_concat a, b` | `str, str` → `str` | a fresh string: the bytes of `a`, then those of `b` | `Trap.Overflow` if `len a + len b` exceeds the ceiling | Allocation again. |
| `str_eq a, b` | `str, str` → `i64` | `1` if the byte sequences are identical, else `0` | — | One definition (`memcmp == 0`). Every backend has an O(n) native routine. As a `str_index` loop it would be n bounds-checked reads. |
| `str_cmp a, b` | `str, str` → `i64` | `-1` / `0` / `1`: unsigned lexicographic byte order, a proper prefix first | — | One definition (`memcmp`, then lengths). Unsigned order is code-point order for UTF-8. |
| `print_str s` | `str` → — | write the bytes, unchanged, to the ordered output stream | — | The byte sink, sibling of `putchar`. |
| `i64_to_str n` | `i64` → `str` | **new (PR5c).** The decimal form: `-` for a negative value, then digits with no leading zero, no `+`, no grouping, ASCII only. `0` is `"0"`; `i64::MIN` is `"-9223372036854775808"` (20 bytes) | — | One definition that every language uses for its integers (Python `str`, Ruby `to_s`, Perl stringification, JavaScript for safe integers). Every host has it natively (`snprintf`, `Long.toString`, `integer_to_binary`). Compiler code would need a byte-append op the family does not have. |

`i64_to_str` was planned for PR6b. It moves to PR5 because it is the one
number-to-string conversion with a universal definition, and every first string
subset needs it. Float-to-string stays a compiler helper (PR7): the layout
helpers PR7c built print digits with `putchar`, and their string-producing
twins build the same layout with `i64_to_str`, `str_slice` and `str_concat`
(below). PR6b keeps only `f64_div_floor` and `f64_mod_floor`.

The names stay. `str` is not a dispatch prefix (no native or JIT arm matches
`str_`), the names are type-first, and renaming them to `bytes_*` would touch
BASIC, ALGOL, COBOL, Twig and seven backends for no change in meaning. The
vocabulary table's `str` *means* a byte string.

**Not in the family, and why.** Each is `Later`. It enters the registry, with
a declaration from every backend, when the first frontend slice needs it:

| Candidate | Definition it would have | Why not now |
| --- | --- | --- |
| `str_from_byte b` | a one-byte string; `Trap.Bounds` unless `0 ≤ b ≤ 255` | No first subset builds a string byte by byte. Every escape is decoded at compile time, and digits come from `i64_to_str`. It is the first candidate for a frontend that needs `chr` / `String.fromCharCode` / `Integer#chr`. |
| a byte-append builder (`str_builder_new`, `_push_byte`, `_push_str`, `_finish`) | a mutable, growable byte buffer that is never shared until finished | It is the only mutable value the family would have, which means new aliasing rules for every backend. Concatenation serves straight-line subsets. It belongs with the first frontend whose loops build strings (`+=` in a loop, `"".join`, Ruby `<<`), where `str_concat` would be quadratic. |
| `str_to_i64` | parse a decimal integer | Each language's parse is a rule (Perl `"3abc"` is 3 with a warning, Python `int("3abc")` raises, JavaScript `Number("3abc")` is NaN). The neutral primitive underneath is not settled. |
| code points, UTF-16 units, case mapping, search, hashing | — | Language rules or library code: compiler-emitted helpers over `str_index`. |

### What a compiler writes itself

The helpers below are compiler-emitted module functions, under the PR7 rules:
not shared, standing in for no op, built from registry ops only, and named in
the compiler's reserved namespace. They use `cmp_*` and `add` rather than
bitwise masks, because `and`/`or`/`shr` are unregistered and the generic JIT
lowers none of them. For a byte `b`, "`b` continues a UTF-8 sequence" is
`128 ≤ b < 192`, with no `b & 0xC0`.

```text
fn count_code_points(s):          # Python len, Ruby length
    n = str_len s; i = 0; c = 0
    while i < n:
        b = str_index s, i
        if not (b >= 128 and b < 192): c = c + 1     # a byte that starts a character
        i = i + 1
    return c

fn count_utf16_units(s):          # JavaScript .length
    … as above, and one more for each b >= 240       # a 4-byte sequence is a surrogate pair

fn write_line(s):                 # Ruby puts: newline only if s does not end in one
    print_str s
    n = str_len s
    if n == 0 or str_index(s, n - 1) != 10: putchar 10
```

Every index the helpers pass is in range by construction, so they never trap.
A frontend that slices by character uses the same walk to turn a character
offset into a byte offset.

Number-to-string for each language's numbers:

| Language | Integer | Float |
| --- | --- | --- |
| Perl (`.`, stringification) | `i64_to_str` | — (no floats in 4d) |
| Ruby (`#{n}`, `to_s`) | `i64_to_str` | — (no floats in `rb-int-puts`; `Float#to_s` is a later helper, as PR7 planned) |
| Python (`str(n)`, f-string fields) | `i64_to_str` | `__py_float_to_str(x) -> str`: PR7c-py's `repr` layout, built as a string |
| JavaScript (`"a" + n`) | — (every Number is a float) | `__js_number_to_string(x) -> str`: PR7c-js's layout, built as a string |

The string-building layout is the printing layout with each `putchar` run
replaced by a piece of string. `D`'s digits come from `i64_to_str D`. A
decimal point goes in with two `str_slice`s and a `str_concat` of `"."`. A run
of `k` zeros is `str_slice` of a zeros literal, which is bounded: JavaScript's
fixed notation needs at most 20, and Python's at most 15. `"e"`, the sign and
the exponent are `str_concat` of literals and `i64_to_str`. Each compiler then
prints a number as `print_str` of that string. One layout then serves both
printing and concatenation, and the PR6a 90-value table checks both through the
existing `lang_matrix` rows.

### Bounds, traps and the ceiling

**Bounds are checked on the full `i64` before any narrowing.** The predicate is
`0 ≤ i < len` for `str_index` and `0 ≤ a ≤ b ≤ len` for `str_slice`, evaluated
on 64-bit values. A backend whose string API takes `int` (JVM, CLR) or whose
offsets are `i32` (WASM) narrows only after the check has passed, when the
value is known to fit. One unsigned compare `i <u len` (`i64.ge_u`, `cmp`/`jae`)
covers both `i < 0` and `i ≥ len`, as the WASM path already does. BEAM tests
`is_integer` before the range compares, because Erlang orders `1.5` between
`1` and `2` (lesson *BEAM array indexes need an integer guard before numeric
bounds checks*).

**Every failure is a registered trap, raised the PR1b way.** Each column
already has a sequence that flushes output and reports a kind (see "Trap
semantics"). PR5a routes every string failure through it:

| Column | Today | PR5a |
| --- | --- | --- |
| native | `abort()` in `__twig_str_index` / `__twig_str_slice` / `__twig_str_concat` | `__twig_trap(1)` (`Trap.Bounds`) or `__twig_trap(5)` (`Trap.Overflow`); `__twig_trap` already flushes `stdout` |
| LLVM | `@llvm.trap` (literal path), the runtime's `abort()` | `call @__iir_trap(@__iir_trap_msg.1, …); unreachable`; the runtime path inherits the native fix |
| WASM | `unreachable` | `i32.const 1; call $env.__trap; unreachable` |
| JVM | `StringIndexOutOfBoundsException` | `lcmp` guards, then the shared sequence: flush `System.out`, `throw new RuntimeException("Trap.Bounds")` |
| CLR | `IndexOutOfRangeException` / `ArgumentOutOfRangeException` | `int64` guards, then flush `Console.Out` and `throw new System.Exception("Trap.Bounds")` |
| BEAM | `badarg` / `function_clause` | `erlang:error('Trap.Bounds')` |
| VM | `VMError::Custom` | `VMError::Trap { kind: "Trap.Bounds" }` |
| JIT | (refused) | error slot `trap: Trap.Bounds`, drained by `JITCore` (PR5d) |

`__twig_str_len`, `__twig_str_eq` and `__twig_str_cmp` keep treating a null or
negative-length handle as the empty string. Validated IR cannot produce one,
so this guards against compiler bugs and is not part of the contract (an open
question below).

**The ceiling.** A string is at most `STR_MAX_BYTES` = 2³⁰ − 64 =
1 073 741 760 bytes. That is the largest round value below the tightest host
limit: a .NET `System.String` holds at most `0x3FFFFFDF` (1 073 741 791)
UTF-16 units. It also stays far from the JVM's array limit (just under 2³¹),
WASM's `i32` length header and 4 GiB memory, and `i64` overflow in any length
sum. A module may lower it: `IIRModule.str_max_bytes: Option<u32>`, where
`None` means `STR_MAX_BYTES` and a larger value is malformed IR. A frontend
sets it from its `FrontendBudgets` (LANG84 C5), and `op_conformance` sets it to
16 so that it can test the trap without allocating a gigabyte on nine columns.
(A field on the shared struct means updating every struct literal; the lesson
*a PR that adds a field to a shared struct literal breaks…* applies, so it
lands with a constructor default.)

`str_concat` is the only op that can exceed it. `str_slice` never grows a
string, `i64_to_str` writes at most 20 bytes, and a `str_const` over the
ceiling is refused when the module is validated. The check comes before the
allocation (`len a > max − len b`, which cannot overflow) and raises
`Trap.Overflow`: the result's length does not fit the type's range, the same
condition the PR4 family names. Running out of host memory below the ceiling
(the JVM's `OutOfMemoryError`, `memory.grow` returning −1, a failed
`__gc_alloc_kind`) is outside the contract, like stack exhaustion. It must
still fail closed, with a non-zero exit and never an overlapping or
half-written block, but it is not a registered kind.

**Analyses.** `str_index`, `str_slice` and `str_concat` join
`has_side_effects` and become impure for `CIRInstr::is_pure`, as the floor ops
did in PR1b, so dead-code elimination keeps an unused trapping read. The
registry entry for `str_concat` gains `may_trap: [Trap.Overflow]`. Constant
folding stays an optimisation and may not change behaviour: a fold whose
operands are out of range must compile to the trap sequence, never to a
compile-time error and never to a value.

### Representation on each backend

| Column | `str` value | `str_const` | `str_len` / `str_index` | `str_concat` / `str_slice` | `str_eq` / `str_cmp` | `print_str` | `i64_to_str` |
| --- | --- | --- | --- | --- | --- | --- | --- |
| native x86-64 / AArch64 | pointer to a `[i64 len][bytes]` gc-core block (kind: no interior references) | built by `alloc_bytes` + `store_byte` (`lower_string_literals_for_aot`); any byte | header load / guarded byte load, or the runtime helpers | `__twig_str_concat` / `__twig_str_slice` (fresh block, `memcpy`) | `__twig_str_eq` / `__twig_str_cmp` | `__twig_print_string` (`fwrite`) | new `__twig_i64_to_str` |
| LLVM | the same handle as `i64` | `private` `{i64, [N x i8]}` constant, bytes as `c"\XX"` escapes | inline header load and guarded byte load | the runtime helpers (links `twig_runtime.c` + `libgc_core_capi.a`) | runtime helpers; literal fast path folds | `__print_str` | declares the runtime's `__twig_i64_to_str` and defines no symbol of that name (the PR7b interposition lesson) |
| WASM | `i32` offset of `[i32 len][bytes]` in linear memory | data segment, bytes verbatim | `i32.load` header, `i32.load8_u` | bump-allocate + `memory.copy` | in-module `$__str_eq` / `$__str_cmp` | `env.__print_str(ptr, len)` | in-module `$__iir_i64_to_str` (digits of the unsigned magnitude, so `MIN` needs no case) |
| JVM | `java.lang.String` with **one char per byte** (every char 0–255) | `ldc` of the bytes widened to chars; a literal whose modified UTF-8 exceeds the 65 535-byte constant limit is split into chunks and concatenated | `length()`; guarded `charAt` | guarded `concat` / `substring` | `equals`; `compareTo` + `Integer.signum` (char order 0–255 is unsigned byte order) | synthetic `__iir_print_str`: `getBytes("ISO-8859-1")`, then `System.out.write([BII)V`, the same `PrintStream` as `print(J)` | `Long.toString(J)` (ASCII) |
| CLR | `System.String`, one char per byte | `ldstr bytearray (…)` (UTF-16LE of each byte), so NUL and 0x80–0xFF need no escape | `get_Length`; guarded `get_Chars` | guarded `String.Concat` / `Substring` | `String.Equals`; `CompareOrdinal` + `Math.Sign` | synthetic `__iir_write_bytes`: `Console.Out.Flush()`, then copy the chars into a `uint8[]` and write them to a cached `Console.OpenStandardOutput()` stream. `putchar` goes through it too | `Int64.ToString(CultureInfo.InvariantCulture)`; the culture matters, because .NET 5+ under ICU writes U+2212 `−` for some cultures (`sv-SE`) |
| BEAM | a **binary** (PR5e; a byte list until then) | literal-table `BINARY_EXT` | `byte_size/1`; `is_integer` + range guard, then `binary:at/2` | `iolist_to_binary([A \| B])`; `binary_part/3` (O(1) sub-binary) | `is_eq_exact`; `erlang:'<'/2` (binaries order bytewise, a prefix first) | `io:put_chars/1` on the latin1 `standard_io` | `integer_to_binary/1` |
| VM | `Value::Str(Rc<[u8]>)` (was `String`) | the literal's bytes | `len()`, index | new `Rc` | slice equality / `Ord` on `[u8]` | the `print_str` builtin, same stdout handle | `n.to_string()` |
| JIT | a second register file of `Rc<[u8]>` (PR5d) | `STR_CONST` from a per-function pool | `STR_LEN`, `STR_INDEX` | `STR_CONCAT`, `STR_SLICE` | `STR_EQ`, `STR_CMP` | `PRINT_STR` to the embedder's sink | `I64_TO_STR` |

**JVM and CLR: why one char per byte, not `byte[]`.** Both hosts' string APIs
compute the byte semantics exactly when every char is below 256. `length` is
the byte count, `charAt` the byte, `substring` and `concat` the byte
operations, and ordinal comparison of chars 0–255 is unsigned byte order. So
PR5 changes only what enters a string (literals, `input_str`, which must read
ISO-8859-1) and what leaves one (`print_str`, `putchar`), and keeps every other
lowering. `byte[]` was the alternative. It would rewrite every string lowering,
BASIC's `String[]` arrays and `readLine` on both backends, and on the JVM it
would need helpers for comparison and slicing that version-49 class files
cannot get from `java.util.Arrays`. The cost of the invariant is memory on the
CLR (two bytes per byte). JDK 9+ compact strings already store a Latin-1
`String` in one byte per char.

**JIT: a second register file.** `GenericCirJit`'s registers hold `i64`, and
floats ride there as bit patterns (PR6c). An owned string cannot: a handle in
an integer register would need an arena that only grows while a compiled loop
concatenates. So the JIT gets a parallel file, `str_regs: Vec<Rc<[u8]>>`,
indexed by the same register number. A `str` register is the destination of
`str_const`, `str_concat`, `str_slice` or `i64_to_str`, or a `str` parameter.
Overwriting one drops the old `Rc`, so a compiled loop holds only its live
strings. The class rules are PR6c's: a register written as `str` and read as
anything else refuses the function, and so does the reverse. `PARAM_STR` takes
a `Value::Str` argument and fails the call closed on any other value.
`RET_STR` returns one. Traps go through the error slot like every other JIT
trap. Opcode bytes are chosen in PR5d from the free range.

**GC on the tagged-word columns.** A native or LLVM string block is a gc-core
allocation of a kind with no interior references, so the collector never scans
its bytes and may move it. A literal on LLVM is static data, not a block. Every
collector root is checked against the live-block table, so a literal handle in
a root is ignored. PR5a pins two rooting facts with a stress case (build and
drop 10 000 strings while keeping three, with a low collection threshold, then
print the three and `gc_collection_count`):

- *Native.* A `str` register must be named as a reference in the stack map at
  every safepoint. `x86_64-backend`'s `is_gc_root_ty` treats every type other
  than the machine scalars as a possible reference. PR5a checks that `str`
  still arrives with that type after `aot-core`'s specialiser, and does not
  arrive as `i64`.
- *LLVM.* LLVM frames have no stack maps. `__gc_alloc_kind` collects with a
  conservative scan of the stack and the callee-saved registers, which pins
  whatever it finds. So the lowering must keep the block's **base** handle live
  across every call that may allocate, and never only the interior `base + 8`
  pointer, unless the conservative scan is shown to honour interior pointers.

**Dynamic values (LANG85).** PR5 strings are `Raw(str)` everywhere. A string
that reaches a `Dyn` position is still a compile-time refusal
(`ReprError::NoDynamicForm`, LANG85 §2.5). None of the four first subsets
needs a dynamic string: each compiler types every binding statically (a
binding is an integer, a float or a string, and rebinding it to another type
is refused). For LANG85 §11.2 question 2 this spec proposes **tag `100`** for a
string handle: `block | 4`, which is safe because blocks are 16-aligned. A tag
test is then enough for `pair?` and the GC, where tag `111` plus a header kind
check would need a heap read (the PR7f-1 note on `__gc_kind_of`). `dyn_tag`
would answer 4, and a language's equality would compare two strings with
`str_eq` after the tag test, in compiler-emitted code. That work is #18428's,
after PR5. It is **deferred**, not part of PR5a–PR5e.

### Conformance cases

`op_conformance` gains `Expect::StdoutBytes(&'static [u8])`, compared exactly,
with no lossy decode and no trim, for every case below that writes a byte
outside printable ASCII. Every op case runs in two forms. In the *literal*
form the backend may fold it. In the *opaque* form each string reaches the op
as a parameter of a call-free function `f`, so it cannot be folded and the JIT
compiles `f`. The case table:

| Case | Expect |
| --- | --- |
| UTF-8 literal `"h\u{e9}llo \u{20ac}\u{1d11e}"`: `str_len` (14), `str_index` at 0, 1 (`0xC3`), 2 (`0xA9`) and 13 | `Stdout` |
| `str_slice "é", 1, 2`, then `print_str`: the lone byte `A9` | `StdoutBytes(b"\xA9")` |
| bytes `00`, `0A`, `0D`, `7F`, and `80`–`FF` (built by slicing UTF-8 literals) through `print_str`; `putchar 0xFF` | `StdoutBytes` |
| edges: `str_index` at 0 and `len − 1`; slices `[0,0)`, `[len,len)` and `[0,len)`; concat with `""`; `str_len ""` | `Stdout` |
| `str_eq` of equal bytes in different objects (one literal, one concatenated); `str_cmp` on `"ab"`/`"abc"`, `"\x7f"`/`"é"` (`-1`: unsigned) and equal strings | `Stdout` |
| `str_index` at `-1`, `len`, `i64::MAX`, `i64::MIN`, `2³² + 1` (the narrowing hole), each after a print | `StdoutThenTrap(…, "Trap.Bounds")` |
| `str_slice` with `a < 0`, `b < a`, `b > len`, `a = 2³²`, `b = 2³² + len` | `StdoutThenTrap(…, "Trap.Bounds")` |
| an unused out-of-range `str_index` (dead-code elimination must keep it) | `StdoutThenTrap` |
| ceiling 16: concat to exactly 16 bytes, then to 17 | `StdoutThenTrap(…, "Trap.Overflow")` |
| aliasing: `s = str_concat s, s`; `s = str_slice s, i, j` with `i`/`j` derived from `s` | `Stdout` |
| ordered stream: `print_str`, `write_i64`, `putchar` and `print_i64` interleaved, without a flush between them | `Stdout` |
| `i64_to_str` of `0`, `±1`, `9`, `10`, `-10`, `123456789`, `±10¹⁸`, `i64::MAX`, `i64::MIN`, each printed and its `str_len` written | `Stdout` |
| GC stress (native, LLVM): see "GC on the tagged-word columns" | `Stdout` |

Gates, one per PR: `pr5a_string_failures_are_registered_traps_on_every_column`,
`pr5b_strings_are_bytes_on_every_column`,
`pr5c_i64_to_str_is_lowered_on_every_backend`,
`pr5d_the_jit_compiles_strings` and `pr5e_beam_strings_are_binaries`. Each
gate pins the support matrix and runs its cases on every executable column
whose toolchain is present. Locally that means native x86-64, LLVM, WASM, JVM,
VM and JIT. CLR, BEAM and AArch64 are structural locally (pinned IL, BEAM
instruction streams, AArch64 words against `aarch64-encoder`) and execute in
CI, as in every earlier slice. The CLR changes carry the IL stack-depth model
check, because CoreCLR rejects IL that `ilasm` accepts.

### `lang_matrix` rows

- **Existing rows stay byte-identical.** No BASIC, ALGOL, COBOL or Twig row's
  output changes. Their programs print ASCII, and their bounds rows move from
  "fails somehow" to the registered kind. PR5a ports the Twig
  `(string-ref "ABC" 3)` row to `StdoutThenTrap("", "Trap.Bounds")`, and any
  COBOL reference-modification or BASIC substring row whose failure is a
  `str_*` bounds failure does the same.
- **New rows come with the frontend slices**, one per corpus case on each
  IIR-identity class representative, as for `rb-int-puts`, `py-int-print` and
  `es-number-log`. Each row lists all nine columns. A non-ASCII row compares
  bytes.

| Subset (LANG84) | Example rows (source → stdout) |
| --- | --- |
| `pl-str-print` (Perl 4d) | `print "Hello, world\n";` → `Hello, world⏎`; `print "a" . "b" . "\n";`; `my $s = "ab"; print $s . $s, "\n";`; `print length("héllo"), "\n";` → `6`; `print 1 . 2, "\n";` → `12`; `print length(123), "\n";` → `3` |
| `py-str-print` (Python 7d) | `print("hi")`; `print("a" + "b")`; `print(len("héllo"))` → `5`; `print(len("😀"))` → `1`; `print("😀")` → `F0 9F 98 80 0A`; `print(str(-42) + "!")`; f-strings (7d-2): `print(f"n={1 + 2}")` → `n=3`, `print(f"x={0.1 + 0.2}")` → `x=0.30000000000000004` |
| `es-string-log` (JavaScript 6f) | `console.log("hi")`; `console.log("a" + "b")`; `console.log("héllo".length)` → `5`; `console.log("😀".length)` → `2`; `console.log("n=" + 1.5)` → `n=1.5`; `console.log("a" + 1 + 2)` → `a12`; `console.log(1 + 2 + "a")` → `3a`; `console.log("x", 1)` → `x 1` |
| `rb-str-puts` (Ruby) | `puts "hi"`; `puts "a" + "b"`; `puts "line\n"` (one newline); `puts ""` → `⏎`; `puts "héllo".length` → `5`; `puts "n=#{1 + 2}"` → `n=3` |

### PR sequence

Each PR keeps all nine columns green. A column that cannot yet run an op
declares it `Refused`, and the gates count that as a compile-time refusal,
never as a pass at run time. None removes anything a frontend still emits.

1. **PR5a — fail closed.** No new op.
   - `str_index` / `str_slice` / `str_concat` join `has_side_effects` and
     `is_pure`'s impure set; `str_concat` gains `may_trap: [Trap.Overflow]`.
   - `STR_MAX_BYTES` and `IIRModule.str_max_bytes`, checked by module
     validation.
   - Every column: `Trap.Bounds` / `Trap.Overflow` through its LANG83
     sequence, with `i64` guards before narrowing on the JVM, CLR and WASM. The
     native runtime calls `__twig_trap` instead of `abort()`.
   - `Expect::StdoutBytes`; the opaque form of every existing string case; the
     trap, ceiling, DCE, aliasing and GC-stress cases; the Twig row's
     `StdoutThenTrap` port. The JIT stays `Refused`.
   - Touches `interpreter-ir`, so the local Miri script runs (CLAUDE.md).
2. **PR5b — bytes, not text.**
   - Each backend's printable-ASCII literal validator is replaced by a
     byte-exact encoding: native `store_byte`, LLVM `c"\XX"`, WASM data bytes,
     JVM widened chars (chunked past the constant-pool limit), CLR
     `ldstr bytearray`, BEAM bytes.
   - vm-core's `Value::Str` holds `Rc<[u8]>` (`as_str()` stays for UTF-8
     callers). Its `str_slice` drops the UTF-8 check.
   - JVM and CLR adopt one char per byte: `__iir_print_str` /
     `__iir_write_bytes`, `input_str` read as ISO-8859-1. The CLR `putchar`
     path is fixed for bytes ≥ 0x80 too.
   - `Operand::Bytes` (owner decision, Q4): a raw-byte literal operand
     beside `Operand::Str`, accepted by `str_const` and lowered byte-exactly
     on every backend. It lives in `interpreter-ir`, so this PR runs the
     twig-vm Miri script.
   - The UTF-8 literal, raw-byte literal, lone-byte and byte-table cases.
3. **PR5c — `i64_to_str`.** Registered (`introduced_by: "LANG83 PR5c"`,
   family `String`, `i64 → str`, no trap) and lowered on eight columns. The JIT
   declares it `Refused(INTERPRETER_TIER_ONLY)` like the other string ops, and
   BEAM uses `integer_to_list/1` until PR5e. Runs the `i64_to_str` table. Adds
   it to the JVM wide-model evidence (an `i64` operand). Miri applies.
4. **PR5d — the JIT compiles strings.** The `str` register file, the bytecodes
   above, `PARAM_STR` / `RET_STR`, and nine `Lowered` rows in place of the
   `INTERPRETER_TIER_ONLY` refusals. The JIT runner checks that the opaque
   form's call-free `f` really ran compiled (`exec_count`), as PR7e's runner
   does for the layout helpers.
5. **PR5e — BEAM binaries.** `str` becomes a binary, literals go into the
   literal table, and `byte_size` / `binary:at` / `binary_part` make the
   frontends' O(n) character loops O(n), not O(n²). Every BEAM producer of
   `str` (`str_const`, `str_concat`, `str_slice`, `i64_to_str`, `input_str`,
   `array<str>` elements) changes together. It may land any time after PR5a,
   and before a frontend claims B on a corpus with long strings.

**Frontend slices it unblocks.** Each one is a LANG84 slice: a new subset in
`subsets.csv`, a corpus with `.expect` files checked against the host
interpreter, I and B claims, and `lang_matrix` rows. Each needs PR5a–PR5c. The
JIT cell is a declared compile-time refusal until PR5d.

| Slice | Subset and constructs | IIR | Grammar prerequisite | Number-to-string |
| --- | --- | --- | --- | --- |
| **Perl 4d** `pl-str-print` (first) | `'…'` and `"…"` without interpolation (an unescaped `$` or `@` in `"…"` is refused); escapes `\n \t \\ \" \$ \@` and `\x{…}` up to `7F`; `.`; `print LIST`; `length EXPR`; scalars holding strings. Refused: `use utf8`, numeric use of a string (`"3" + 4`), `x`, `q//`/`qq//` | `str_const`, `str_concat`, `print_str`, `str_len`, `i64_to_str` | the 5.38.0 / 5.38.2 pairs gain `STRING_SQ` / `STRING_DQ` tokens | **yes**: `.` with an integer operand, `length` of an integer; `i64_to_str` only |
| **Python 7d** `py-str-print` | 7d-1: `'…'`, `"…"` and their escapes (lone surrogates and `\N{…}` refused); `+` on two strings; `len`; `str(int)`; single-argument `print`. 7d-2: f-strings with `{expr}` fields and no format spec | 7d-1: the ops above plus the code-point count helper; 7d-2: `__py_float_to_str` | 7d-1: the pairs gain `STRING`; 7d-2: `FSTRING_START` / `_MIDDLE` / `_END` (E2 for nested braces), in the pairs whose language has f-strings (3.6+), refused by CST shape elsewhere. C1.4 forbids splitting one `STRING` token into fields | 7d-1: `i64_to_str`. 7d-2: `i64_to_str` and the float helper built as a string (PR7c-py's layout) |
| **JavaScript 6f** `es-string-log` | `'…'` / `"…"` with `\n \t \\ \' \" \xHH \uHHHH \u{…}` (a surrogate pair joins into one code point; a lone surrogate is refused); `+` with at least one string operand, typed statically and left-associative; `.length`; `console.log` of strings and numbers (space-separated). A `%` in a first-argument string when there are two or more arguments is refused, because `util.format` would substitute it | the ops above, the UTF-16 count helper, `__js_number_to_string` | `STRING` is already lexed (today's `Shape::Other` refusal is lifted); no new token | **yes**: every Number is a float, so `"n=" + 1.5` needs the float helper built as a string (PR7c-js's layout) |
| **Ruby `rb-str-puts`** (last) | `'…'` and `"…"` (R1a), then `#{…}` (R2); `+` on strings; `.length`; `puts` with the trailing-newline rule. Refused: `<<`, bang methods and other mutation; `+` of a string and an Integer (a run-time `TypeError` in Ruby, outside the subset) | the ops above, the code-point count helper, `write_line` | **blocked on the lexer**: R1a is parked until R4 and R6 (LANG84 "R1 is split"), and interpolation is R2 (E2, E4). Non-UTF-8 `coding:` comments must be refused first | **yes**: `#{n}` on an Integer; `i64_to_str` only |

The order follows readiness. Perl's corpus needs only new tokens. Python 7d-1
and JavaScript 6f need tokens their pairs mostly have, plus one counting
helper each. Ruby waits for its lexer. Every compiler that emits a helper
reserves the helper's name in its own namespace and refuses a program that
defines or calls it, as Twig does since the PR7f-2 security review.

### What PR5a landed

PR5a ("fail closed") is complete on all nine columns. Locally it ran on WASM,
VM, LLVM, native x86-64 and JVM; CLR and BEAM are compiled and pinned
structurally, and CI executes them, as for every earlier slice. The JIT still
refuses every string op (`INTERPRETER_TIER_ONLY`) until PR5d.

| Column | Out-of-range `str_index` / `str_slice` | `str_concat` past the ceiling | Checked before narrowing |
| --- | --- | --- | --- |
| native x86-64 / AArch64 | runtime helpers call `__twig_trap(1)`; a folded read compiles to `trap "Trap.Bounds"` (was an argument-less `type_assert`, a bare `ud2`) | `__twig_str_concat(a, b, max)` calls `__twig_trap(5)` before allocating; a literal fold stops at the ceiling; a hand-written `call_builtin "str_concat", a, b` gets the module's ceiling appended (a caller's own third operand is replaced), and a direct `call` of any runtime symbol that is not a module function (`__twig_str_concat` with a forged `max`, `__twig_trap`, `__gc_*`, …) is refused before code generation (`AotError::RuntimeSymbolCall`); LLVM already refuses a call to a function the module does not define | — (64-bit throughout) |
| LLVM | folded read calls `@__iir_trap(@__iir_trap_msg.1, …)` (was `@llvm.trap`); the runtime path inherits the native helpers | `@__twig_str_concat` takes the ceiling as its third argument | — |
| WASM | `i32.const 1; call $env.__trap; unreachable` on the literal and the runtime path (was a bare `unreachable`) | `u64(la) + u64(lb) >u ceiling` → `env.__trap(5)`; a folded literal past it compiles to the same trap | `str_slice` already checked each `i64` offset before `i32.wrap_i64` (below) |
| JVM | `lcmp` guards on the `long` operands, then the shared flush-and-throw sequence | `long(la) + long(lb)` `lcmp` an `ldc2_w` ceiling | **yes**, now: the guards precede the `l2i` |
| CLR | `blt.un` (`str_index`) / two `bgt.un` (`str_slice`) on `int64`, then flush and throw | `int64` length sum `ble.un` the ceiling | **yes**, now: the guards precede the `conv.i4` |
| BEAM | `is_integer` then the range guards, `erlang:error('Trap.Bounds')` (was `function_clause` / `badarg`) | `length(A) + length(B)` against the ceiling, `'Trap.Overflow'` | — (integers are unbounded) |
| VM | `VMError::Trap { kind: "Trap.Bounds" }` | `VMError::Trap { kind: "Trap.Overflow" }`, from `DispatchCtx::str_max_bytes` | — |
| JIT | refused at compile time (unchanged) | refused | — |

**The ceiling**, in the form proposed (open question 1): `STR_MAX_BYTES` =
2³⁰ − 64 and `IIRModule.str_max_bytes: Option<u32>`. `IIRModule::new` sets
`None`, and `IIRModule::str_ceiling()` returns the effective value, clamped to
`STR_MAX_BYTES` so that a backend lowering an unvalidated module never exceeds
it. `IIRModule::validate` reports a ceiling above `STR_MAX_BYTES`
(`StrMaxBytes`) and a `str_const` longer than the ceiling (`StrTooLong`).
Every one of the workspace's `IIRModule { .. }` literals (151 in code, 22 in
doc examples) gained `str_max_bytes: None`. The field is not on the binary
wire format (`serialise`), like `release`: a deserialised module has the
registry ceiling.

**Analyses.** `str_index`, `str_slice` and `str_concat` are in
`has_side_effects` and impure for `CIRInstr::is_pure`, and `str_concat`'s
registry entry has `may_trap: [Trap.Overflow]`. `aot-core` runs `jit-core`'s
CIR dead-code elimination at opt levels 1 and 2, so the CIR predicate matters
for the native columns too.

**Conformance.** `op_conformance` has `Expect::StdoutBytes` and
`StdoutBytesThenTrap`, compared exactly (no lossy decode, no `trim()`), and the
runners carry raw stdout bytes. The gate
`pr5a_string_failures_are_registered_traps_on_every_column` pins the support
matrix and runs 34 cases, each on every executable column whose toolchain is
present and compiled for CLR and BEAM: every out-of-range edge of the table
above (−1, `len`, `i64::MAX`, `i64::MIN`, 2³² + 1 for `str_index`; `a < 0`,
`b < a`, `b > len`, `a = 2³²`, `b = 2³² + len` for `str_slice`) in a literal
and an opaque form, an unused out-of-range read in both forms, the ceiling-16
concat in both forms, aliasing (`s = s ++ s`, `s = str_slice s, 1, len − 1`)
in both forms, and the opaque form of the six E4 string cases. The cases
print no newline byte, so the exact comparison does not depend on a host's
text-mode newline translation.

**`lang_matrix`.** The Twig row `(string-ref "ABC" 3)` and the two COBOL
reference-modification rows whose failure is a `str_slice` bounds failure
(end past the item width; a zero start) are `StdoutThenTrap("", "Trap.Bounds")`
on all eight columns they declare. No BASIC row traps on a string bound. The
LLVM column now links `twig_runtime.c` whenever a module calls
`@__twig_str_concat`; its standalone substitute no longer defines that symbol.

**The two things to verify.**

1. *Is a native `str` slot still a GC reference after `aot-core`'s
   specialiser?* Partly, and the gap is fixed. A run-time string
   (`call_builtin str_concat … : str`, a `str` call result or parameter)
   reaches the backend typed `str`, so `is_gc_root_ty` names its slot. A
   *literal* did not: `lower_string_literals_for_aot` materialised it with
   `alloc_bytes buf : i64` and `mov dest = buf : i64`, two machine scalars,
   so no stack-map record named either slot, and an explicit
   `gc_collect_precise` / `gc_collect_compacting` could not see a live
   literal. The buffer is now typed `str`; `root_heap_word_copies` then roots
   its `mov` alias. The machine code is unchanged. The allocation-triggered
   collector scans conservatively and was never affected, and an end-to-end
   run could not show the bug: the precise walk scans the collector's own
   frames conservatively, and a stale copy of the handle there kept the block
   alive. The regression test is therefore the CIR-level check
   (`twig-aot`'s `a_literal_strings_handle_registers_are_gc_roots_after_specialisation`).
   #18785 (#18766), which landed on main while PR5a was in review, fixed the
   same gap from the other side: `root_heap_word_copies` now gives every GC
   allocation (`alloc_bytes`, `str_concat`, …) a root type. The two fixes
   agree, so the stack maps are the same either way; the merged tree pins
   that the raw CIR already roots both literal buffers and that rooting adds
   only the string variable.
2. *Does WASM `str_slice` narrow first?* No. For an `i64` offset slot the
   lowering already compared the full value with the length (`i64.gt_u`)
   before `i32.wrap_i64`, so `[2³², 2³² + 3)` was rejected, not read as
   `[0, 3)`. It only lacked the kind. `str_index` compares `i64.ge_u` on the
   full index. The 2³² cases above pin both.

**Divergences and what remains.**

- The native helpers still `abort()` on a null or negative-length handle
  (corruption, never validated IR) rather than naming a kind; open question 8
  is unchanged.
- The GC-stress case (10 000 strings with a low collection threshold, native
  and LLVM) is not in PR5a. Native is covered by the root-type test above and
  `twig-aot/tests/str_gc_roots.rs` (a literal kept across explicit precise and
  compacting collections). The LLVM fact (the base handle stays live across
  every allocating call under the conservative scan) is **not yet verified**;
  it moves to PR5b with the stress case.
- The "edges" and "ordered stream" rows of the case table are covered only by
  the opaque `str_index` at `len − 1` and `str_slice` `[len, len)` cases; the
  rest come with PR5b's byte cases.
- `twig-vm` is not a matrix column, but it runs the same E4 ops, so PR5a
  gives it the same contract: `RunError::Trap { kind }` (new), `Trap.Bounds`
  for an out-of-range `str_index` / `str_slice` (was an untyped `TypeError`),
  and `Trap.Overflow` past the module's ceiling. A twig-vm integer is a
  tagged word narrower than `i64`, so its tests use `±2⁴⁰` for the extremes.
- PR5a touches `interpreter-ir` and `twig-vm` (and, through the
  struct-literal update, `twig-ir-compiler`), so the local Miri script
  applies.

### PR5a follow-ups (#18800)

The PR5a security reviews found five gaps. None of them was a fail-open on a
path a frontend emits today, but each one weakened the string ceiling or the
trap contract. This section says how each one is closed. Where it changes
something "What PR5a landed" says, that text is left as it was and this
section takes precedence.

1. **Every column refuses an over-long literal before the program runs.**
   `IIRModule::validate()` checked the ceiling, but no backend called it, so a
   `str_const` longer than the module's `str_max_bytes` compiled everywhere.
   The two ceiling checks (`StrMaxBytes`, `StrTooLong`) now live in
   `IIRModule::str_ceiling_errors()`, and `validate()` includes them. Each
   column calls that method in the place where it already refuses a module:

   | Column | Where | Error |
   | --- | --- | --- |
   | WASM, JVM, CLR, BEAM, LLVM | `validate_for_wasm`, `validate_for_jvm`, `validate_iir_for_clr`, `validate_for_beam`, `validate_for_llvm`. The `lower_iir_to_*` entry points and the `iir-codegen-adapters` registry already run them | the backend's `ValidationFailed` / validation list |
   | native x86-64 / AArch64 | `twig-aot`'s `prepare_module_for_aot` (every module compile), and `compile_typed_module_to_arm64_bytes`, which skips that step | `AotError::Compile` |
   | VM | `vm-core`'s load-time check, beside the frame-register check, before any instruction runs | `VMError::InvalidModule { errors }` (new) |

   `twig-vm` (not a column, but it runs the same E4 ops) refuses the same
   modules when a run starts, with `RunError::InvalidModule { errors }`.
   The columns call only the ceiling checks, not the whole of `validate()`:
   its other checks (duplicate names, the entry point) are not every column's
   contract today, and widening them is a separate change. The JIT still
   refuses every string op.
2. **The ceiling survives linking and the wire format.** `iir-linker` gives
   the merged module the smallest `str_max_bytes` of its inputs. `None` means
   the registry ceiling, so it loses to any `Some`, and all-`None` inputs give
   `None`. A linked program therefore never runs under a looser ceiling than
   any of its modules was compiled for. `serialise` writes format **1.2** when
   `str_max_bytes` is `Some`: after the imports section comes tag `0x12` and
   the ceiling as a `u32`. A module whose ceiling is `None` is still written as
   1.1, byte for byte as before, so the LANG84 release-class digests
   (`release_classes.csv`) do not move. `deserialise` reads 1.0, 1.1 and 1.2.
   A 1.2 stream without the ceiling section is an error. This replaces "The
   field is not on the binary wire format" above.
3. **`dynval-runtime`'s string builtins name LANG83 kinds.**
   `lang-runtime-core`'s `RuntimeError` gains `Trap { kind }`, the twin of
   vm-core's `VMError::Trap` and twig-vm's `RunError::Trap`.
   - `string-ref` with an index that is negative or past the end, and
     `substring` with `start < 0`, `end < start` or either end past the
     string, return `Trap.Bounds`. They used to return `TypeError`. An operand
     of the wrong type is still a `TypeError`.
   - `string-append` checks `len a > ceiling − len b` before it allocates and
     returns `Trap.Overflow`. It used to have no ceiling. The context-free
     builtin uses the registry ceiling (`dynval_runtime::builtins::STR_MAX_BYTES`,
     equal to `interpreter_ir::STR_MAX_BYTES`), and `string_append_within`
     takes an explicit one.
   - `make-string n ch`, the other builtin that grows a string, returns
     `Trap.Overflow` when `n × len_utf8(ch)` exceeds the ceiling or overflows,
     checked before it allocates. A code point that is not a Unicode scalar
     value is a `TypeError`; it used to be truncated to 32 bits.
     `make_string_within` takes an explicit ceiling.
   - twig-vm, the VM that runs these builtins on IIR, passes the module's
     `str_ceiling()` to `string-append` and `make-string` on every path that calls a builtin:
     `call_builtin`, and a builtin closure called through `apply_closure`,
     `call_closure` or a higher-order list operation. It turns
     `RuntimeError::Trap { kind }` into `RunError::Trap { kind }`. So Twig's
     `(string-ref s 3)` raises `trap: Trap.Bounds` whether it compiles to
     `str_index` or to the builtin.
4. **No literal fold past the ceiling on LLVM and WASM.** On both columns a
   pre-pass works out every foldable string before the lowering runs. That
   pre-pass joined two literals without checking the ceiling, so a chain of
   `s = s ++ s` doubled at compile time with no bound. LLVM interned every
   joined value as a module constant, even one its lowering then refused to
   fold, and WASM added each one to its data segment. Both pre-passes now stop at the ceiling, as `twig-aot`'s
   fold does. A join longer than `str_ceiling()` is not folded, its
   destination is a run-time string, and the run-time concatenation raises
   `Trap.Overflow`: through `@__twig_str_concat`'s `max` on LLVM, and through
   the inline length check on WASM. WASM used to fold such a join and emit the
   trap at the fold site; that site is gone. So the WASM row of the table above
   now reads "a literal join past the ceiling is not folded; the run-time check
   raises it". The behaviour does not change: the same bytes are written before
   the same `Trap.Overflow`.

   The security review of this change found that the WASM fold table is keyed
   by variable name, and that a concat or slice that was *not* folded left
   any literal an earlier write had given its destination in the table. With
   `d = str_const "x"` hinted `"bool"` (which validation accepts), then
   `d = a ++ a` past the ceiling, `str_len d` folded to 1 and the trap never
   ran. Three changes close it. A variable written more than once is a
   run-time string whatever the write's type hint (the analysis used to count
   only `"str"`-hinted writes). A concat or slice that is not folded removes
   its destination from the table. And the lowering checks, in release builds
   too, that a folded concat's literal is exactly its operands' literals
   joined and within the ceiling; if not, it refuses to compile. The
   out-of-range literal `str_slice` of such a rewritten variable read the
   stale literal before PR5a's follow-ups too; it now raises `Trap.Bounds`.
   LLVM's validator refuses a `str_const` that is not hinted `"str"`, and its
   lowering tracks literals in program order. twig-aot registers no literal
   for a destination written twice. So the reproducer folds on neither, and
   tests pin both.
5. Comments that still described `__twig_str_concat` with two arguments now
   name the third, `max`.

The follow-ups touch `interpreter-ir`, `lang-runtime-core`, `dynval-runtime`
and `twig-vm`, so the per-PR Miri job (`lang-runtime-core`, `dynval-runtime`)
and the local twig-vm Miri script both apply.

### PR5b — bytes, not text: the design

PR5b makes every column hold, print and fold a string as bytes. This section
fixes the details the PR sequence above leaves open. Where it is more specific
than "Representation on each backend", it takes precedence.

**`Operand::Bytes(Vec<u8>)`.** A raw-byte literal operand beside
`Operand::Str` in `interpreter-ir` (owner decision Q4). It means exactly what a
`Str` literal means, with the bytes given directly instead of as the UTF-8 of
a Rust `String`:

| Literal | Bytes of the `str` value |
| --- | --- |
| `Operand::Str("é")` | `C3 A9` |
| `Operand::Bytes(vec![0xC3, 0xA9])` | `C3 A9`, the same string |
| `Operand::Bytes(vec![0xFF])` | `FF`, which no `Str` can carry |

- **Where it may appear.** Only as `str_const`'s literal. A name position
  (`global_load`, `call`, `trap`, …) still takes `Str`. A `Bytes` operand
  anywhere else is `BytesOperand`, reported by
  `IIRModule::bytes_operand_errors()`. Every column runs it before it
  compiles or runs a module, through `IIRModule::str_literal_errors()` (the
  ceiling checks plus this one), in each place that called
  `str_ceiling_errors()`; `validate()` includes it too. So do `aot-core`'s
  `AOTCore::compile` and `lang-aot`'s source pipelines, before
  `aot_specialise`.
- **In CIR.** CIR has no byte-string operand, and a `Str` literal travels as
  a `Var` naming its text, which is also how a name travels. A `Bytes`
  literal therefore lifts to one reserved name, `RAW_BYTES_LITERAL_NAME`
  (it holds a NUL). That name is **not** the literal's bytes, so no CIR
  consumer may use it as a literal or a name:
  - the JIT refuses to compile a function that carries a `Bytes` operand;
  - `riscv-backend`, the one CIR backend that lowers `str_const` itself
    (taking the `Var` text as the literal), refuses the reserved name;
  - the x86-64 and AArch64 columns never see a `str_const` in CIR, because
    `twig-aot` expands it to byte stores first.

  Raw-byte literals are therefore not supported on the RISC-V column. A
  `Str` literal whose text is exactly the reserved name is refused there
  too: a false refusal, never a miscompile.

  How this was found, in two security reviews: a first draft lifted a UTF-8
  `Bytes(b"record")` to `Var("record")`, so on the JIT
  `call_builtin [Bytes(b"record")]` called the builtin `record` while vm-core
  refused the module (L2). The fix lifted every `Bytes` to the reserved name.
  A re-review found that `riscv-backend` then emitted the name's text as the
  literal, the same text for every raw-byte literal (L2-a).
- **One accessor.** `Operand::as_lit_bytes()` returns the bytes of a `Str` or
  a `Bytes` literal. `as_str_lit()` keeps answering `Str` only, so a name can
  never be a byte literal. Every fold table keys on bytes, so `Str("é")` and
  `Bytes([C3, A9])` fold as the same literal.
- **Display.** `b"…"`, with printable ASCII as itself (`"` and `\` escaped)
  and every other byte as `\xNN`.
- **The ceiling.** `str_ceiling_errors` measures a `Bytes` literal like a
  `Str` one (`StrTooLong`), and the LLVM and WASM fold pre-passes stop at the
  ceiling for either.
- **The wire format, 1.3.** Operand kind byte `5` is a `Bytes` literal: a
  `u32` length and the raw bytes. The writer still picks the oldest version
  that can say what the module says, so no existing serialised module or
  digest moves:

  | Module | Version written | Trailing sections |
  | --- | --- | --- |
  | no `Bytes`, `str_max_bytes = None` | 1.1 | exports, imports |
  | no `Bytes`, `str_max_bytes = Some(n)` | 1.2 | exports, imports, ceiling |
  | any `Bytes`, `str_max_bytes = None` | 1.3 | exports, imports, ceiling section `0x12 00` |
  | any `Bytes`, `str_max_bytes = Some(n)` | 1.3 | exports, imports, ceiling section `0x12 01` + `u32 n` |

  In 1.3 the ceiling section is **mandatory** and is the last thing in the
  stream: tag `0x12`, a presence byte (`0` for `None`, `1` for `Some`), and
  the `u32` ceiling when present. So a 1.3 stream cut anywhere is an error, as
  a 1.2 one is. A presence byte other than 0 or 1, trailing bytes, and kind `5`
  in a 1.0, 1.1 or 1.2 stream (`unknown operand kind byte`) are errors too. The
  reader accepts 1.0 to 1.3.

  (The first PR5b draft made the section optional, "present iff bytes
  remain". The security review (L1) showed that a stream cut just before it
  then read back with no ceiling: a module compiled under a ceiling of 5 ran
  under the registry's. 1.3 was unreleased, so the format was changed.)

**vm-core.** `Value::Str` holds `Arc<[u8]>` (owner decision Q9: in place, no
parallel `Value::Bytes`). The plan above said `Rc<[u8]>`; `Rc` would make
`Value` neither `Send` nor `Sync`, and embedders record values from inside
builtins that must be both (`BuiltinRegistry::register`, the JIT's
`register_builtin`, the matrix harness's sinks), so it is `Arc`. `Value::str(bytes)` builds one from anything that is
`AsRef<[u8]>` (`&str`, `String`, `Vec<u8>`, `&[u8]`). `Value::as_bytes()` is
the byte view. `Value::as_str()` stays for UTF-8 callers and answers `None`
for a string that is not valid UTF-8, exactly as it does for a non-string.
`str_slice` drops its UTF-8 check: `str_slice "é", 1, 2` is the one-byte
string `A9`. The default `print_str` builtin writes the bytes unchanged.
Reading a string no longer copies its bytes (an `Arc` clone).

**Backends.** Each printable-ASCII validator goes; each literal is encoded
byte for byte:

| Column | Literal encoding | Output path for bytes 0x80–0xFF |
| --- | --- | --- |
| native x86-64 / AArch64 | `alloc_bytes` + one `store_byte` per byte (`lower_string_literals_for_aot`); its fold table holds bytes | `fwrite`, unchanged |
| LLVM | `{i64, [N x i8]}` constant written as `c"\XX…"` (already hex for every byte); fold tables hold bytes | `__print_str`, unchanged |
| WASM | data segment, bytes verbatim; runtime blocks keyed by bytes | `env.__print_str(ptr, len)`, unchanged |
| JVM | `ldc` of a `String` whose chars are the bytes (U+0000–U+00FF). The constant pool stores **modified UTF-8** (JVMS §4.4.7): NUL as `C0 80`, 0x80–0xFF as two bytes. A literal whose modified UTF-8 exceeds 65 535 bytes is split into chunks of at most 65 535 encoded bytes, each `ldc`'d and joined with `String.concat` | synthetic `private static void __iir_print_str(String)`: `getBytes("ISO-8859-1")`, then `System.out.write([BII)V`, the same `PrintStream` as `print(J)` and `BFRuntime.putchar` |
| CLR | `ldstr bytearray (b0 00 b1 00 …)`, the UTF-16LE of one char per byte, so NUL and 0x80–0xFF need no escape | synthetic `__iir_write_bytes(string)`: flush `Console.Out`, copy the chars into a `uint8[]`, write it to a cached `Console.OpenStandardOutput()` stream and flush that. `print_str` calls it, and so does `putchar` (`Char.ToString` of the masked byte), which wrote `Console.Write(char)` and so turned `0xFF` into `C3 BF` |
| BEAM | the byte list, any byte 0–255 | `io:put_chars/1` on the latin1 `standard_io`, unchanged |
| VM | `Value::Str` of the literal's bytes | the `print_str` builtin, bytes unchanged |
| JIT | (refused until PR5d) | — |

`input_str` keeps one char per byte on the hosts that hold strings as chars.
The JVM's host `BasicRuntime.readLine()` already appends each byte as one
`(char)` (ISO-8859-1), and the backend's comment now states that as the host
contract. The CLR reads through `Console.ReadLine`, which decodes with
`Console.InputEncoding` (UTF-8 on CI); a module that uses `input_str` sets
`Console.InputEncoding = Encoding.Latin1` in its launcher before the entry
runs, so each input byte becomes one char.

**Conformance.** PR5b's cases, each in a literal and an opaque form where an
op reads the string, gated by `pr5b_strings_are_bytes_on_every_column`:

| Case | Expect |
| --- | --- |
| the UTF-8 literal `"h\u{e9}llo \u{20ac}\u{1d11e}"`: `str_len` (14), `str_index` at 0, 1, 2 and 13, then `print_str` | `StdoutBytes` |
| the same bytes as an `Operand::Bytes` literal (equal to the `Str` one under `str_eq`) | `StdoutBytes` |
| a raw-byte literal `Bytes([0x00, 0x0A, 0x0D, 0x7F, 0x80, 0xA9, 0xFF])` through `print_str`, and its `str_len` | `StdoutBytes` |
| `str_slice "é", 1, 2`, then `print_str`: the lone byte `A9` | `StdoutBytes(b"\xA9")` |
| the byte table: every byte 0x80–0xFF, built by slicing UTF-8 literals, through `print_str`; `putchar 0xFF` | `StdoutBytes` |
| `str_cmp` of `"\x7f"` and `"é"` (`-1`: unsigned) | `StdoutBytes` |

**What PR5b does not decide: `dynval-runtime`'s characters.** The
`dynval-runtime` builtins `string-length`, `string-ref` and `substring` count
**code points** (`chars()`), while `str_len`, `str_index` and `str_slice`
count **bytes**. Twig lowers `(string-ref s i)` to `str_index` on the compiled
columns and to the builtin on `twig-vm`, so for a non-ASCII string the same
Twig program gives different answers on `twig-vm` and on every other column.
No Twig row has a non-ASCII string, so nothing observes it today. This spec
does not settle it, and PR5b leaves both as they are, because it is a
question about Twig's string model, not about the IIR: if a Twig string is a
byte string, the builtins should count bytes (and `make-string`'s
`n × len_utf8(ch)` stays the byte count); if it is a character string, Twig's
compiler should emit the code-point walk ("What a compiler writes itself")
instead of a bare `str_index`. It is open question 10.

### What PR5b landed

PR5b ("bytes, not text") is complete on the eight columns that lower strings;
the JIT still refuses them until PR5d. Locally the PR5b cases ran on WASM, VM,
LLVM, native x86-64 and JVM; CLR and BEAM are compiled and pinned structurally
(IL with a stack-depth model of the new writer, BEAM instruction streams), and
CI executes them.

| Part | What changed |
| --- | --- |
| `interpreter-ir` | `Operand::Bytes(Vec<u8>)`, `Operand::as_lit_bytes()`, `b"…"` display, `BytesOperand` in `validate()`, `StrTooLong` for a `Bytes` literal, wire format 1.3 (operand kind 5) as designed above |
| vm-core | `Value::Str(Arc<[u8]>)` with `Value::str` / `as_bytes` / `as_str`; `str_slice` without the UTF-8 check; `str_const` of either literal; byte-exact default `print_str`; `dyn_symbol` keyed on bytes |
| native (`twig-aot`) | every literal byte through `store_byte`; the fold table holds bytes |
| LLVM | any literal; literal table and fold facts keyed on bytes |
| WASM | any literal into the data segment; runtime blocks keyed on bytes |
| JVM | one char per byte; chunked constants; modified UTF-8 in the pool; `__iir_print_str`; a class past a class-file limit is `IIRJvmError::ClassFileLimit`. The limits are 65 535 pool entries, 65 535 bytes of method code, 65 535 local slots, a `__callClosure` arm within a 16-bit branch, and a 65 535-byte `CONSTANT_Utf8`. Two security reviews (I2) found panics on those paths: a ceiling-sized literal of bytes ≥ 0x80 overflowed the pool, and very many locals, a 7 000-parameter closure target or a 70 000-character name each panicked. `lower_iir_to_jvm` and `IIRJvmCodeGenerator::try_generate` return the error. `generate` still panics on a lowering error, as it documents, and `iir-codegen-adapters` uses `try_generate`. `serialize_jvm_class_file` panics only on a class this crate did not lower. |
| CLR | `ldstr bytearray` for a literal that is not printable ASCII; `__iir_write_bytes` behind `print_str` and `putchar`; Latin-1 `input_str` |
| BEAM | any literal byte as a list element |
| `lang-aot` | 14 `(PR5b)` cases and the gate `pr5b_strings_are_bytes_on_every_column`; byte-exact VM/JIT sinks and `input_str` line drain |

**Bugs found on the way, and fixed.**

- WASM keyed its promoted literal blocks by `String::from_utf8_lossy` of the
  bytes. Harmless while every literal was UTF-8; with byte literals the
  strings `A9` and `FF` (both U+FFFD) shared one block, and a branch returned
  the other branch's byte. Keyed by bytes now.
- LLVM: a literal `str_slice` that split a UTF-8 character was skipped by the
  literal pre-pass and then refused by the lowering ("does not preserve
  UTF-8"), so `"é"[1..2]` did not compile. It folds to `A9`.
- On Windows, an LLVM module that writes output must select CRT binary stdout
  before any output runs. The backend emits a module constructor that calls
  `_setmode(1, 0x8000)` (`_O_BINARY`), for both MSVC and GNU Windows targets.
  This covers `print_str`, `print_i64`, `write_i64` and bare `putchar`: byte
  `0A` stays `0A`, including when no string helper or native runtime is linked.
  Other targets and modules without output need no constructor. Conformance
  compares the captured bytes without newline normalization.
- `twig-vm`'s `str_slice` had the same UTF-8 check as vm-core; it is dropped
  too, so the two interpreters agree with the contract.

**Divergences from the plan, and why.**

- `Value::Str` is `Arc<[u8]>`, not `Rc<[u8]>` (see "PR5b — bytes, not text:
  the design"): `Value` must stay `Send + Sync`.
- The CLR keeps the quoted `ldstr "…"` for a printable-ASCII literal and uses
  `bytearray` only otherwise. Both denote the same chars; keeping the quoted
  form leaves every earlier IL text unchanged.
- The byte table (every byte 0x80–0xFF) is a raw-byte literal, not slices of
  UTF-8 literals as the case table planned: no UTF-8 string contains the bytes
  C0, C1 or F5–FF on their own, so slicing cannot build them. The lone-byte
  case still slices a UTF-8 literal.
- The `print_i64` newline is left out of the ordered-stream case: the JVM's
  `println` writes the platform line separator, which differs on Windows.

**What remains.**

- The LLVM GC-stress case and its base-handle fact, which PR5a moved here, are
  not in PR5b. Native rooting is unchanged and still covered by PR5a's tests.
- CLR and BEAM run the PR5b cases in CI only. The CLR's `Encoding.Latin1` and
  `Console.set_InputEncoding` are resolved against the reference assemblies by
  `ilasm` there.
- The CLR's binary `lower.rs` path (the clr-simulator column) still lowers only
  the literals it did; it refuses a `Bytes` operand in `const` and as a call
  argument.
- Open question 10 (`dynval-runtime`'s code-point builtins).
- PR5b touches `interpreter-ir`, vm-core and `twig-vm`, so the twig-vm Miri
  script applies.

### Owner decisions (2026-11-02)

The owner settled four of the open questions below:

- **Q2, the trap past the ceiling:** reuse `Trap.Overflow`. No new kind is added.
- **Q3, JVM and CLR:** keep the host `String`, one char per byte, as proposed.
- **Q4, byte literals:** add `Operand::Bytes` now. A literal can carry any byte
  sequence, so Perl's `"\xff"` and Python `bytes` literals are exact from the
  first slice. PR5b introduces the operand (in `interpreter-ir`, so the Miri
  script applies) and lowers it byte-exactly on every backend next to
  `Operand::Str`. A `str_const` takes either operand. Perl 4d therefore accepts
  `\x{80}`–`\x{ff}` without `use utf8`, rather than refusing them.
- **Q9, vm-core:** `Value::Str` becomes `Rc<[u8]>` in place. Every in-repo
  caller (the `lang_matrix` harness sinks and the `input_str` closures) is
  updated in the same PR; there is no parallel `Value::Bytes`.

Questions 1, 5, 6, 7 and 8 stay open and use the proposed answers unless the
owner says otherwise.

### Open questions

1. **The ceiling's form and value.** A module field `str_max_bytes` (proposed;
   it makes the trap testable and lets `FrontendBudgets` lower it), a fixed
   constant, or one setting per backend config? Is 2³⁰ − 64 the right maximum,
   given the CLR's 0x3FFFFFDF-char limit?
2. **The trap kind past the ceiling.** Reuse `Trap.Overflow` ("the result does
   not fit its type", proposed), or add `Trap.Limit`? A new kind would take the
   next free id, so it must be agreed with LANG85 §11.2's proposed `Trap.Type`.
3. **JVM and CLR representation.** One char per byte in the host `String`
   (proposed: small diff, all existing lowerings kept, twice the memory on the
   CLR), or `byte[]` / `uint8[]` (exact, but rewrites every string lowering and
   BASIC's arrays on both backends)?
4. **Byte literals.** `Operand::Str` is a Rust `String`, so a literal can carry
   only valid UTF-8. Perl's `"\xff"` (no `use utf8`) is the byte `FF`, and
   Python `bytes` literals will need any byte. Add `Operand::Bytes`, or keep
   UTF-8 literals and build other bytes with `str_from_byte` once it is
   registered? Until then, Perl 4d refuses `\x{80}` and above.
5. **The byte builder.** Register `str_builder_*` with the first frontend
   whose loops build strings (proposed), or earlier, so that the string-building
   float layouts are not concatenation chains?
6. **BEAM binaries.** Switch in PR5e (proposed), or keep byte lists, whose
   O(n) `str_index` makes every character-count helper quadratic?
7. **The string tag.** Adopt tag `100` for string handles as the answer to
   LANG85 §11.2 question 2, for #18428 to implement after PR5, or leave it
   open?
8. **Permissive native metadata helpers.** Should `__twig_str_len` / `_eq` /
   `_cmp` keep treating a null or corrupt handle as `""` (wrong but safe), or
   trap as `__twig_str_index` does? Validated IR never produces one.
9. **The vm-core API.** `Value::Str(Rc<[u8]>)` changes a public variant that
   embedders match on (the `lang_matrix` harness sinks, `input_str`
   closures). Accept the break, or add a `Value::Bytes` variant beside it and
   retire `Str` later?
10. **Characters in `dynval-runtime`.** Should `string-length`, `string-ref`
    and `substring` count bytes, like `str_len` / `str_index` / `str_slice`
    (Twig strings are byte strings), or code points, with Twig's compiler
    emitting the code-point walk on the compiled columns (Twig strings are
    character strings)? See "What PR5b does not decide". Until it is settled
    the two disagree on non-ASCII strings, and no Twig row has one.

## PR6a — shortest round-trip float output

> **History.** This section records what PR6a built. LANG83 PR7e removed the
> two builtins it describes, `write_f64_py` and `write_f64_js`: each named a
> source language and carried that language's layout into all nine backends,
> which "PR7 — language neutrality" rules out. What survives is the digit
> core below ("The digits", and the "Digits from" column of the per-backend
> table). Since PR7b each backend exposes it as `f64_class`, `f64_digits` and
> `f64_exp10`; since PR7c-js / PR7c-py the two layouts live in the compilers,
> as javascript-iir-compiler's `__js_write_number` and python-iir-compiler's
> `__py_write_float`. The 90-value table under "Conformance cases" stays the
> oracle; `op_conformance` now prints it through those helpers. See "What
> PR7e landed".

Python's `print(x)` and JavaScript's `console.log(x)` for a float both print
the **shortest** decimal string that reads back as exactly `x`. They agree on
the digits and disagree on the layout. PR6a adds one output builtin per
layout. Each writes to the program's single ordered stream without a newline,
like `write_i64`:

| | `write_f64_py` (Python `repr`) | `write_f64_js` (JS `Number#toString`) |
| --- | --- | --- |
| fixed notation when | `-4 <= e < 16` | `-7 < e < 21` |
| `1e16` | `1e+16` | `10000000000000000` |
| `1e21` | `1e+21` | `1e+21` |
| `1.5e-7` | `1.5e-07` (two exponent digits at least) | `1.5e-7` |
| `1.0`, `100.0` | `1.0`, `100.0` | `1`, `100` |
| `0.0` / `-0.0` | `0.0` / `-0.0` | `0` / `0` |
| `inf` / `-inf` / `nan` | `inf` / `-inf` / `nan` | `Infinity` / `-Infinity` / `NaN` |

Here `e` is the decimal exponent of the first significant digit
(`123.4` has `e = 2`). Sci notation puts a `.` after the first digit only when
more digits follow, then `e`, then the sign, which is always present.

### The digits: shortest, then closest, ties to even

For finite non-zero `x`, the digit string `D` is the shortest one such that
`D × 10^k` rounds to `x` under round-half-even. If several strings of that
length qualify, it is the one closest to `x`. On an exact tie the last digit
is even. Python's `repr` and ECMAScript's `Number::toString` produce exactly
this. So, per their documentation, do Java 19+'s `Double.toString`, .NET Core
3.0+'s `"R"` and Erlang's `float_to_list(F, [short])` (Ryu). The JVM backend
does not rely on `Double.toString`, because a version-49 class may run on a
JVM older than 19 (see the JVM row below). Two host formatters differ, so the
backends that use them correct for it:

- **Rust's `{:e}` rounds an exact tie up.** Against host `python3` on 535 432
  values, Rust's digits differed on 94, and every one was such a tie. `2^-25`
  is exactly `2.98023223876953125e-08`: Python prints `…312e-08` and Rust
  `…313e-8`. The same happens for any double near `1e15` with a `.25` or `.75`
  fraction. So Rust's `{:e}` is NOT the oracle the vocabulary table first
  named; host `python3` and `node` are.
- **Java never prints fewer than two digits**, so `Double.MIN_VALUE` is
  `4.9E-324` where Python and JavaScript print `5e-324`. This only matters
  for the deepest subnormals, where a one-digit decimal reads back.

The **one internal core** (the vocabulary table's "one shortest-digits core")
is the Burger–Dybvig free-format algorithm (Steele–White / Dragon4 family)
over exact big integers. It is short, needs no tables, and is exact by
construction. Where a backend has no host routine that already produces these
digits, it carries this core as its own module-local code:

```text
x = f · 2^e   (f the 53-bit significand, e the binary exponent; subnormals e = -1074)
even   = f is even               (round-half-even: boundaries count as inside)
closer = f == 2^52 and the biased exponent > 1   (the gap below x is half the gap above)
r  = f · 2^(max(e,0) + 1 + closer)      s  = 2^(max(-e,0) + 1 + closer)
m+ = 2^(max(e,0) + closer)              m- = 2^max(e,0)
           so r/s = x, and m+/s, m-/s are the half-gaps above and below x
k  = floor((e + 52) · 1233 / 4096)      an estimate of the decimal exponent;
                                        scale s by 10^k (k >= 0) or r, m+, m- by 10^-k
fix k up:   while r + m+ >= s (> s when odd):     s *= 10; k += 1
fix k down: while 10(r + m+) < s (<= s when odd): r, m+, m- *= 10; k -= 1
loop:
    r, m+, m- *= 10;  d = r div s;  r = r mod s           d is 0..9
    low  = r <= m- (< when odd)       high = r + m+ >= s (> when odd)
    neither: emit d and continue
    low only: emit d;   high only: emit d + 1
    both: compare 2r with s: less → d, greater → d + 1, equal → whichever is even
x = 0.D × 10^k, so the layout exponent is e10 = k - 1
```

`d + 1` never carries: the invariant `r + m+ < s` entering each iteration
gives `d + 1 <= 9`. The big integers stay below 2^1084 for every finite
double (measured over every power of two, both ends of the subnormal range,
and 200 000 random bit patterns), so the module-local versions use a fixed 40
limbs of 32 bits (1 280 bits), with each limb in a 64-bit word so `limb × m +
carry` never overflows. A multiply by a power of two or of ten is done 31 bits
or 10^9 at a time, so the worst case (`5e-324`) takes about 35 + 36 limb
passes, not 1 400.

A Python prototype of exactly this core plus the two layouts was checked
against host `python3` `repr` on 1.2 million values (every power of two,
subnormals, `±max`, random bit patterns, random integers and short
decimals) and against host `node` `String(x)` on 400 000 values, with no
mismatch.

### Per-backend design

No backend links a shared helper library: each one either calls its own host's
shortest formatter and re-lays out the result, or carries the core as code it
emits itself.

| Backend | Digits from | Layout and output |
| --- | --- | --- |
| x86-64 / AArch64 | `__twig_write_f64_py` / `__twig_write_f64_js` in the native runtime (`twig_runtime.c`, the same place PR1b put `__twig_write_i64`): the core above in C, on stack bignums | C; `putchar` on the same `stdout` `FILE*` as `printf`. The argument is the raw bit pattern in a GPR (`rdi` / `x0`), so the generic `call_builtin` marshalling is unchanged. |
| LLVM | module-local IR (`linkonce_odr` in PR6a, `internal` since PR7b): `@__iir_bn_*` limb routines and `@__iir_f64_digits` (the core, bignums in `alloca [40 x i64]`) | `@__iir_write_f64(double, i32 layout)`; libc `putchar` |
| WASM | in-module functions: `$__iir_bn_*` limb routines and the core, bignums in a 1 664-byte region reserved at the end of the module's static data (so neither the bump allocator nor string data can overlap it) | in-module `$__iir_write_f64(f64, i32 layout)`; one `env.putchar` per byte |
| JVM | a search in the helper, with Java 5 APIs only, so the output does not depend on the JDK. `exact = new BigDecimal(Math.abs(x))` is the double's exact value. For p = 1, 2, … 17 it computes `lo = exact.round(new MathContext(p, FLOOR))` and `hi = exact.round(new MathContext(p, CEILING))`, and stops at the first p where `lo.doubleValue()` or `hi.doubleValue()` equals `|x|`. If only one reads back, that one wins. If both do, the closer to `exact` wins, and on an exact tie the even last digit. Both neighbours are needed because the round-trip interval is lopsided at a power of two. Any p-digit decimal in the interval implies that `lo` or `hi` is in it, so the first such p is the shortest length. `Double.toString` is NOT used: it is shortest only on JDK 19+ (JDK-4511638), and CI's Windows job runs a pre-19 `java`. | synthetic private static method `__iir_write_f64(DI)V`: `picked.stripTrailingZeros()` gives `D` (`unscaledValue()`) and `e10 = len(D) - 1 - scale()`; fixed layout is `toPlainString()`, sci is built with a `StringBuilder`; one `System.out.print(String)` |
| CLR (textual) | `Math.Abs(x).ToString("R", CultureInfo.InvariantCulture)`: shortest round-trip on .NET Core 3.0+ | IL helper `__iir_write_f64(float64, int32)` that parses the mantissa / `E` exponent with `IndexOf`, `Substring`, `Remove`, `TrimStart('0')`, `TrimEnd('0')` and `Int32.Parse`, then `Console.Write(string)` for each piece |
| BEAM | `erlang:float_to_list(F, [short])`: shortest round-trip since OTP 25 (Ryu). CI runs OTP 27. | module function `'__iir_write_f64'/2` (exported, because `ir-to-beam` writes the Code chunk's function count as the export count): `string:split` on `e` and `.`, `string:trim` of `0`s, `list_to_integer`, then `io:put_chars/1` per piece |
| VM | Rust `format!("{:e}", x)` for the shortest digits. Then Rust's exact `{:.1100e}` expansion detects an exact tie: one digit longer than the shortest, ending in `5`. On a tie the module takes the even neighbour whenever it also reads back. | `vm_core::float_format::{python_repr, js_to_string}`; default builtins on the same `stdout` handle as `write_i64` |
| JIT | the same Rust functions, through the embedder-registered `write_f64_py` / `write_f64_js` handler | new `CALL_BUILTIN_F64` bytecode, which passes the register as `Value::Float`. `const_f64` compiles to the register's bit pattern, and a float literal that the optimiser's constant propagation folded into the call is materialised the same way. An `f64` parameter is loaded by a `PARAM_F64` prologue instruction. That instruction requires a `Value::Float` argument and fails the call closed otherwise (security review); other parameters keep the old integer seeding. Any other use of an `f64` register still refuses compilation, so it falls back to the interpreter, as it did before. |

The host formatters fix only the **digits**. Each backend re-derives `D` and
`e10` from the host's string and applies the LANG83 layout itself, so the
host's own layout rules (Java's `1.0E16`, .NET's `1E+16`, Erlang's `1.0e16`)
never reach the output.

**BEAM has no non-finite floats.** The emulator raises `badarith` before an
`inf` or `nan` can exist, so `'__iir_write_f64'` has no `inf`/`nan` arms; `-0.0` is
a distinct float since OTP 27 and keeps its sign through `float_to_list`.

**Python and JavaScript only.** Ruby's `Float#to_s` (`write_f64_rb`) and
Perl's `%.15g` layout (`f64_to_str_pl`) use the same core with other
layouts. They stay `Later` until their frontends emit them.

### Conformance cases

`op_conformance` gains one case per layout that prints a 90-value table, each
value followed by `putchar('\n')`. The table holds the layout edges and the
hard digits:

- `0.0`, `-0.0`, `±inf` and `nan` (BEAM cannot represent the last three);
- `1.0`, `100.0`, `0.1`, `1e15`, `1e16`, `1e20`, `1e21`;
- `1e-4`, `1e-5`, `1e-6`, `1e-7`, `1.5e-7`, `123.456`, `-2.5`;
- `5e-324`, `2.2250738585072014e-308`, `1.7976931348623157e308`;
- the round-half-even ties `2^-25` and `1072012167405248.25`;
- `2^53 + 2`, `2e23` (the value JDK < 19 printed long), `0.1 + 0.2`, `1e-300`;
- 40 random finite bit patterns and 20 random short decimals from fixed
  seeds.

The expected strings are **generated by host `python3` and `node`** and
checked in. The test `float_table_matches_host_python3_and_node` re-runs both
oracles whenever they are installed and fails if a checked-in string drifts.

Two more cases cover output that is not a table:

- One interleaves the writers with `write_i64`, `print_i64` and `putchar`, so
  the ordered-stream contract covers them.
- One prints computed floats (`0.1 + 0.2`, `int_to_real 7`), not only
  constants.

The gate `pr6a_ops_are_lowered_on_every_backend` pinned that all nine backends
lower both builtins. It also required both table cases to pass on every
executable column whose toolchain is present. (PR7e replaced it with
`pr7e_float_writers_are_gone_and_the_layouts_run_everywhere`, which runs the
same table through the compilers' helpers.)

Local evidence and its limits are those of PR4: native x86-64, LLVM (clang),
WASM, JVM (JDK 21), VM and JIT execute every case. Beyond the 90-value table,
four implementations were checked on the full prototype corpus (535 432 values
against `python3`, 402 112 against `node`), with no mismatch:

- the native runtime's C (also clean under ASan/UBSan);
- the LLVM IR at `-O0` and `-O2`;
- the emitted WASM module, run on V8;
- the JVM helper on JDK 21. After the fix below it was re-checked with
  `-Xverify:all` on JDK 8, 17 and 21, on a 775 126-value corpus (the one above,
  plus every binade boundary `2^k` and its neighbours, random bit patterns,
  random subnormals and random short decimals), with no mismatch.

The VM/JIT formatter was checked the same way. CLR, BEAM and AArch64 are
structural here. Their unit tests pin the emitted IL, BEAM instructions and
AArch64 words. The CLR helper is checked by an IL stack-depth model: every
label is reached at depth 0, no instruction underflows, and the declared
`.maxstack` covers the peak. This matters because CoreCLR rejects IL that
`ilasm` accepts (Perl 4a). The BEAM helper runs on an opcode-and-BIF model
whose `float_to_list(F, [short])` is fed every plausible Erlang layout of the
same digits (`1.0e16`, `1.0e+16`, `10000000000000000.0`) and must produce
Python's and JavaScript's strings for each. CI executes CLR and BEAM through
`lang_matrix`'s real `dotnet` and `erl` columns once a language row emits
these builtins (LANG83 PR2 for Python).

### Divergences from the PR6a plan, and why

- *The oracle.* The plan named Rust's `format!("{:e}")` digits as the oracle.
  Rust rounds an exact tie up, so the oracle is host `python3` / `node`. The
  VM/JIT formatter takes Rust's digits and applies round-half-even with Rust's
  exact expansion (see "The digits").
- *JVM.* `Double.toString` was planned as the whole digit source. The first
  implementation used it, with a one-digit neighbour check because it prints
  at least two digits. CI's Windows job runs the runner's preinstalled `java`,
  which is older than 19. There `Double.toString` is not shortest: it printed
  `1.9999999999999998e+23` where Python and JS print `2e+23`. So the helper
  now finds the digits itself with the `BigDecimal` FLOOR/CEILING search in
  the JVM row above. That search also covers one-digit results, so the
  neighbour check is gone.
- *JIT.* `JITCore`'s optimiser propagates a `const_f64` into the writer's
  operand, so the JIT accepts a float literal there as well as a float
  register.
- *Table size.* The plan named 40 random values. The table has 60: 40 bit
  patterns and 20 short decimals, because short decimals exercise the fixed
  layouts that random bit patterns rarely reach.

## PR6c — IEEE f64 arithmetic and the sign bit

JavaScript numbers are IEEE-754 binary64, and a JavaScript program observes
every IEEE edge: `console.log(1 / 0, -1 / 0, 0 / 0)` prints
`Infinity -Infinity NaN`, and `console.log(-0, 0 * -1)` prints `-0 -0`
(`console.log` formats with `util.inspect`, which keeps the sign of zero;
`String(-0)` is `"0"`). The classic `add`/`sub`/`mul`/`div` cannot carry that
contract: `div` is registered `DIV_ZERO_ONLY` and its zero-divisor edge differs
by backend (see "Legacy edge behaviour"). And nothing in the registry exposes
the sign of a zero: `write_f64_js` is `String(x)` and prints `-0` as `0`, and
the textbook `1 / x < 0` test divides by zero. PR6c adds six type-first ops
whose edges are IEEE's and identical everywhere.

| Op | Operands → result | Semantics |
| --- | --- | --- |
| `f64_add a, b` | `f64, f64 → f64` | IEEE `a + b`, round to nearest, ties to even |
| `f64_sub a, b` | `f64, f64 → f64` | IEEE `a - b` |
| `f64_mul a, b` | `f64, f64 → f64` | IEEE `a × b` |
| `f64_div a, b` | `f64, f64 → f64` | IEEE `a ÷ b`; a zero divisor gives `±Infinity` or `NaN`, never a trap |
| `f64_neg a` | `f64 → f64` | flip the sign bit (so `-0` ↔ `0`, and `-NaN` is a NaN) |
| `f64_signbit a` | `f64 → int` | the sign bit as `0`/`1` |

None of them traps (`may_trap: []`), so they are pure and dead-code
elimination may remove one whose result is unused.

**The IEEE edges every lowering must reproduce:**

| Expression | Result | `f64_signbit` of it |
| --- | --- | --- |
| `f64_div 1, 0` / `f64_div -1, 0` | `+Infinity` / `-Infinity` | `0` / `1` |
| `f64_div 1, -0` | `-Infinity` | `1` |
| `f64_div 0, 0`, `f64_sub inf, inf`, `f64_mul 0, inf` | `NaN` | not specified |
| `f64_add 1e308, 1e308` | `+Infinity` (overflow) | `0` |
| `f64_mul -1, 0` / `f64_mul -1, -0` | `-0` / `0` | `1` / `0` |
| `f64_add -0, -0` / `f64_add -0, 0` | `-0` / `0` | `1` / `0` |
| `f64_sub 0, 0` | `0` | `0` |
| `f64_neg 0` / `f64_neg -0` | `-0` / `0` | `1` / `0` |
| `f64_add 0.1, 0.2` | `0.30000000000000004` | `0` |

**NaN payloads and the sign of a NaN are not observable.** IEEE leaves the
sign of `0/0` to the implementation (x86 SSE produces the "default NaN" with
the sign bit *set*; AArch64 and WASM produce it clear), so `f64_signbit` of a
NaN is unspecified, and every writer prints any NaN as `NaN`. A frontend that
must print a NaN's sign (no current language does) has to test for NaN first.

One frontend leans on NaN signs today. JavaScript's `console.log` writes the
`-` of `-0` when `f64_signbit x > f64_signbit (f64_add x, 0)` (LANG84 6e).
For a NaN `x` that is correct only if `f64_add` keeps the NaN operand's sign.
Every backend's hardware and runtime does that today: x86 SSE, AArch64 with
default-NaN mode off, LLVM, the JVM, the CLR, wasmtime without NaN
canonicalisation, and the VM's Rust `f64`. The `infinities_and_nan` matrix
rows check it on every column that runs `f64_*`. A backend that canonicalises
NaN results could print `-NaN` for `0/0`. Such a backend needs a dedicated
negative-zero test op before it can claim JavaScript.

### Per-backend lowering

| Backend | `f64_add`/`sub`/`mul`/`div` | `f64_neg` | `f64_signbit` |
| --- | --- | --- | --- |
| x86-64 | SSE2 `addsd`/`subsd`/`mulsd`/`divsd` (the existing `f64` binop) | load the bits into `rax`, `xor` with `0x8000_0000_0000_0000` | load the bits into `rax`, `shr rax, 63` |
| AArch64 | `fadd`/`fsub`/`fmul`/`fdiv d0, d0, d1` (the existing `f64` binop) | load the bits into `x0`, `eor` with `0x8000_0000_0000_0000` | load the bits into `x0`, `lsr` by 63 |
| LLVM | `fadd`/`fsub`/`fmul`/`fdiv double` | `fneg double` | `bitcast double to i64`, `lshr i64 …, 63` |
| WASM | `f64.add`/`sub`/`mul`/`div` | `f64.neg` | `i64.reinterpret_f64`, `i64.const 63`, `i64.shr_u` |
| JVM | `dadd`/`dsub`/`dmul`/`ddiv` | `dneg` | `Double.doubleToRawLongBits(D)J`, `bipush 63`, `lushr` |
| CLR (textual) | `add`/`sub`/`mul`/`div` on `float64` | `neg` | `BitConverter::DoubleToInt64Bits(float64)`, `ldc.i4.s 63`, `shr.un` |
| BEAM | **`Refused`** (below) | **`Refused`** | `is_lt x, 0.0` → `1`; else `is_eq_exact x, -0.0` → `1`; else `0` |
| VM | Rust `f64` `+ - * /` on `Value::Float` | Rust `-x` | `x.is_sign_negative()` |
| JIT | `ADD_F64`/`SUB_F64`/`MUL_F64`/`DIV_F64` bytecodes on the registers' bit patterns | `NEG_F64` (`xor` of bit 63) | `SIGNBIT_F64` (`bits >> 63`, unsigned) |

Every operand is read before the destination is written, so a destination
that aliases an operand (`x = f64_add x, y`) is safe everywhere.

**BEAM refuses the arithmetic.** An Erlang float is always finite: `'+'/2`,
`'-'/2`, `'*'/2` and `'/'/2` raise `badarith` instead of producing an
infinity or a NaN, and `0.0 / 0.0` does the same. There is no float term to
hold the result. So BEAM declares the five arithmetic ops
`Refused("BEAM floats have no ±Infinity or NaN …")`, and `lang-aot` rejects a
module that uses them with `UnsupportedOps` *at compile time*, which LANG84's
stage B allows. It does **not** lower them to the classic BIFs and accept a
`badarith` on the edges, because B counts a run-time failure as a failure.
`f64_signbit` needs no non-finite value, so BEAM lowers it with two
comparisons against literal-table floats. It relies on OTP 27, where `-0.0`
and `0.0` are distinct terms (`0.0 =:= -0.0` is `false`); CI runs OTP 27, and
PR6a's `-0.0` output already depends on it.

**The JIT carries floats as bit patterns.** PR6a let one float shape through
the i64-only register file: a `const_f64` or `f64` parameter consumed by a
float writer. PR6c widens that set to the destinations of the five arithmetic
ops: an `f64` register is any `const_f64` destination, `f64` parameter or
`f64_*` arithmetic destination, and it holds the value's bits. The new
bytecodes reinterpret those bits, compute in Rust `f64`, and store the
result's bits back. A float literal that constant propagation folded into an
operand is materialised into a fresh register first, as PR6a does for the
writers. Any other use of an `f64` register still refuses the function, so
integer code can never read float bits as an integer. `f64_signbit` writes an
ordinary integer register. One more bytecode came with it: `RET_F64` returns a
float register as `Value::Float`, so `ret_f64` of a float register compiles
too (before PR6c every function returning an `f64` fell back to the
interpreter, and the JIT's declaration test — one function per registry op
that returns the op's result — could not have compiled `f64_add` without it).

Two smaller implementation notes. On native x86-64 and AArch64, `f64_neg` and
`f64_signbit` also accept a float literal that constant propagation folded
into the operand (it is materialised as its `to_bits()` immediate); an
integer literal is refused rather than read as float bits. On BEAM, the five
refused ops are also listed in `validate_for_beam`'s `UNSUPPORTED_OPS`, so a
direct `iir-to-beam` caller that skips `lang-aot` gets the same refusal.

### Conversions on the JIT

Until this follow-up, the JIT declared `int_to_real`, `real_to_int_trunc` and
`real_to_int_floor` `Refused(INTERPRETER_TIER_ONLY)`. Any function that mixed
an integer with a float therefore ran on the interpreter tier. That covered
Python's `1 + 2.5`, Dartmouth BASIC's `INT`, and ALGOL's `entier`. All three
fit the bit-pattern scheme above:

| Op | Bytecode | Source | Destination | Semantics |
| --- | --- | --- | --- | --- |
| `int_to_real` | `I64_TO_F64 <dst> <a>` | an integer register, or an integer literal that constant propagation folded in | a float register | Rust `a as f64`: round to nearest, ties to even. It is exact for \|a\| ≤ 2⁵³, and `2⁵³ + 1` becomes `2⁵³`, as on every other backend (`cvtsi2sd`, `scvtf`, `sitofp`, `f64.convert_i64_s`, `l2d`, `conv.r8`) |
| `real_to_int_trunc` | `F64_TO_I64_TRUNC <dst> <a>` | a float register, or a folded float literal | an integer register | `t = x.trunc()`, then the VM's checked narrowing (`Trap.ConvRange` on failure) |
| `real_to_int_floor` | `F64_TO_I64_FLOOR <dst> <a>` | the same | an integer register | `t = x.floor()`, then the same check |

Because `int_to_real` writes a float register, its destination joins the
JIT's set of `f64` registers. Each of the two narrowing ops writes an
ordinary integer register. So a name that some op also writes as a float
refuses the function, the rule `f64_signbit` already follows. A source of
the wrong class also refuses the function: a float register or float literal
given to `int_to_real`, or an integer given to a narrowing op. No float bits
are ever read as an integer, and no integer is ever read as float bits.

**An integer register must hold an integer.** The class rules above cover
values the function computes. Values that enter from outside are checked when
they arrive:
- Every parameter has a checked prologue entry: `PARAM_I64 <reg>` for a
  non-`f64` parameter, `PARAM_F64 <reg>` for an `f64` one.
  - A `PARAM_I64` argument must be `Int` or `Bool`. Anything else fails the
    call before the body runs. A missing argument leaves the register 0.
  - Arguments beyond the declared parameters are ignored, as the VM ignores
    them.
- A `call_builtin` result stored in a register must be `Int`, `Bool`, or a
  void `Null` (stored as 0).

Both used to collapse to 0, so `int_to_real` of a parameter that received
`Float(2.5)` returned `0.0` where the VM raises "operand is not an integer".
It now fails closed. An `f64` parameter is still checked by its `PARAM_F64`
prologue instruction.

**A failed narrowing raises `Trap.ConvRange` on every backend.** A narrowing
fails when the rounded value `t` is NaN, ±∞, or outside `[-2⁶³, 2⁶³)`. Every
backend reports that failure as the registered kind `Trap.ConvRange` (id 4).
It uses the same mechanism it already uses for `Trap.DivZero` and
`Trap.Overflow`, so output written before the trap is flushed and the kind is
observable:

| Backend | Range check | Failure |
| --- | --- | --- |
| VM | `real_to_i64_checked`: `!t.is_finite()`, `t < -2⁶³` or `t ≥ 2⁶³` | `VMError::Trap { kind: "Trap.ConvRange" }` |
| JIT | the VM's `real_to_i64_checked`, called from the narrowing helper | the same `VMError::Trap`. The helper writes `trap: Trap.ConvRange` to the error slot, and `error_from_message` maps that text to the typed trap |
| native x86-64 | `roundsd`, `cvttsd2si`, then a `cvtsi2sd` + `ucomisd` round trip (unordered or unequal → trap) | `mov edi, 4; call __twig_trap; ud2` (`trap: Trap.ConvRange` on stderr) |
| native AArch64 | `frintz`/`frintm`, `fcvtzs`, then an `scvtf` + `fcmp` round trip and a check against the saturated `i64::MAX` | `movz x0, #4; bl __twig_trap; udf` |
| LLVM | `fcmp oge`/`olt` against ±2⁶³ | `call void @__iir_trap(ptr @__iir_trap_msg.4, i64 …); unreachable` |
| WASM | `f64.ge -2⁶³` and `f64.lt 2⁶³` on the rounded value. Both are false for NaN | `i32.const 4; call env.__trap; unreachable`, before `i64.trunc_f64_s` could raise an untyped WASM trap |
| JVM | `dcmpl`/`dcmpg` against the destination's range | the shared LANG83 sequence: flush `System.out`, `throw new RuntimeException("Trap.ConvRange")` |
| CLR | `blt.un`/`blt` against the destination's range (unordered → trap) | the shared LANG83 sequence: flush `Console.Out`, `throw new System.Exception("Trap.ConvRange")`. The `conv.ovf.i8`/`conv.ovf.i4` that follows can then never throw `OverflowException` |
| BEAM | `erlang:trunc/1`/`floor/1` return an exact bignum, tested with `is_lt` against `i64::MIN`/`i64::MAX` | `erlang:error('Trap.ConvRange')` |

BEAM checks only the range. An Erlang float is always finite, and
`validate_for_beam` refuses a non-finite constant. So NaN and ±∞ cannot reach a
BEAM narrowing.

Before this change, the backends disagreed:
- the VM, and the JIT copying it, raised
  `VMError::Custom("real_to_int: …")`;
- native x86-64 executed a bare `ud2`, and AArch64 a bare `udf`;
- LLVM called `@llvm.trap`;
- WASM relied on `i64.trunc_f64_s`'s own untyped trap;
- the JVM threw `ArithmeticException`;
- the CLR threw `OverflowException` from `conv.ovf.i8`;
- BEAM returned the bignum unchecked.

None of these was a LANG83 kind, so a program could not tell a failed narrowing
from a crash. `op_conformance` now holds a narrowing of NaN, +∞, −∞, 2⁶³ and
−1e30 (truncating and flooring) to `StdoutThenTrap(…, "Trap.ConvRange")` on
every executable column. BEAM is given the finite rows only.

### Conformance cases

`op_conformance` gains three cases:

- **Edges.** Every row of the edge table above (plus `f64_neg -inf`), each
  result printed with `write_f64_js` and — except for the NaN rows, whose
  sign is unspecified — its sign with `write_i64`: on the eight IEEE columns
  this checks `Infinity`, `-Infinity`, `NaN`, signed zeros and overflow. BEAM
  is covered by `refused_ops_are_rejected_at_compile_time`. (Since PR7e,
  which removed `write_f64_js`, each result is printed as `f64_class`,
  `f64_digits` and `f64_exp10` instead; the aliasing case likewise.)
- **Sign bit.** `f64_signbit` of `-0`, `0`, `-2.5`, `2.5`, the smallest
  subnormals of both signs and `±1.7976931348623157e308`, built from constants
  only, so the case is lowered on all nine backends (BEAM included).
- **Aliasing.** `x = f64_add x, x`, then `f64_mul`, `f64_sub`, `f64_neg` and
  `f64_div` all with `x` as both destination and operand, so a lowering that
  writes the destination before reading an operand fails.

The gate `pr6c_ops_follow_the_ieee_contract` pins the support matrix (all six
lowered on the eight IEEE backends; the five arithmetic ops refused and
`f64_signbit` lowered on BEAM), requires all three cases to pass on every
executable column whose toolchain is present, and checks the BEAM compile
entry point: the two arithmetic cases are refused with `UnsupportedOps`, the
sign-bit case compiles.

Local evidence and its limits are those of PR6a: native x86-64, LLVM (clang),
WASM, JVM (JDK 21), VM and JIT execute every case; CLR, BEAM and AArch64 are
structural here (pinned IL text, BEAM instruction streams and AArch64 words)
and execute in CI once LANG84 6e's JavaScript rows emit these ops.

## PR7 — language neutrality: the IIR names no source language

### The principle

The IIR is a low-level, language-neutral machine. **No registry op, builtin
or trap kind may carry the semantics of one source language.** That rules
out a language's name (`write_f64_py`), a language's layout rule (Python's
`repr`), a language's coercion (Lisp truthiness) and a language's error
class (`ReferenceError`). The **IIR compiler** of each language turns source
semantics into neutral ops. When the translation is long, as number
formatting is, the compiler emits a **helper function into the module it
produces**. Nothing is shared at run time: there is no portable language
runtime, and no backend contains a line of code that knows which language it
is compiling.

Dartmouth BASIC already works this way. `portable_numeric_print_helpers()` in
`dartmouth-basic-iir-compiler` emits `__basic_print_uint`, `__basic_print_int`
and `__basic_print_real` into every module that prints. The helpers are built
only from `const`, `cmp_*`, `add`/`sub`/`mul`/`div`, `int_to_real`,
`real_to_int_trunc`, `jmp`/`jmp_if_false`/`label`, `call` and `putchar`, so
BASIC's `PRINT` layout runs on all nine backends with no backend support. PR7
makes that the rule for every frontend.

What counts as language-neutral:

- An op whose semantics a hardware manual, IEEE 754 or a libc page states
  without naming a language: `i64_div_floor`, `f64_signbit`, `f64_sqrt`,
  `putchar`. Floor division is Python's `//`, but it is also a mathematical
  operation with one definition, and several languages share it.
- A trap kind that names a machine-level condition (a divisor is zero, a name
  is unbound). It never names a language's exception class.
- An op whose name tells where it came from (`introduced_by: "ALGOL AL8"` on
  `f64_sin`) is fine. The **semantics** are what must be neutral, not the
  history.

**Relation to "no portable runtime".** "Why this exists" rejected IIR helper
functions. PR7's helpers are a different thing:

- **Not shared.** Each compiler emits its own, and no library links them.
- **Stand in for no op.** Each one composes registry ops that every backend
  already lowers, the way the code for an `if` does. A layout helper is the
  compiler translating `print(x)`, just as BASIC's `PRINT` already is.
- **Need no backend change.** A backend never compiles them as a special
  case.

The line between the two is **cost of definition, not cost of code**. The
shortest-digits search is a bignum algorithm with one universal definition,
so it stays an op. Choosing where the decimal point goes is a language's
rule, so it moves to the compiler.

**Alternative considered: a parameterised layout op.** A neutral
`write_f64_layout x, fixed_lo, fixed_hi, exp_min_digits, flags` would keep
the module smaller. It was rejected for three reasons:

- Each new language adds a knob to all nine backends. Ruby needs `1.0e+16`'s
  forced `.0`, and `%g` strips zeros differently.
- The knobs are language rules written as numbers.
- Python's and JavaScript's needs already differ in four places (fixed range,
  exponent padding, integral `.0`, `-0`).

With helpers, a new language's float output changes no backend at all.

### Audit (main at d1730421d3)

| Item | Where | Emitted by | Verdict and replacement |
| --- | --- | --- | --- |
| `write_f64_py` | `op_registry.rs` (PR6a, Builtin); lowered by all nine backends: `vm_core::float_format::python_repr`, jit-core `CALL_BUILTIN_F64`, `twig_runtime.c` `__twig_write_f64_py`, iir-to-llvm / iir-to-wasm `lang83_f64.rs` / iir-to-jvm-class-file / iir-to-cil-bytecode / iir-to-beam `__iir_write_f64(x, layout)` | python-iir-compiler (release path) | **Language-specific** (Python `repr` layout). Replaced by `f64_class` + `f64_digits` + `f64_exp10` and a compiler-emitted helper (below). *Removed in PR7e* (registry, all nine backends, vm-core's default builtins, the harness sinks). |
| `write_f64_js` | same, layout 1 | javascript-iir-compiler 0.6 | **Language-specific** (`Number::toString` layout). Same replacement. *Removed in PR7e.* |
| `write_f64_rb`, `f64_to_str_py` `_js` `_rb` `_pl` | vocabulary table, `Later` | none | **Language-specific by design.** Never registered. Ruby `Float#to_s` uses the same three ops. Perl `%.15g` and Python 2 / 3.0a1 `%.12g` use `f64_digits_prec` (below, `Later`). String-producing formatting becomes a helper that builds a runtime string from `i64_to_str`, `str_slice` and `str_concat` (see "PR5 — runtime strings"); a byte-append builder stays `Later`. |
| `Trap.ReferenceError` (id 7) | `exception_kind.rs`, `twig_runtime.c` kind table, this spec | javascript-iir-compiler | **Language-named.** The condition, reading an unbound name, is neutral (Python `NameError`, a Lisp unbound variable). Renamed `Trap.Unbound`, keeping **id 7**, in PR7d. *Landed.* |
| `LANGUAGE_TRAP_KINDS` (empty) | `exception_kind.rs`, "Trap semantics" above, LANG84 C7.4 | none | **A language-specific mechanism** (`Ruby.ZeroDivisionError`). Retired in PR7d. A compiler maps a language's error onto a neutral kind. A catchable language exception is a value the frontend builds once AOT00 T2 exceptions land; it is never an IIR trap kind. *Landed:* the table, `LANGUAGE_TRAP_KIND_ID_BASE` and `is_registered_trap_kind` are gone. |
| `py_float_div`, `py_name_error`, `py_print_float`, `py_print_empty`, `py_print_two_floats`, `py_print_three_floats` | `python-iir-compiler/src/lib.rs`, registered on the VM only by the LANG79 pilot's `compile_source` | the LANG79 pilot path | **Language-specific**, unregistered, VM only. Retired in PR7g: the pilot entry points move onto the release path (`f64_div` with a `b == 0` check that traps `Trap.DivZero`; `trap Trap.Unbound`; the PR7b print helper). |
| `dyn_truthy`, `dyn_equal`, `dyn_not`, `dyn_to_exit_code` | `iir-builtin-lowering/src/dyn_repr.rs`, lispy-runtime | Twig, McCarthy Lisp (through the `+`/`cons`/`null?` lowering) | **Language-specific semantics in a runtime op.** Lisp truthiness (only nil and `#f` are false), `equal?`'s structural equality and Lisp's exit-code coercion are each one language family's rules. Replaced in PR7f by neutral representation primitives plus compiler-emitted helpers (below). *Landed in PR7f-2:* truthiness and `not` inline, `__lisp_equal` and `__lisp_exit_code` module functions; the four are gone from the runtime and every backend (see "What PR7f-2 landed"). |
| `dyn_cons`, `dyn_car`, `dyn_cdr`, `dyn_pair_p`, `dyn_null_p`, `make_nil`, `make_symbol` | `dyn_repr.rs`, `heap.rs`, lispy-runtime | Twig, McCarthy Lisp | **Neutral semantics, Lisp vocabulary.** A two-field heap cell and a nil sentinel are a representation, not a language rule. Renamed in PR7f to `dyn_pair_new`, `dyn_pair_first`, `dyn_pair_rest`, `dyn_is_pair`, `dyn_is_nil`, `dyn_nil` and `dyn_symbol`, then registered. *Landed in PR7f-1,* with the new `dyn_tag` and the existing `dyn_box_int` / `dyn_unbox_int` (see "What PR7f-1 landed"). |
| Source-level builtin names `+ - * / % = < <= > >= cons car cdr pair? null? equal? not` | emitted as `call_builtin` by twig-ir-compiler, mccarthy-lisp, and the seven CAS frontends (axiom, maple, macsyma, derive, reduce, wolfram, maxima); rewritten by the shared `iir-builtin-lowering` pass | as listed | **Source vocabulary reaching the IIR.** The module is not neutral until that pass runs, and the pass's `is_lisp_function_call` and `rename_lisp_not` know Lisp. PR7f moves the translation into the frontends: the shared pass becomes a compiler-side library those frontends call, and the module they hand to a backend holds registry ops only. *Not landed:* the translation is per target and eight interpreters read the names, so it is split into PR7f-3a/-3b/-3c (see "PR7f-3 — what moving the source names into the frontends takes"). |
| `print_i64`, `putchar`, `getchar`, `print_str`, `write_i64`, `str_*`, `i64_*`, `cmp_*`, `f64_*` arithmetic and math, `int_to_real`, `real_to_int_*`, `trap`, `Trap.Bounds` … `Trap.User` | registry | many | **Neutral.** They stay. `print_i64` appends `\n`, a convenience every integer-printing frontend uses; it is not a language rule. |
| `input_i64`, `input_more`, `input_str`, `getchar` | lang-aot harnesses, flow-matic and brainfuck compilers | flow-matic, brainfuck | **Neutral but unregistered.** Registered with honest `op_support` in PR7h. |
| `print`, `double`, `noop`, `assert_eq` | `vm-core/src/builtins.rs` defaults | tests and doc examples | Neutral test fixtures. Out of scope: no frontend emits them and the registry does not gate them. |
| `__twig_write_i64`, `__twig_trap`, `__twig_write_f64_*` | native runtime symbols in `twig_runtime.c` | backends, not frontends | A historical **symbol** prefix. The runtime is language-neutral. `__twig_write_f64_*` disappears in PR7e (*landed*), and renaming the rest is cosmetic. |

### The neutral float primitives

Every PR6a backend already computes the shortest digits `D` and the
leading-digit exponent `e10`, and only then applies a layout ("The host
formatters fix only the digits"). PR7 cuts each writer at that boundary.
The digits become three registry ops, and the layout moves into the
compilers.

| Name | Kind | Signature | Semantics |
| --- | --- | --- | --- |
| `f64_class` | Op | `f64 → i64` | `0` for `±0`, `1` for a finite non-zero value (subnormals included), `2` for `±Infinity`, `3` for NaN. Never traps. With `f64_signbit` it identifies every special value. It replaces the planned `f64_is_nan` (`f64_class x == 3`). |
| `f64_digits` | Op | `f64 → i64` | For class 1, the shortest round-trip decimal significand `D` of `|x|` as an integer with no trailing zeros: shortest, then closest, ties to even, exactly PR6a's rule. `1 ≤ D < 10^17`. For classes 0, 2 and 3 the result is `0`. The sign is not part of the result; use `f64_signbit`. |
| `f64_exp10` | Op | `f64 → i64` | For class 1, the exponent `e10` of `D`'s leading digit: `|x| = D × 10^(e10 − n + 1)`, where `n` is the number of digits of `D`. So `1.5` gives `D = 15`, `e10 = 0`; `5e-324` gives `D = 5`, `e10 = -324`; `1e21` gives `D = 1`, `e10 = 21`. For classes 0, 2 and 3 the result is `0`. Range `-324 ≤ e10 ≤ 308`. |
| `f64_digits_prec` | Op | `(f64, i64 p) → i64` | `Later`. `|x|` correctly rounded to `p` significant digits (`1 ≤ p ≤ 17`), round-half-even on the exact binary value, trailing zeros stripped. `f64_exp10_prec` is its exponent twin. These serve `%.12g` (Python 2, 3.0a1) and `%.15g` (Perl). They enter the registry with the first frontend that needs them. |

They are **Ops, not Builtins**: each is pure, writes nothing and never traps.
`f64_digits` and `f64_exp10` each run the digit search on its own. A backend
may compute both in one helper and remember the last argument. The
conformance cases test only the values, never how often the search runs.

**Per-backend lowering** (each reuses its PR6a core):

| Backend | `f64_class` | `f64_digits` / `f64_exp10` |
| --- | --- | --- |
| x86-64 / AArch64 | inline bit test on the raw pattern in a GPR (exponent field all ones → 2 or 3, all zero with zero fraction → 0) | `__twig_f64_digits(bits)` / `__twig_f64_exp10(bits)` in the native runtime: the C core, minus the layout. The runtime's own `__twig_` namespace: an `__iir_` name would collide with the LLVM module's core (see below). |
| LLVM | inline `bitcast` + integer compares | the existing `@__iir_f64_digits` core, returning `D` and `k − 1` through two wrappers (`@__iir_f64_shortest_digits` / `@__iir_f64_shortest_exp10`); every float helper has `internal` linkage |
| WASM | inline `i64.reinterpret_f64` + compares | the existing in-module core, two in-module `(f64) -> i64` wrappers |
| JVM | `Double.doubleToRawLongBits` + compares | the existing `BigDecimal` search, now its own method `__iir_f64_shortest`: `unscaledValue().longValue()` and `len − 1 − scale()` |
| CLR | `BitConverter.DoubleToInt64Bits` + compares | the existing `"R"` parse, minus the layout, now its own method `__iir_f64_shortest(float64, int32&)` |
| BEAM | finite only, so `0` for `±0.0` (two `is_eq_exact` tests against the literal-table zeros), else `1`. Classes 2 and 3 cannot occur; the validator already refuses non-finite constants. | the writer's `float_to_list(X, [short])` parse, now its own function `'__iir_f64_shortest'(X) -> [Neg, E \| D]`, returning `D` (`list_to_integer`) or `e10`, or `0` when no digits survive |
| VM | Rust `f64::classify` | `vm_core::float_format::shortest_digits(x) -> (u64, i32)`, split out of `python_repr` / `js_to_string` |
| JIT | new `CLASS_F64` bytecode, float register → integer register, shaped like `SIGNBIT_F64` | new `DIGITS_F64` / `EXP10_F64` bytecodes that call the same Rust core. After PR7e the JIT needs no `CALL_BUILTIN_F64` for output, because the layout helper is integer code. Where the JIT refuses a helper's `call`, that function falls back to the interpreter, as it does today. |

On BEAM all three are lowerable, unlike the PR6c arithmetic. A JavaScript
module whose numbers are all literals already reaches BEAM, and it keeps
doing so.

**What PR7b landed, and where it diverged from the plan above.** All three
ops are registered (`introduced_by: "LANG83 PR7b"`, family `Float`, integer
result like `f64_signbit`) and lowered on all nine backends. Every backend's
PR6a digit core now serves both the writers and the new ops, and the
writers' output is byte-identical (every PR6a table and model test passes
unchanged).

- *Shared cores.* Where the PR6a digits lived inside the writer, they moved
  into a helper of their own that the writer and the ops call: JVM
  `__iir_f64_shortest(D)Ljava/math/BigDecimal;`, CLR
  `string __iir_f64_shortest(float64, int32&)` (the exponent comes back
  through the managed pointer), BEAM `'__iir_f64_shortest'/1` returning
  `[Neg, E | D]`. LLVM and WASM split their module-local code into a
  computation part (big integers, core, the two wrappers) and an output part
  (layout, `putchar`), so a module that asks for digits but prints no float
  carries no output code and, on WASM, imports no `env.putchar`. The native
  runtime adds `__twig_f64_digits` / `__twig_f64_exp10` beside the writers.
  VM: `vm_core::float_format::shortest_digits` now returns `(u64, i32)`; the
  string form is private.
- *WASM wrappers* are in-module functions, not exports (nothing outside the
  module calls them).
- *Names and linkage (security review).* The native runtime helpers were
  first named `__iir_f64_digits` / `__iir_f64_exp10`. The LLVM module's own
  3-argument digit core is also `@__iir_f64_digits`, and PR6a gave it
  `linkonce_odr` linkage, which a strong definition can interpose on. Any LLVM
  program that also calls a `@__twig_*` helper links `twig_runtime.c`, so the
  C function silently replaced the core: `write_f64_py 0.1` printed `0.0` and
  `123.456` crashed. The fix has two parts. The runtime helpers are now
  `__twig_f64_*`. Every LLVM float helper (`lang83_f64.rs`) is now
  `define internal` and its constants `private`, so no linked object can
  replace them; each module carries its own copy. An `op_conformance` case
  combines a string op (which links the runtime on the LLVM column) with the
  writers and the digit ops on every column, and
  `llvm_float_helpers_cannot_be_interposed_by_the_native_runtime` pins the
  linkage and the naming rule. PR1b's `@__iir_write_i64` / `@__iir_trap`
  stay `linkonce_odr`: the runtime defines neither name.
- *BEAM* parses the signed value (as the writer always has) rather than
  `abs(X)`: the sign is peeled off before the digits, so `D` and `e10` are the
  same.
- *JIT* opcodes: `CLASS_F64` 0x5D, `DIGITS_F64` 0x5E, `EXP10_F64` 0x5F, so
  that 0x59–0x5C stay free for an in-flight branch's int⇄float bytecodes.
- *`f64_class` on the integer side* is branch-free everywhere it has
  compares that yield 0/1: `(m ≠ 0) + (m ≥ 0x7FF0…0) + (m > 0x7FF0…0)` on the
  magnitude `m` (x86-64 `setcc`, AArch64 `cset`, LLVM `icmp`/`zext`, WASM,
  CLR `cgt.un`), and on the JVM `lcmp(m, 0) + lcmp(m, 0x7FF0…0) + 1`.
- *JVM wide model.* `lang-aot`'s JVM scalar concretizer now treats every
  registry Op with an `f64` operand as wide-model evidence (next to the
  `i64` ones), so a module whose only real is a literal propagated into
  `f64_digits` (up to 10^17) is not narrowed to `int`.
- *Conformance.* PR6a has one 90-value table with a Python and a JavaScript
  column; PR7b's `FLOAT_DIGITS_TABLE` gives `(class, D, e10)` for the same
  values, generated by host `python3` and re-derived by
  `float_digits_table_matches_host_python3`. The cases are one per op over
  the 87 finite values (all nine backends) plus one case for `±Infinity` and
  NaN (the eight IEEE backends), each value printed with `write_i64`. Each
  table case reuses one result variable for every row, because the JIT's
  256-register file cannot hold 87 results plus the literals constant
  propagation materialises. The gate `pr7b_ops_are_lowered_on_every_backend`
  pins the matrix, requires the four cases on every executable column whose
  toolchain is present (WASM, VM, JIT, LLVM, native x86-64 and JVM locally),
  and checks that BEAM compiles the finite cases and refuses the non-finite
  one. CLR, BEAM and AArch64 are structural locally, as in PR6a: the CLR IL
  model and the BEAM opcode-and-BIF model now follow calls between the
  helpers and run the three ops over the table in every host layout.

### The layouts, as compiler-emitted helpers

Each compiler emits **one helper function per layout**, only into modules
that print a float, and calls it from every print site. It does not inline
the layout. The layout is 80–150 instructions, and inlining it at every
`print` would multiply code size without saving anything a backend cannot
already get from a direct `call`. The helper's name is module-local and
belongs to the compiler (for example `__py_write_float`, `__js_write_number`).
The no-language-names rule applies to registry ops, builtins and trap kinds,
not to functions a compiler defines.

The helpers use only integer ops (`div`/`mod` on non-negative operands with
non-zero power-of-ten divisors, so the legacy edges never arise), `cmp_*`,
`jmp`/`jmp_if_false`/`label`, `call` and `putchar`. They share a digit
writer that both compilers emit:

```text
fn write_digits(D, n, from, to):    # write D's digits from..to-1 (0 = leading); positions ≥ n are '0'
    for i in from..to: putchar('0' + (i < n ? (D div 10^(n-1-i)) mod 10 : 0))
fn digit_count(D): n = 1; while D >= 10^n: n += 1; return n
fn write_uint(u): …                 # BASIC's __basic_print_uint, unchanged
```

**Python `repr(float)`** (what `print` writes). This is the PR6a
`write_f64_py` row, moved into python-iir-compiler:

```text
c = f64_class x;  s = f64_signbit x
c == 3: "nan"                          c == 2: s ? "-inf" : "inf"
c == 0: s ? "-0.0" : "0.0"
D = f64_digits x;  e = f64_exp10 x;  n = digit_count(D);  if s: '-'
if -4 <= e < 16:                       # fixed
    if e >= 0:  write_digits(D, n, 0, e+1); '.'; if n > e+1: write_digits(D, n, e+1, n) else '0'
    else:       "0."; (-e-1) × '0'; write_digits(D, n, 0, n)
else:                                  # scientific
    write_digits(D, n, 0, 1); if n > 1: '.'; write_digits(D, n, 1, n)
    'e'; e < 0 ? '-' : '+'; if |e| < 10: '0'; write_uint(|e|)
```

**JavaScript `Number::toString`**, moved into javascript-iir-compiler:

```text
c == 3: "NaN"                          c == 2: s ? "-Infinity" : "Infinity"
c == 0: "0"                            # String(-0) is "0"
D, e, n as above;  if s: '-'
if -7 < e < 21:
    if e >= n-1: write_digits(D, n, 0, e+1)           # integral: no ".0"; zeros past n
    elif e >= 0: write_digits(D, n, 0, e+1); '.'; write_digits(D, n, e+1, n)
    else:        "0."; (-e-1) × '0'; write_digits(D, n, 0, n)
else:
    write_digits(D, n, 0, 1); if n > 1: '.'; write_digits(D, n, 1, n)
    'e'; e < 0 ? '-' : '+'; write_uint(|e|)           # no padding
```

**`console.log(-0)` writes `-0`.** At each `console.log` argument the
compiler emits `if f64_class x == 0 and f64_signbit x == 1: '-'` before the
call. This replaces the 6e test `f64_signbit x > f64_signbit (x + 0)`. That
test needed `f64_add`, which BEAM refuses, and it relied on `f64_add` keeping
a NaN operand's sign. The class test needs neither, so `console.log(x)` with a
computed `x` lowers on BEAM too.

Ruby `Float#to_s` (fixed when `-4 <= e < 16`, else `1.0e+16`) becomes a
third helper in the Ruby compiler when Ruby gains floats. No backend changes.

**What PR7c-js landed, and where it diverged from the plan above.**
`javascript-iir-compiler` 0.7.0 emits no `write_f64_js`. A module that
prints a number carries `__js_write_number(x: f64) -> i64` and the three
shared helpers, as `__js_digit_count(D)`, `__js_write_digits(D, n, from, to)`
and `__js_write_uint(u)`, written in the crate's `number_to_string` module.
Each `console.log` argument is one `call __js_write_number`; a module that
prints no number (only `console.log()`, or a trap before the first print)
carries none of them. All 38 `lang_matrix` JavaScript rows print what they
printed before on every column that ran (native x86-64, LLVM, WASM, JVM, VM
and JIT locally, 228 cells, matching host node v22), and a crate test
compares 1,200 values, each positive and negative, with vm-core's PR6a
formatter byte for byte.

- *The `-0` test is one compare.* `f64_class x == 0 and f64_signbit x == 1`
  is emitted as `cmp_gt (f64_signbit x) (f64_class x)`. The sign bit is 0 or
  1 and the class is 0 to 3, so `s > c` holds exactly when `s = 1` and
  `c = 0`. A literal, or a binding initialized straight from one, still
  skips the test, as in 6e.
- *`q − (q div 10) × 10`, not `q mod 10`.* The values agree for `q ≥ 0`.
  The generic JIT has no `mod` bytecode, so with `mod` it would refuse the
  digit writer. As written, it compiles.
- *The run of zeros after `0.`* is `write_digits(D, n, n, n − e − 1)`.
  Positions past `D`'s end are `'0'`, so no separate loop is needed.
- *`write_uint`* is BASIC's recursive `__basic_print_uint`, unchanged.
  `digit_count` stops at `p = 10^17`, since `D < 10^17`.
- *Typing.* The helpers are marked `FullyTyped`, like BASIC's. Every
  instruction has an `i64`, `f64` or `void` hint, and each helper returns
  `i64` from one `ret`.
- *Which rows BEAM runs did not change.* The subset has no computed value
  without arithmetic: a value is a literal, a binding of one, or an `f64_*`
  result. So the same 11 literal-only rows list BEAM, and the other 27 are
  refused at compile time. The refusal now names only the five arithmetic
  ops, never `f64_class`, `f64_signbit`, `f64_digits` or `f64_exp10`. The new
  `javascript_prints_lower_on_beam_once_the_arithmetic_is_gone` replaces each
  row's arithmetic with constants and lowers every module to BEAM, the sign
  tests and the helpers included.
- *JIT.* `main`, `__js_write_number` and `__js_write_uint` contain a `call`,
  which the generic JIT has no bytecode for, so they run on the interpreter
  tier. `__js_digit_count` and `__js_write_digits` compile, and
  `execute_with_jit` compiles them eagerly. The 6e test that every row's
  `main` compiles is replaced by
  `javascript_rows_run_with_their_call_free_number_helpers_compiled_by_the_jit`,
  which pins that split and checks that the compiled tier writes the
  significant digits.
- `write_f64_js` stays registered and lowered everywhere, and the `lang_matrix`
  VM and JIT harnesses keep their sinks. They are removed in PR7e.
  `run_module` registers only `putchar`.
- `release_classes.csv` is regenerated. The classes partition the editions
  as before: es2016–es2020 and es2021–es2025.

**What PR7c-py landed, and where it diverged from the plan above.**
`python-iir-compiler` 0.4.0 emits no `write_f64_py` on the release path. A
module that prints a float carries `__py_write_float(x: f64) -> i64` and
the three shared helpers, as `__py_digit_count(D)`,
`__py_write_digits(D, n, from, to)` and `__py_write_uint(u)`, written in
the crate's `float_repr` module. Every float `print` is one
`call __py_write_float` followed by `putchar 10`. All PR7c-js precedents
hold: the digit is `q − (q div 10) × 10`, the run of zeros after `0.` is
`write_digits(D, n, n, n − e − 1)`, each helper returns `i64` from one
`ret` and is `FullyTyped`. All 138 `lang_matrix` Python rows print what
they printed before on every column that ran (native x86-64, LLVM, WASM,
JVM, VM and JIT locally: 828 cells, 372 trapping as expected), and a crate
test compares 1,248 values, each positive and negative, with vm-core's
PR6a `python_repr` and with host `python3` byte for byte.

- *No call-site sign test.* Python's `repr` prints the sign of every zero
  (`-0.0`), so the helper writes it (the `c == 0` branch above), and a
  print site is the `call` alone. Only JavaScript's `console.log` needs the
  class-and-sign test.
- *One result register.* Every `call __py_write_float` writes its unused
  `0` into the same register, `py_repr`, so a float print costs `main` no
  VM register. vm-core's frame holds at most 65,536 named registers
  (`VMFrame::MAX_FRAME_REGISTERS`); a fresh register per call would have
  shrunk the largest float program vm-core can run by a quarter.
- *Python 2 and 3.0a1 are untouched.* Their profiles (`py2`, `py30`) have
  `Floats::None`: a `FLOAT` token and a true `/` are refused, so their
  modules never print a float and never carry the helpers. Their `%.12g`
  waits for `f64_digits_prec`, as planned. Every `py-int-print` and
  `py2-int-print` module is byte-identical to before, and the release
  sweep confirms it: only the 77 `py-float-print` digests in
  `code/grammars/python/release_classes.csv` changed, and the classes
  partition the releases as before ({3.6.0, 3.12.3, 3.13.16, 3.11.17,
  3.16.0a1} and {3.5.10}).
- *The step budget is re-derived.* A print went from one VM step to up to
  700 (`-1.7976931348623157e+308`; `1.5` takes 134). The release runner's
  flat budget of `MAX_IIR_INSTRUCTIONS` (1M), sized when a print was one
  step, would have refused the 2,048-line 64 KiB program of
  `print(-1.2345678901234567e-308)` that the default frontend budgets
  accept (1,423,362 steps). The budget is now derived from the module
  run: `len(main) + 1 + (calls of __py_write_float in main) × 1,024`,
  capped at `MAX_IIR_INSTRUCTIONS × (1 + 1,024 / 4)`. It is sound for
  the compiler's output because `main` is straight-line and
  `MAX_STEPS_PER_FLOAT_PRINT` (1,024) bounds one print. The security
  review rejected the first version, a flat 257M ceiling: a hand-built
  `label L; jmp L` handed to the public `run_module` spun for about 26 s
  in a release build. Now it stops after 3 steps. A test measures the
  dearest print over the sweep and pins it between half the bound and
  the bound; another runs the largest program the default budgets accept,
  and a trusted-budget one at vm-core's register limit (one float line
  more is refused by the compiler since #18419, which sizes the trusted
  budgets to vm-core's frame: see LANG84 C5); a third hands
  `run_module` looping modules and requires the step-limit error from a
  budget of their own size.
- *Which rows BEAM runs did not change.* The five literal-only float rows
  still list all eight columns and lower on BEAM, helpers included; the 33
  others are refused at compile time naming only the five `f64_*`
  arithmetic ops. `python_float_prints_lower_on_beam_once_the_arithmetic_is_gone`
  replaces each float row's arithmetic with constants and lowers every
  module to BEAM.
- *JIT.* As for JavaScript, `main`, `__py_write_float` and
  `__py_write_uint` contain a `call` and run on the interpreter tier;
  `__py_digit_count` and `__py_write_digits` compile.
  `python_float_rows_run_with_their_call_free_float_helpers_compiled_by_the_jit`
  pins that split for every float row and checks that the compiled tier
  writes the significant digits.
- `write_f64_py` stays registered and lowered everywhere, and the
  `lang_matrix` VM and JIT harnesses keep their sinks; PR7e removes them.
  `run_module` registers only `print_i64` and `putchar`. The LANG79 pilot
  (`compile_source`, `py_print_float`) is PR7g's.

**Conformance.** PR6a's 90-value table (its Python and JavaScript
columns) stays the oracle. The PR7b
`op_conformance` cases print `f64_class`, `f64_digits` and `f64_exp10` of
each table value with `write_i64`, against expectations generated from host
`python3` (`repr` split at the digits). Each frontend's `lang_matrix` rows
then show that its helper reproduces the PR6a output byte for byte on every
column.

### Other replacements

- **`Trap.Unbound`, id 7.** The kind table's row changes its name, not its
  id. Native code passes ids, so `twig_runtime.c` changes one string.
  BEAM's reason atom, the JVM/CLR exception message and the VM's
  `VMError::Trap { kind }` all print the new name, so rows that expect
  `trap: Trap.ReferenceError` change in the same PR. The JavaScript
  frontend's `run_source` keeps recording V8's message
  (`ReferenceError: z is not defined`). That message is the compiler's
  knowledge, and the IIR never carries it. *Landed in PR7d* (below).
- **Lisp-family dynamic values (PR7f).** The registry gains the
  representation primitives only:
  - `dyn_box_int`, `dyn_unbox_int`, `dyn_tag x → i64` (the NaN-box tag
    number);
  - `dyn_pair_new`, `dyn_pair_first`, `dyn_pair_rest`, `dyn_is_pair`,
    `dyn_is_nil`;
  - `dyn_nil`, `dyn_symbol`.

  Each Lisp-family compiler emits its own module-local helpers for the
  semantic operations. `truthy` is `not (dyn_is_nil x or x is #f)`; `equal?`
  is a recursive walk over `dyn_tag`, `dyn_pair_first`/`rest` and `cmp_eq`
  on raw bits; `not`; and the exit-code coercion. A JavaScript or Python
  frontend that adopts dynamic values later writes its own truthiness the
  same way, from the same primitives.
- **Source-level builtin names** stop reaching the IIR. `iir-builtin-lowering`
  becomes a compiler-side library. The Twig, McCarthy Lisp and CAS compilers
  call it before they return the module, so `check_module_for` sees
  registry ops only. The LANG84 C7.1 clause "a pre-registry instruction
  that the registry does not gate" shrinks accordingly. (Scoped after
  PR7f-2 into PR7f-3a/-3b/-3c; see "PR7f-3 — what moving the source names
  into the frontends takes".)

**What PR7d landed, and where it diverged from the plan above.**

- `interpreter_ir::exception_kind::TRAP_REFERENCE_ERROR` is now
  `TRAP_UNBOUND` (`"Trap.Unbound"`), still the seventh entry of
  `ALL_TRAP_KINDS` and so still id 7. `"Trap.ReferenceError"` is no longer
  a kind: `is_trap_kind` and `trap_kind_id` refuse it.
- `LANGUAGE_TRAP_KINDS` and `LANGUAGE_TRAP_KIND_ID_BASE` are removed, and
  with them `is_registered_trap_kind`, which had become `is_trap_kind`
  under another name. *Divergence:* the plan named only the table. The
  function went too, so that no API is left that reads as if a second,
  language-owned set of kinds could exist. Its six callers (vm-core's
  `trap` handler, the CLR, BEAM, JVM and WASM `trap` lowerings, and the
  registry's `trap_kinds_are_registered` test) call `is_trap_kind`, which
  accepts the same set; their error messages are unchanged.
  `trap_kind_name` returns `None` for every id outside 1–7, including the
  retired 1000+ range.
- Each backend prints the kind through the shared table, so no backend
  source changed for the rename itself: the LLVM `@__iir_trap_msg.7`
  string, the JIT error slot, the JVM and CLR exception messages, the
  BEAM reason atom and the VM's `VMError::Trap { kind }` all read
  `Trap.Unbound`. Native and WASM code pass id 7, unchanged;
  `twig_runtime.c`'s `TWIG_TRAP_KINDS[6]` changes its string, and
  `runtime_trap_kind_table_matches_exception_kind` pins it (it no longer
  checks the language table, which is gone).
- javascript-iir-compiler's `REFERENCE_ERROR_TRAP` is `UNBOUND_TRAP`.
  `run_source` still reports V8's sentences
  (`ReferenceError: z is not defined`,
  `ReferenceError: Cannot access 'a' before initialization`), mapping
  `trap: Trap.Unbound` back to the message it recorded; `run_module`
  alone reports `trap: Trap.Unbound`. The two `lang_matrix` trap programs
  expect `StdoutThenTrap("1", "Trap.Unbound")` on every column.
- Kept as `ReferenceError`, because they are JavaScript-language text,
  not trap kinds: V8's messages and the compiler's comments about
  JavaScript semantics, `ReferenceError` in the JavaScript compiler's list
  of runner globals, python-iir-compiler's list of Python builtin names,
  and the Closure-compiler passes, Mosaic emitters, test262 expectations
  and `lattice-ast-to-css` text, none of which reach the IIR.
- The `es-number-log` corpus has no failing case, so no release-sweep
  module changed and `release_classes.csv` is unchanged.

**What PR7e landed, and where it diverged from the plan above.**

- *The registry.* `write_f64_py` and `write_f64_js` are gone from
  `STANDARD_OPS`, with `LANG83_PR6A` and `OpSpec::is_pr6a`. Nothing emitted
  them: both release frontends print with their own helpers since PR7c, and
  no other frontend or compiler in the repository named them. (The LANG79
  Python pilot's `py_*` builtins are separate, unregistered and PR7g's.)
- *All nine backends.* Each drops both rows from its `OP_SUPPORT` and the
  writer half of its float code, and keeps the PR6a digit core behind
  `f64_digits` / `f64_exp10`. A module that still calls a writer is refused
  at compile time on every code-generation backend (an unknown builtin) and
  fails on the VM (no such builtin), so it never compiles into a call that
  nothing defines.
  - VM: vm-core's default builtins, `FloatLayout`, `format_f64`,
    `python_repr` and `js_to_string` are removed; `shortest_digits` and the
    three query functions stay.
  - JIT: `CALL_BUILTIN_F64` (0x51) is removed and the byte stays unassigned,
    so stale bytecode naming it is an unknown opcode. A `call_builtin` of a
    float register now refuses the function like any other non-float use.
    The layout helpers' call-free functions compile, as before.
  - Native: `__twig_write_f64_py` / `_js` and the C layout leave
    `twig_runtime.c`; the x86-64 and AArch64 builtin tables drop both names.
  - LLVM / WASM: the writer halves of `lang83_f64.rs` (`@__iir_write_f64`;
    `$__iir_write_f64` and its two `putchar` helpers) are removed. The digit
    core never imported `putchar`, so the WASM module of a digit query
    imports nothing for it.
  - JVM / CLR / BEAM: `__iir_write_f64` is removed; `__iir_f64_shortest` and
    the digit and exponent queries stay. *Divergence:* BEAM also stops
    interning the writer's own imports (`lists:duplicate/2`,
    `lists:nthtail/2`, `erlang:integer_to_list/1`) and literals, and the
    shared parse's frame shrinks from 10 to 8 Y slots, the two the writer
    alone read.
- *The no-language-names test.* `op_registry::language_name_violation`
  splits a name into words, on `_`, `.` and `-` and at camelCase
  boundaries (the whole part is checked too, so `TypeScript` is caught), and
  refuses a word that is in `LANGUAGE_TOKENS` (ignoring case and trailing
  digits, so `python3` and `js2` are caught) or ends in `error` or
  `exception`. The tokens include the runtimes a writer might name instead
  of the language (`node`, `cpython`) and `ts`, `typescript`, `php`,
  `ocaml`, `clojure`, `scala`.
  `no_registry_name_or_trap_kind_names_a_language` runs it over every
  `STANDARD_OPS` name and every `exception_kind` name, and
  `the_language_name_rule_rejects_the_retired_names` pins `write_f64_py`,
  `write_f64_js`, `py_print_float`, `Trap.ReferenceError`,
  `Ruby.ZeroDivisionError` and others. vm-core's
  `default_builtins_name_no_language` covers every default builtin (through
  the new `BuiltinRegistry::names()`), and `lang-aot`'s `lang_matrix` VM and
  JIT runners and `op_conformance` runners check every builtin they register
  on every run (`GenericCirJit::builtin_names()` is new for the JIT side).
  *Divergences:* the exception-class half is a shape rule, not a list:
  any part ending in `error` or `exception` is refused, which catches
  `ReferenceError`, `NameError` and `ZeroDivisionError` and every class
  named the same way, and costs nothing, since a trap kind names a
  condition. The token list leaves out the languages whose names are
  ordinary words (`Oct`, `Nib`, `REDUCE`, `Derive`), so that a neutral op
  such as `i64_to_oct` or `vec_reduce` stays possible.
- *Harnesses.* The `write_f64_js` / `write_f64_py` sinks are gone from
  `lang_matrix`'s VM runner and both halves of its JIT runner, and from
  `op_conformance`'s. Every `lang_matrix` row prints what it printed before.
- *Conformance: the PR6a table stays the oracle.* The two writer table
  cases became four helper cases: each layout's helper, taken verbatim from
  the module its compiler produces for a one-print program, prints the
  finite rows (all nine backends; BEAM compile-checked) and, separately,
  `±Infinity` and NaN (the eight IEEE backends). Each expects the PR6a
  strings, which `float_table_matches_host_python3_and_node` still re-checks
  against host `python3` and `node`. So every value the writer tables
  covered is still checked byte for byte, in both layouts, on every column.
  The ordered-stream and computed-float cases print through the helpers too,
  and so does the PR7b linked-runtime regression case. The gate
  `pr7e_float_writers_are_gone_and_the_layouts_run_everywhere` replaces
  `pr6a_ops_are_lowered_on_every_backend`.
  - *Divergence: the JIT column.* A helper case's `main` makes a `call`,
    which the generic JIT has no bytecode for, so the runner now requires
    every **call-free** function to be JIT-compiled (`main` for every other
    case, the digit counter and digit writer for a helper case) and, when
    the output holds a digit, that a compiled function actually ran (its
    `exec_count`).
  - *Divergence: PR6c.* The IEEE cases printed their results with
    `write_f64_js`. They now print `class digits exp10` and the sign bit
    with `write_i64` (`-Infinity` is `2 0 0 1`, `-0` is `0 0 0 1`), which
    keeps their `main` call-free, so the JIT column still runs the IEEE ops
    as compiled bytecode. The backends' own PR6c tests do the same.
- *Frontend oracles.* The JavaScript and Python crates compared their
  helpers, over 1,200 and 1,248 values, with vm-core's `format_f64` /
  `python_repr`. Each now carries the layout as a small Rust oracle over
  `vm_core::float_format::shortest_digits`, pinned to host `node` /
  `python3` strings.
- *No IIR changed.* No frontend's output changed, so no IIR digest and no
  `release_classes.csv` changed.
- Only `interpreter-ir` is in `twig-vm`'s dependency graph (`cargo tree -p
  twig-vm -i <crate>`); vm-core, jit-core and the backends are not, despite
  the note below. The local Miri script applies because of
  `interpreter-ir`.

**What PR7f-1 landed, and where it diverged from the plan above.**

PR7f is split into three PRs, stacked: PR7f-1 renames and registers the
representation primitives (no IIR a frontend produces changes, no output
changes), PR7f-2 moves the language-semantic runtime calls into
compiler-emitted helpers, and PR7f-3 moves the source-name translation into
the frontends.

- *The registry.* A new family, `OpFamily::Dynamic`, holds ten Builtins
  (`introduced_by: "LANG83 PR7f"`):

  | Builtin | Operands → result | Meaning |
  | --- | --- | --- |
  | `dyn_box_int` | `i64` → dyn | an integer (`|n| < 2^60`) as a dynamic value, `n << 3` |
  | `dyn_unbox_int` | dyn → `i64` | a dynamic integer's value, arithmetic `>> 3` |
  | `dyn_tag` | dyn → `i64` | the low three bits: 0 integer, 1 nil, 2 symbol, 3 false, 5 true, 7 pair |
  | `dyn_pair_new` | dyn, dyn → dyn | a fresh, garbage-collected pair |
  | `dyn_pair_first` / `dyn_pair_rest` | dyn → dyn | a pair's fields; a non-pair stops the program (see below) |
  | `dyn_is_pair` / `dyn_is_nil` | dyn → dyn | the pair and nil tests, as the dynamic booleans (words 5 and 3) |
  | `dyn_nil` | → dyn | nil (the word 1) |
  | `dyn_symbol` | literal → dyn | the symbol a name denotes |

  `dyn_box_int` and `dyn_unbox_int` keep their names (they were already
  neutral); `dyn_tag` is new. The operand type `"dyn"` is new.
  *Divergence:* all ten are **Builtins**, not Ops. Every backend that lowers
  them does so as a call into the tagged-word runtime, through the builtin
  table it already has. Their names start with `dyn_`, a dispatch prefix, so
  they join `GRANDFATHERED_PREFIXED_NAMES`. The native backends' `dyn_` arm
  (call `__dyn_<name>`) *is* their lowering, and it fires only for a name in
  the backend's builtin table, so an unregistered `dyn_` name is still
  refused (`dyn_new` is still a name-rule violation).
- *A non-pair stops the program* (follow-up to PR7f-2). `dyn_pair_first` /
  `dyn_pair_rest` of a word that is not a pair never reads through it. The
  VM's `field_load` and `dynval-runtime`'s `car` return a `TypeError`; the
  `extern "C"` functions in `dynval-runtime` panic; and `dynval_runtime.c` — which
  read the cell at `word & ~7` unconditionally until this change, so Twig's
  `(car 1000000)` read the 8 bytes at address 8000000 on LLVM and native —
  checks for the pair tag `0b111`, flushes stdout, prints
  `dyn_pair_first: argument with tag 0 (int) is not a pair` on stderr and
  aborts. The message names the word's tag and kind, never the word, so no
  heap address reaches stderr; `dynval-runtime`'s panic uses the same words.
  If `abort` returns — a program-defined `abort` replaced libc's, possible on
  LLVM before #18416 — a trap instruction (`__builtin_trap`, or `__fastfail`
  on MSVC) still ends the process; `abort` is called through a `volatile`
  pointer so the compiler cannot delete that trap as unreachable. The
  op's traps list stays empty: a type error is not one of the closed
  `Trap.*` kinds, so it is not catchable, and `lang_matrix`'s
  `twig_car_and_cdr_of_a_non_pair_fail_closed_on_every_column` pins the
  agreement (LLVM, native x86-64, VM, JIT, JVM). A heap-tagged word that is
  some other heap object is still read as a pair by the C runtime; that is a
  type confusion inside a live GC block, not a wild read, and telling the
  kinds apart there needs `__gc_kind_of`, a heap walk. `lang_aot::jit_lisp`'s
  McCarthy callbacks used to answer nil for `car` of a non-pair; they now
  fail on both JIT tiers (#18417). The interpreter tier returns a
  `VMError::TypeError`. The compiled tier records the refusal in the JIT's
  error slot, and `GenericCirJit` stops after the call. Both use the same
  tag-only text.
- *Renamed everywhere they are lowered or handled.* `iir-builtin-lowering`'s
  native runtime-call path (`heap.rs`'s `RUNTIME_RENAMES`, `dyn_repr.rs`,
  `list_ops.rs`, `closure_heap.rs`, `dynamic_arith.rs`); the x86-64 and
  AArch64 `V1_BUILTINS`; iir-to-llvm's `DYN_BUILTINS`; `dynval_runtime.c`
  (`__dyn_cons` … → `__dyn_pair_new` …, `__dyn_make_symbol` →
  `__dyn_symbol`, and the new `__dyn_tag`); the `dynval-runtime` crate's
  `extern "C"` functions and its `LispyBinding` names (`make_nil` /
  `make_symbol` → `dyn_nil` / `dyn_symbol`, which twig-vm resolves);
  `lang_aot::jit_lisp`'s callbacks; and the tests that name any of them.
  `lower_dyn_repr` boxes an integer atom flowing into `dyn_tag` (so `dyn_tag
  5` is 0, not the `#t` tag of the raw word 5) without treating its integer
  result as tagged.
- *Support is honest.* Native x86-64 and AArch64 and LLVM, the three
  backends that link `dynval_runtime.c`, lower all but `dyn_symbol`.
  `dyn_symbol` is refused there (`SYMBOLS_ARE_INTERNED_CONSTANTS`): a symbol
  reaches them as `const Var(name) : symbol`, which `intern_symbols` turns
  into a tagged immediate, and nothing lowers a symbol built at run time.
  WASM, JVM, CLR, BEAM, the VM and the JIT refuse all ten
  (`NO_TAGGED_WORD_RUNTIME`): they hold dynamic values structurally
  (`alloc` / `field_*` / `is_null`, then a GC struct, an object, an Erlang
  term or a `vm-core` heap cell), and none links the tagged-word runtime.
  The JIT's `CALL_BUILTIN` would run a registered handler, but the LANG83
  harnesses register none for these; `jit_lisp`'s McCarthy embedding does,
  and it is not the JIT column. vm-core's `every_standard_op_is_executed`
  pins that `Dynamic` is the one family the VM refuses.
  *Update (#18470):* the VM now lowers the five primitives that read or make
  a value's kind — `dyn_tag`, `dyn_is_nil`, `dyn_is_pair`, `dyn_nil`,
  `dyn_symbol` — as default builtins over its own `Value` kinds (nil is
  `Null`, a symbol the new `Value::Symbol`, `dyn_symbol` takes the name and
  interns it), and still refuses `dyn_box_int`, `dyn_unbox_int` and
  `dyn_pair_new` / `_first` / `_rest`, because its cells are built with
  `alloc` / `field_*`. `the_vm_lowers_exactly_five_dynamic_primitives` pins
  the split; `op_conformance`'s `dyn_symbol` case now runs on the VM. The JIT
  column still refuses all ten.
- *Nothing a frontend emits changed.* Twig, McCarthy Lisp and the CAS
  frontends still emit `cons` / `car` / `null?` …, which pass
  `check_module_for` ungated and are renamed to the registered names by
  the tagged-word pipelines afterwards (PR7f-3 moves that translation into
  the frontends). So no IIR digest and no `lang_matrix` row changed.
- *Conformance.* One case runs every primitive but `dyn_symbol` — a pair of
  two boxed integers taken apart, the tags of a pair, an integer and nil,
  the nil and pair tests on a pair, nil and an integer, and a two-element
  list — and prints each result; it runs on LLVM and native x86-64. A second
  case is refused everywhere (`dyn_symbol`). The gate
  `pr7f_dynamic_values_run_on_the_tagged_word_backends` pins the support
  matrix and checks that WASM, JVM, CLR, BEAM, the VM and the JIT refuse the
  case with `UnsupportedOps` before any pass. `dynval_runtime_golden`'s
  `c_tag_of_every_kind_matches_rust` pins `__dyn_tag` against the Rust tag
  constants.
- *Not yet neutral:* the frontends' nil literal is typed `ref<LispyPair>`,
  a Lisp word in a type hint. Type names are outside the name rule, which
  covers registry ops, builtins and trap kinds; it is noted here for a
  later pass.

**What PR7f-2 landed, and where it diverged from the plan above.**

- *The rules are compiler-emitted IIR.* `iir-builtin-lowering`'s new
  `lisp_semantics` module writes Lisp's four value rules over the PR7f-1
  primitives:

  | Rule | Emitted as | Built from |
  | --- | --- | --- |
  | truthiness (false iff the word is nil or `#f`) | inline, 5 instructions: `(x ≠ 3) × (x ≠ 1)` over the whole word | `const`, `cmp_ne` (typed `i64`), `mul` |
  | `not` | inline, 4 more: `5 − 2 × truthy` (the words of `#t` / `#f`) | the above, `sub` |
  | `equal?` | `__lisp_equal(a, b)`, a recursive module function | `dyn_tag`, `dyn_pair_first`, `dyn_pair_rest`, `cmp_eq` on the words, `call` |
  | exit code | `__lisp_exit_code(x)`, a module function | `dyn_tag`, `dyn_unbox_int`, `cmp_eq`, `mov` |

  `lower_dyn_repr` (the tagged-word pass the native, LLVM and McCarthy-JIT
  pipelines run) marks each use with a `call` of the rule's name while it
  classifies registers — exactly where it emitted `dyn_truthy` /
  `dyn_not` / `dyn_equal` / `dyn_to_exit_code` before — then expands the two
  inline rules and appends the two functions a module calls, once each.
  `equal?` is no longer renamed by `lower_heap_builtins_runtime`; it keeps its
  name (retyped `ref<any>`) for `lower_dyn_repr`. The helpers are appended
  after the pass's analysis, and a module that already holds them has them
  set aside while it is classified, so the pass never boxes their constants.
- *Divergence: two rules are inline, not helper functions.* A probe of
  `JITCore::is_compiled` over the McCarthy JIT test programs showed that a
  `call` of a helper sends its caller to the interpreter tier (the generic
  JIT has no `call` bytecode): `main` of `(ATOM 7)` and the lambda of
  `((LAMBDA (X) (ATOM X)) 7)` had compiled before. Inline, every instruction
  typed `i64`, they still compile. `equal?` must recurse, so `main` of
  `(EQ 7 7)` / `(EQ 7 8)` and the lambda of `((LAMBDA (X Y) (EQ X Y)) 3 3)`
  now run on the interpreter tier — the only change in the compiled set,
  with the same results. The exit-code switch applies only to a `call`'s
  result, so its caller already contained a call. The helper functions
  contain `jmp`/`label`, so they are `PartiallyTyped` and run on the
  interpreter tier too.
- *Removed everywhere.* `__dyn_truthy`, `__dyn_not`, `__dyn_equal` and
  `__dyn_to_exit_code` leave `dynval_runtime.c` (and its golden test); the
  four rows leave the x86-64 and AArch64 `V1_BUILTINS` and iir-to-llvm's
  `DYN_BUILTINS`, so a module that still calls one is refused at compile
  time; `jit_lisp` drops its four callbacks and registers `dyn_tag` and
  `dyn_is_nil` instead; `lang-aot`'s narrowing evidence lists drop them.
  None of the four was a registry entry, so no `op_support` row changed.
- *Names and linkage.* The helpers are `__lisp_equal` and
  `__lisp_exit_code`, the Lisp lowering's own namespace: no linked runtime
  exports `__lisp_*` (the runtimes use `__twig_*`, `__dyn_*`, `__gc_*`, the
  LLVM float helpers `__iir_*`), so no runtime symbol can be bound in their
  place. `helper_names_avoid_runtime_namespaces` pins that.
- *Typing.* Helper parameters and the pair fields they read are `ref<any>`,
  so the precise collector treats them as roots; a native function entry
  polls a safepoint, and a compacting collection there must relocate the
  pairs `__lisp_equal` walks. The atom comparison is typed `i64`: a
  `ref<any>`-typed `cmp_eq` was accepted by LLVM but refused by the native
  x86-64 backend (a comparison's hint is its operand type).
- *Step budgets.* The runners that execute this IIR are the native and LLVM
  executables (no budget), `jit_lisp`'s JIT (fuel counts backward jumps; the
  rules add none) and its vm-core interpreter tier (no instruction cap). The
  `lang_matrix` VM and JIT columns run Lisp-family programs through the
  structural lowering, which this PR does not touch. So no budget changed.
- *Tests.* `lisp_semantics` runs the four rules on a reference machine over
  every kind of value — integers (0 included), nil, `#t`, `#f`, symbols,
  pairs equal in structure but not identity, nested lists — against the
  rules stated independently. `op_conformance`'s new case prints the four
  rules over the same kinds of value on LLVM and native x86-64, and
  `pr7f2_lisp_rules_are_module_code_over_the_primitives` checks its expected
  output against `dynval-runtime`'s Rust `LispyValue` (`is_truthy`,
  `builtins::not`, `builtins::equal_p`), the twin of the removed C, and that
  the LLVM module defines the helpers and references no removed runtime
  rule. Every `lang_matrix` row and every McCarthy LLVM / native / JIT test
  prints what it printed before.
- *Security review: truthiness reads the whole word.* The first draft
  tested `dyn_tag x` (`(tag ≠ 3) × (tag ≠ 1)`). That is not the rule the
  removed `__dyn_truthy` (or the generic JIT's `is_truthy`) applied: only
  the *words* 1 and 3 are false, and a malformed word with their tag — a
  raw 9, 11, 17, 19, which Twig produces by passing an unboxed parameter
  into `dyn_pair_new` — is true. `(define (f n) (if (car (cons n (list)))
  1 2)) (f 9)` exited 1 before PR7f-2 and 2 with the draft on LLVM and
  native x86-64. Truthiness now compares the word itself (`cmp_ne x, 3`,
  `cmp_ne x, 1`, typed `i64`); `lang_matrix`'s
  `twig_truthiness_of_a_raw_word_matches_the_runtime_rule_it_replaced`
  pins the old exit codes.
- *Security review: compiler-reserved names.* The pass recognises its
  markers and helpers by name, and Twig's identifiers can spell them:
  `(define (__lisp_equal a b) 42)` stood in for `equal?`, and
  `(define (__lisp_not x) 0) (__lisp_not 5)` was expanded as Lisp's `not`.
  Two layers now refuse it. `lisp_semantics::check_reserved_names` (run
  first by `lower_dyn_repr`, which now returns `Result`) refuses a module
  that defines or calls one of the four names it recognises (`__lisp_truthy`,
  `__lisp_not`, `__lisp_equal`, `__lisp_exit_code`), unless the function is
  exactly the helper the pass emits (so a lowered module lowers again).
  Only those four: the pass runs on Nib's and ALGOL's modules too, where a
  function merely prefixed `__lisp_` collides with nothing. The Twig
  frontend reserves the `__lisp_` and `__dyn_` prefixes for every name it
  reads, with a source position; McCarthy's atoms are upper-case and cannot
  spell either. `__dyn_` has the same exposure — `length` binds to an
  existing `__dyn_list_length`, closures to an existing
  `__dyn_call_closure`, and `__dyn_pair_new` … are runtime symbols — and is
  closed at the Twig frontend. *Follow-up (landed):* the list and closure
  passes now refuse a module that holds a different function under one of
  their helpers' names (`helper_names::HelperNameError`, plumbed like
  `ReservedNameError`). A second review found two more shadowing routes, also
  closed. First, `twig-aot`'s link step patched a runtime call to a program
  function of the same name: `(define (__twig_print_i64 n) 0)` swallowed
  `print`. It now refuses a function named like a runtime symbol, or two
  functions of one name. Second, a program could define `__lambda_0`, the
  name of a lifted lambda. Twig now also reserves `__lambda_` and `__twig_`.
  A third review extended this to *registers*. A Twig parameter or `let` name
  is an IIR register, and the compiler's temporaries (`_n1`, `_else1`, …)
  and the passes' (`__aot_str{n}_len`, `__clo_*`, …) live in the same
  function: `(let ((_n2 40)) (+ _n2 2))` computed 4. Fixes:
  - Twig reserves the whole `__` namespace.
  - Its temporaries and labels are `__t{n}_{what}` / `__l{n}_{what}`. An
    unspellable character was ruled out because LLVM already uses `.` in its
    derived names (`%x.slot`).
  - `closure_heap` picks temporaries the function does not already use.
  - `twig-aot` refuses a module that already uses a register beginning
    `__aot_`.
  - `twig-aot`'s `__dyn_*` check fails closed, through an allowlist of the
    pass helpers (`PASS_GENERATED_DYN_HELPERS`), and `lang-aot`'s LLVM path
    runs the same check, so `__gc_alloc_kind` and friends are refused there
    too.
  - `claim_helper_name` refuses if *any* function under the helper's name
    differs from the helper.
- *Not moved yet.* The managed backends (WASM, JVM, CLR, BEAM) still lower
  the source-level `pair?`, `not` and `equal?` builtins in their own code
  (their value model is structural, and `lower_dyn_repr_structural` leaves
  those names for them). That is PR7f-3's "source-level builtin names".

**PR7f-3 — what moving the source names into the frontends takes.**

The plan above says `iir-builtin-lowering` "becomes a compiler-side library"
that Twig, McCarthy Lisp and the CAS compilers call before returning the
module. Surveying the code after PR7f-2 shows that the library is not one
translation but several **target-specific** ones, and that the source names
are read by more consumers than the backends. Moving the call into the
frontends therefore needs the work below first; it is split into its own
PRs rather than landed as one.

*Who reads the source names today.*

| Consumer | Reads | Value model |
| --- | --- | --- |
| `lang-aot` LLVM, `twig-aot` native (x86-64 / AArch64), `jit_lisp` | `cons` `car` `cdr` `pair?` `null?` `equal?` `not` `+` … via `lower_heap_builtins_runtime`, `lower_dynamic_arith`, `lower_dyn_repr` | tagged word, `dynval_runtime.c` |
| `lang-aot` WASM / JVM / CLR / BEAM | the same names via `lower_heap_builtins` (`alloc` / `field_*` / `is_null`), `lower_dyn_repr_structural` (`box` → `i31ref` / object); `pair?`, `not`, `equal?` reach the backend, which lowers them itself (`iir-to-wasm` `lower.rs`, `iir-to-jvm-class-file` `lower.rs`, `iir-to-cil-bytecode` `il_text.rs`, `iir-to-beam`) | structural: GC struct / object / Erlang term; booleans are machine `i32`, nil is a null reference, a symbol is an interned `i31` indistinguishable from an integer |
| `lang_matrix` VM and JIT columns | `lower_heap_builtins` in the harness, then (#18470, Twig modules) `vm_lisp::lower_lisp_for_vm`, which turns `null?` / `pair?` / `not` / `number?` / `symbol?` / `boolean?` / `list?`, a branch's truthiness and the dynamic division names into IIR over `dyn_tag` / `dyn_is_nil` / `dyn_is_pair` / `dyn_nil` / `dyn_symbol`; `intern_symbols_structural` for other languages | structural (`vm-core` heap cells); nil, booleans and symbols are kinds of their own |
| `twig-vm` | `call_builtin "+" / "cons" / …` resolved by `dynval-runtime`'s `LispyBinding` (about 50 names, the TW00 / LANG47 / LANG52 surface) | `LispyValue` |
| `mccarthy-lisp-vm`, `macsyma-vm`, `maple-vm`, `axiom-vm`, `derive-vm`, `reduce-vm`, `wolfram-vm` (maxima has no VM of its own) | their own `resolve_builtin` tables over the source names (`+` → `dynval_runtime::builtins::add`, `cons`, …) | `LispyValue` |

*Why it is not a move.*

1. **The translation is per target.** `cons` becomes a `dyn_pair_new`
   runtime call on the tagged-word backends and `alloc` + two `field_store`s
   on the structural ones; an integer atom is boxed by `n << 3` in one and by
   `box` → `i31ref` in the other, and the two passes decide *which* atoms to
   box with different rules (a use-site rule over `dyn_*` arguments, and a
   cons-field rule). A frontend that emits registry ops only must emit one
   form, so every backend has to lower the *registry* form.
2. **The structural backends cannot lower the primitives as defined.** PR7f-1
   declares WASM, JVM, CLR, BEAM, the VM and the JIT `Refused` for all ten.
   To accept a module that uses them they need: `dyn_pair_*` / `dyn_is_*` /
   `dyn_nil` lowered onto their object model (feasible, it is what
   `lower_heap_builtins` does today, moved behind `op_support`); and
   `dyn_tag`, which `__lisp_equal` and `__lisp_exit_code` use, answering
   the six tag numbers — which needs a symbol representation distinct from
   an integer (today both are `i31ref`) and booleans that are dynamic values
   rather than machine `i32`s. PR7f-2's truthiness and `not` do not use
   `dyn_tag`: they compare the whole word against the `#f` and nil words
   (3 and 1), so on a managed object model they need `#f` and nil to be
   values an `i64`-typed `cmp_ne` can tell apart from every other value. That is a change to the managed value model, with CLR and BEAM
   executable only in CI.
3. **Eight interpreters consume the names.** `twig-vm` and the seven
   `*-vm` crates execute the frontends' IIR directly. Each must accept the
   registry primitives (and `box` / `unbox` / typed arithmetic for dynamic
   `+`) before its frontend stops emitting the source names, or the
   frontend's own end-to-end tests break.
4. **`+` is not always integer arithmetic.** In the CAS VMs `+` is
   `dynval_runtime::builtins::add` today, but the CAS languages build
   unevaluated symbolic expressions with `cons`; their frontends would have
   to decide, statically or with an emitted helper, where integer arithmetic
   ends and expression building begins.

*Proposed sequence* (each keeps every `lang_matrix` row byte-identical):

- **PR7f-3a** — the structural backends lower the ten primitives on their
  object model and declare them `Lowered` (moving `lower_heap_builtins`'s
  job behind `op_support`); the managed symbol becomes distinguishable from
  an integer and booleans become dynamic values, so `dyn_tag`,
  `__lisp_equal` and `__lisp_exit_code` run there, and `#f` and nil get
  representations the whole-word truthiness comparison can recognise; `pair?` / `not` / `equal?` leave the four
  backends' own lowering.
- **PR7f-3b** — `vm-core` lowers the primitives (the VM and JIT columns
  stop needing the harness's structural pass), and `twig-vm` and the seven
  `*-vm` interpreters accept the registry names beside the source names.
  *Partly landed (#18470):* `vm-core` lowers the five kind primitives, and
  the VM column's Twig rules are written over them by
  `iir-builtin-lowering::vm_lisp` (truthiness as `(dyn_tag c | 2) ≠ 3`; `not`,
  the type predicates and `list?` inline), so no Lisp rule is a VM builtin.
  The pair primitives, the structural pass's removal and the other
  interpreters remain. `vm-core` still registers the source names `+` `-`
  `*` `<` `<=` `>` `>=` `=` `equal?` `pair?` from before; the Twig VM path no
  longer calls `pair?` (it calls `dyn_is_pair`), and removing the rest is
  this step's job.
- **PR7f-3c** — Twig, McCarthy Lisp and the seven CAS compilers call the
  translation library (`lower_heap_builtins_runtime`'s renames,
  `lower_dynamic_arith`, the boxing decision and `lisp_semantics`) before
  returning the module, `check_module_for` sees registry ops only, the
  interpreters drop the source names, and LANG84 C7.1's pre-registry
  allowance shrinks to control flow, calls and memory.

### Migration, as a PR sequence

Each PR keeps main green on all nine columns. None removes an op while
anything still emits it.

1. **PR7a — this spec** (and the LANG84 principle statement).
2. **PR7b — the three ops on every backend.** `f64_class`, `f64_digits`
   and `f64_exp10` are registered (`introduced_by: "LANG83 PR7b"`) and
   lowered on all nine. Each backend's PR6a core is refactored so that
   `write_f64_*` and the new ops share it; the output is unchanged.
   `op_conformance` gains the class/digits/exponent tables. JIT: the
   three bytecodes. CLR and BEAM are structural locally and executed in
   CI, as in PR6a. *Landed;* see "What PR7b landed" under "The neutral
   float primitives".
3. **PR7c-js — javascript-iir-compiler emits its helper.** `console.log`
   calls the helper; the `-0` test becomes the class test; BEAM accepts
   computed values. All 38 `lang_matrix` JavaScript rows stay
   byte-identical. BEAM still refuses only `f64_*` arithmetic, but a
   `console.log` of a computed value no longer needs `f64_add` for its sign. `release_classes.csv` is regenerated, since the IIR
   changes. *Landed;* see "What PR7c-js landed" under "The layouts, as
   compiler-emitted helpers".
4. **PR7c-py — python-iir-compiler does the same** on the release path.
   Its `lang_matrix` rows stay byte-identical. *Landed;* see "What
   PR7c-py landed" under "The layouts, as compiler-emitted helpers".
5. **PR7d — `Trap.ReferenceError` → `Trap.Unbound`, and retire
   `LANGUAGE_TRAP_KINDS`.** The kind keeps id 7. It lands before PR7e,
   because PR7e's test rejects the old name. *Landed;* see "What PR7d
   landed" under "Other replacements".
6. **PR7e — remove `write_f64_py` and `write_f64_js`** from the registry,
   all nine backends, `twig_runtime.c`, vm-core's default builtins, the
   lang-aot and `lang_matrix` harness sinks, and jit-core's
   `CALL_BUILTIN_F64` if nothing else uses it. Add the
   **no-language-names test** to `op_registry`: every `STANDARD_OPS` name,
   every vm-core default builtin, every lang-aot harness builtin and every
   `exception_kind` name is split into words (on `_` and `.`; as landed,
   also `-` and camelCase boundaries), and no word may be a
   language token (`py`, `python`, `js`, `javascript`, `ecma`, `rb`,
   `ruby`, `pl`, `perl`, `lisp`, `scheme`, `twig`, `basic`, `algol`,
   `cobol`, `fortran`, …) or a known language exception class
   (`ReferenceError`, `NameError`, `ZeroDivisionError`). Rewrite PR6a's
   section as history and point it here. The Lisp-vocabulary `dyn_*`
   names are unregistered until PR7f, so the test covers them when PR7f
   registers them under their new names. *Landed;* see "What PR7e landed"
   under "Other replacements".
7. **PR7f — Lisp-family neutrality.** Register the representation
   primitives, rename the Lisp-vocabulary `dyn_*`, and move
   truthiness/`equal?`/`not`/exit-code into compiler helpers. Move
   `iir-builtin-lowering` behind the Twig, McCarthy Lisp and CAS
   frontends. This is the largest slice. It may split per frontend; the
   McCarthy Lisp and CAS compilers are smaller than Twig. Twig's
   `twig-aot` native runtime and lispy-runtime rename their symbols
   together. *Split in three:*
   - **PR7f-1** — register the ten `Dynamic` primitives and rename the
     Lisp-vocabulary ones everywhere they are lowered (the native
     runtime and `dynval-runtime` together). *Landed;* see "What PR7f-1
     landed" under "Other replacements".
   - **PR7f-2** — the language-semantic runtime calls (`dyn_truthy`,
     `dyn_equal`, `dyn_not`, `dyn_to_exit_code`) become compiler-emitted
     IIR built from the primitives. *Landed;* see "What PR7f-2 landed".
   - **PR7f-3** — the source-name translation moves into the frontends.
     *Scoped, not landed:* it needs the structural backends, `vm-core`
     and eight interpreters to lower the primitives first; see "PR7f-3 —
     what moving the source names into the frontends takes" for the
     inventory and the PR7f-3a / -3b / -3c sequence.
8. **PR7g — retire the LANG79 Python pilot builtins** (`py_*`) by putting
   `compile_source` on the release path.
9. **PR7h — register `getchar`, `input_i64`, `input_more`, `input_str`**
   with honest `op_support`.

PR7b–PR7e touch `interpreter-ir`, which `twig-vm` depends on, so each runs
the local Miri script per CLAUDE.md. (`iir-to-*`, `jit-core` and `vm-core`
are not in `twig-vm`'s graph.) PR7f-1 touches `interpreter-ir`,
`dynval-runtime`, `twig-ir-compiler` and `twig-vm` itself, all in the graph
(`cargo tree -p twig-vm -i <crate>`), so the script applies. PR7f-2 touches
none of them: `iir-builtin-lowering`, `lang-aot`, `twig-aot`, the native and
LLVM backends are not in `twig-vm`'s graph.

## What PR1a deliberately does not do

- No backend lowers a PR1b op; all nine declare them `Refused`. (PR1b lowers
  all four everywhere.)
- `lang_matrix`'s `RunResult::Trapped` stays data-less; only the conformance
  runner carries stdout through a trap.
- The matrix runners are not moved into `tests/common/`; `op_conformance.rs`
  has its own compact IIR-level runners for the columns it executes (WASM, VM,
  JIT in-process; LLVM and native when the toolchain exists; PR1b adds the
  JVM). CLR and BEAM are compile-checked there.
- The older builtin tables are checked against `OP_SUPPORT`, not yet derived
  from it.
