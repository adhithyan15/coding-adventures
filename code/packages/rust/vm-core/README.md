# vm-core

**Generic register interpreter for InterpreterIR** — the execution engine for the LANG pipeline.

`vm-core` takes an `IIRModule` produced by any language frontend and runs it in a
register VM.  It is the interpreter tier: it warms up while `jit-core` profiles
and specialises hot functions.

---

## Position in the stack

```
IIRModule  (from any frontend)
  → vm-core  ← this crate  (interprets, profiles)
  → jit-core (specialises hot fns → CIRInstr)
  → Backend  (WASM / JVM / CIL / …)
```

---

## Quick start

```rust
use vm_core::core::VMCore;
use vm_core::value::Value;
use interpreter_ir::{IIRModule, IIRFunction, IIRInstr, Operand};

// Build "add(a, b) -> a + b"
let fn_ = IIRFunction::new(
    "add",
    vec![("a".into(), "u8".into()), ("b".into(), "u8".into())],
    "u8",
    vec![
        IIRInstr::new("add", Some("r".into()),
            vec![Operand::Var("a".into()), Operand::Var("b".into())], "u8"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "u8"),
    ],
);
let mut module = IIRModule::new("calc", "tetrad");
module.add_or_replace(fn_);

let mut vm = VMCore::new();
let result = vm.execute(&mut module, "add", &[Value::Int(10), Value::Int(32)]).unwrap();
assert_eq!(result, Some(Value::Int(42)));
```

---

## Core components

### `Value` — the register type

```rust
pub enum Value { Int(i64), Float(f64), Bool(bool), Str(Arc<[u8]>), HeapRef(gc_core::HeapRef), Symbol(u32), Null }
```

A `Str` is bytes, not UTF-8 text (LANG83 PR5b): build one with `Value::str(…)`
from `&str`, `String`, `&[u8]` or `Vec<u8>`, read it with `as_bytes()`, and use
`as_str()` only when you want UTF-8 text (it answers `None` otherwise).
`str_slice "é", 1, 2` is the one-byte string `A9`, and the lowered `print_str`
writes the bytes unchanged.

`iir_type_name()` maps a `Value` to its IIR type string, with range-aware
integer classification (`0–255 → "u8"`, `0–65535 → "u16"`, etc.).

The standard dispatch covers the shared IIR: `const`/`mov`, arithmetic
(`add`/`sub`/`mul`/`div`/`mod`/`neg`), bitwise (`and`/`or`/`xor`/`not`/`shl`/`shr`),
all `cmp_*`, control flow (`label`/`jmp`/`jmp_if_*`/`ret`), registers
(`load_reg`/`store_reg`), the flat memory ops (`load_mem`/`store_mem`), the **byte-tape
ops** (`alloc_bytes`/`load_byte`/`store_byte` — a cell is `memory[base+idx]`, `store_byte`
masks to a byte; this is how Brainfuck runs on the VM, v0.4.0), `call`/`call_builtin`, and
`io_*`. Because dispatch is over the shared IIR, **any** frontend that lowers to it runs
here unchanged — the matrix's six scalar languages all share this one interpreter
(LANG-MATRIX Phase V).

The default dynamic builtin registry includes arithmetic (`+`, `-`, `*`),
ordering (`<`, `<=`, `>`, `>=`), equality (`=`), the lisp-family equality
spelling (`equal?`), and the pair test (`pair?`).

These are what a dynamically-typed frontend leaves in the IIR when it cannot
prove an operand's type. Twig's `(define (f x) (if (< x 0) 42 7))` has an
untyped `x`, so it compiles to `call_builtin "<", x, 0`, and before #18463 the
VM stopped there with `UnknownOpcode("builtin \"<\"")`. The rules follow
`twig-vm`:

| Builtin | Two `Int`s | Two `Float`s | Anything else |
|---------|-----------|--------------|---------------|
| `+` `-` `*` | wrapping `i64` result | `f64` result | `TypeError` |
| `<` `<=` `>` `>=` | signed compare → `Bool` | IEEE compare → `Bool` (`NaN` is never ordered) | `TypeError` (a `Bool` is not a number here) |

`pair?` answers `#t` for a live heap cell (a non-null `HeapRef`, which is what
the structural lowering makes of `cons`) and `#f` for nil and every atom.

```rust
use vm_core::builtins::BuiltinRegistry;
use vm_core::value::Value;

let reg = BuiltinRegistry::new();
assert_eq!(reg.call("<", &[Value::Int(-5), Value::Int(0)]).unwrap(), Value::Bool(true));
assert!(reg.call("<", &[Value::str("a"), Value::Int(1)]).is_err());
assert_eq!(reg.call("pair?", &[Value::Int(42)]).unwrap(), Value::Bool(false));
```

### Dynamic values: nil, booleans and symbols (#18470, #18493)

A dynamically-typed program needs every value to say what *kind* it is.
Until #18470 two kinds borrowed `Int`'s spelling here: nil was `Int(0)` (so
`(null? 0)` was `#t`) and a symbol was `Int(2^29 + id)` (so `'a` equalled
536870912). Now nil is `Value::Null` and a symbol is the new
`Value::Symbol(id)`, which has no numeric view.

The VM lowers five of the LANG83 PR7f `Dynamic` primitives over those kinds:

| Builtin | Result |
|---------|--------|
| `dyn_tag x` | `Int`: 0 integer, 1 nil, 2 symbol, 3 `#f`, 5 `#t`, 7 pair (non-null `HeapRef`); −1 for a `Float` or `Str` |
| `dyn_is_nil x` | `Bool`: `Null` or a null `HeapRef` — never `Int(0)` |
| `dyn_is_pair x` | `Bool`: the `pair?` answer |
| `dyn_nil` | `Null` |
| `dyn_symbol "name"` | `Symbol(id)`, one id per name for the registry's life (at most 2^20 names, 4 KiB per name, 16 MiB in all; past a cap it fails closed) |

No language's *rule* is a builtin. Twig's truthiness (only `#f` and nil are
false, so `0` is true), `not`, `number?`, `symbol?`, `boolean?` and `list?`
are written by its compiler as IIR over these five
(`iir-builtin-lowering::vm_lisp`), as LANG83 PR7 requires; `Value::is_truthy`
stays the machine's branch rule.

```rust
use vm_core::builtins::BuiltinRegistry;
use vm_core::value::Value;

let reg = BuiltinRegistry::new();
let a = reg.call("dyn_symbol", &[Value::str("a")]).unwrap();
assert_eq!(reg.call("dyn_tag", &[a]).unwrap(), Value::Int(2));
assert_eq!(reg.call("dyn_tag", &[Value::Int(0)]).unwrap(), Value::Int(0)); // 0 is not nil
assert_eq!(reg.call("dyn_is_nil", &[Value::Null]).unwrap(), Value::Bool(true));
```

Integer arithmetic, bitwise, and shift results are **masked to the width named by
the instruction's `type_hint`** (`u4`→`& 0xF`, `u8`→`& 0xFF`, `u16`, `u32`), so a
`u8`-typed `add` of `200 + 100` wraps to `44` and `~x` on a `u8` flips 8 bits
(LANG-FULL E2). Hints of `i64`/`u64`/`any` keep full machine width. This is the
register-arithmetic analogue of the byte-tape `store_byte` mask, on top of the
whole-module `with_u8_wrap()` flag below.

**Floating-point (`f64`, LANG-FULL E3).** `add`/`sub`/`mul`/`div`/`neg` and the
ordered comparisons take a float track when an op is `f64`/`f32`-typed or has a
`Value::Float` operand — computing in `f64` and yielding a `Value::Float` (never
width-masked). Float division is IEEE-754 (`x / 0.0` → `±inf`, matching the
code-gen backends' `fdiv`, not a trap). This lets the VM execute the `f64` IIR
that the ALGOL 60 `real` frontend now emits; integer programs are untouched.

### `VMFrame` — per-call state

One frame per active function call.  Holds a flat `registers: Vec<Value>` and a
private name map (variable name → register index, read through
`frame.name_to_reg()`; new names go through `assign`/`register_index`, so a
host cannot insert one that aliases the next slot).  `assign()` grows the register file on demand, and
`for_function(&IIRFunction, return_dest)` pre-allocates the `register_count` hint
bounded by `params + instructions` and the frame limit, and never below the
parameter count, so the dispatcher can place call arguments at indices
`0..params.len()` even when a frontend under-reports `register_count` (e.g. a
hoisted McCarthy `LAMBDA` body). Parameters own those slots **by position**, even
when two share a name; new registers are numbered from `params.len()`.

**Register limit.** A frame holds at most `VMFrame::MAX_FRAME_REGISTERS`
(2¹⁶ = 65,536) distinct registers — the same bound as the `load_reg`/`store_reg`
index range and twig-vm's `MAX_REGISTERS_PER_FRAME`. A function's registers are
`params.len()` positional parameter slots plus the distinct `dest` names that are
not parameters, so the count is known before the program runs: `VMCore::execute` (and `execute_traced`) check every function
in the module first and refuse the module with
`VMError::RegisterLimitExceeded { function, registers, limit }` —
`function "main" needs 65537 registers, more than the 65536 a vm-core frame can
hold` — before any instruction executes. `assign()` returns the same error as a
run-time backstop (for a register a custom opcode invents on the fly). Earlier
versions dropped the 65,537th register silently and failed later with a
misleading `undefined variable`. `register_count` is only a pre-allocation hint
and is clamped (see above), so an absurd value cannot abort the process.

**Register-slot budget.** The frame limit bounds one frame; all live frames of
one call stack also share `VMCore::max_register_slots` (default 2²² slots), so
the register files of an `execute` never hold more than
`max_register_slots × size_of::<Value>()` bytes — **96 MiB** by default. The
budget counts capacity, which doubling keeps under 2× the slots in use; the
default leaves 8,192 slots a frame at the full 512-frame depth, so any function
using up to 4,096 registers recurses exactly as deep as before. Every
growth — a new name, `store_reg` past the end of the file
(`frame.store_index(idx, v)?`), a callee frame's pre-allocation — is checked
against it and fails with `VMError::RegisterBudgetExceeded { function, slots,
budget }`. Each frame records what the frames beneath it hold when it is
pushed; only the top frame grows, so the sum stays exact with no bookkeeping on
return. Without it, the three-instruction recursion
`store_reg 65535, 1; call r = f; ret r` grew all 512 frames to 65,536 slots
(~768 MiB) before `FrameOverflow`; now it stops after 64 frames, at 96 MiB. A
failed `execute` clears its frames, releasing that memory immediately.

### `VMCore` — the execution API

| Method | Description |
|--------|-------------|
| `VMCore::new()` | Create with sensible defaults |
| `VMCore::with_u8_wrap()` | Tetrad 8-bit mode (results masked `& 0xFF`) |
| `execute(module, fn_name, args)` | Run a function to completion |
| `register_jit_handler(name, fn)` | Short-circuit interpreter with native code |
| `register_opcode(op, handler)` | Add / override an opcode |
| `builtins_mut()` | Access the built-in function registry |
| `metrics_instrs()` | Total instructions dispatched |
| `metrics_jit_hits()` | Total JIT handler invocations |

### `BuiltinRegistry` — named built-ins

Pre-registered: `noop`, `assert_eq` and the dynamic builtins; no I/O (LANG108).  Add your own:

```rust
vm.builtins_mut().register("sqrt", |args| {
    let n = args[0].as_f64().unwrap_or(0.0);
    Ok(Value::Float(n.sqrt()))
});
```

### `VMProfiler` — inline type feedback

When `profiler_enabled = true` (the default), every `"any"`-typed instruction
that produces a value records the runtime type in its `SlotState`.  `jit-core`
reads these slots to guide specialisation.

---

## GC-managed heap objects

`alloc`/`field_store`/`field_load`/`is_null` — what Twig's compiler actually
emits for every cons cell, record, union, and closure — allocate on
`gc-core`'s `FlatHeap`, the exact same collector engine the native-AOT
backends share via `gc-core-capi`, linked here directly as a Rust
dependency. They are direct dispatch-table aliases for `gc_alloc`/
`gc_field_store`/`gc_field_load` below (also reachable under those opcode
strings directly, e.g. for hand-built test IIR):

| Op | Effect |
|----|--------|
| `alloc` / `gc_alloc [<size_bytes>] -> dest` | Allocate on `FlatHeap` (kind 0), returning a `Value::HeapRef`. No operand defaults to 16 bytes (a 2-word cons cell). Capped both by `max_memory_entries` live objects (an O(1)-tracked count, bounding `gc_field_load`/`gc_field_store`'s O(live-count) size check) and by `max_gc_heap_bytes` aggregate live bytes (a single huge allocation can't clear the count cap outright) |
| `field_load` / `gc_field_load dest <- obj, idx` | Read the `idx`-th 8-byte word. Decoded from a 3-bit tag in the word itself (low bits `111` → `HeapRef`, `000` → `Int`, the words `1` / `3` / `5` → `Null` / `#f` / `#t`, low 32 bits `010` → `Symbol`; anything else is refused) — **not** from `type_hint`, which can't disambiguate a dynamically-typed field (a cons cell's car/cdr can hold either a nested pair or a plain integer at the same position) |
| `field_store` / `gc_field_store obj, idx, val` | Write the `idx`-th 8-byte word, tagging it (`HeapRef` → low bits `111`, address masked; `Int` → low bits `000`, value shifted left 3 — rejected if outside `[i64::MIN >> 3, i64::MAX >> 3]`, not truncated; `Null` → `1`, `Bool` → `3` / `5`, `Symbol(id)` → `(id << 32) \| 010`, the tagged-word spellings, #18470). Runs the write barrier for a `HeapRef` value. `Float`/`Str` are rejected — neither fits the tag scheme |
| `is_null` | `true` for `Null`, for the `Int(0)` nil sentinel some frontends still emit (`const 0 : ref<LispyPair>`), and, defensively, a null `HeapRef`. A Lisp module run through `vm_lisp` asks `dyn_is_nil` instead, which is `#f` for the integer 0 |
| `safepoint` | Collect only if `FlatHeap` is over its adaptive threshold (**paced**); also runs a **minor** (young-only) cycle when `FlatHeap::should_collect_minor` recommends it, or **compacts** (relocates objects) when `FlatHeap::should_compact` says fragmentation warrants it — the same shared policy `gc-core-capi`'s `__gc_safepoint` consults, checked in the same priority order (minor, then compacting). `VMCore::new()` attests `set_auto_minor(true)` once at construction: `gc_field_store` calls the generational write barrier on every store, so vm-core is barrier-correct and safe to opt in (see `gc-core`'s AOT00-T8 spec for why this attestation gate exists) |
| `gc_collect` | Collect unconditionally, non-moving |

`alloc_array`/`array_get`/`array_set` (E5 arrays) remain on `ctx.arrays`, a
plain Rust bump arena that is never collected — a separate, still-open gap,
not an oversight.

Root-finding is **precise by construction** — no conservative stack scan.
`dispatch::collect_now` walks every `Value::HeapRef` across every frame's
registers, `globals`, `memory`, and `arrays`, and hands their exact storage
addresses to `FlatHeap::collect_mixed`: an interpreter already knows exactly
where every reference lives. A `safepoint` op and an automatic check every
4096 dispatched instructions (`AUTO_SAFEPOINT_INTERVAL`) both call the paced
path, so a long loop with no explicit `safepoint` still collects under
allocation pressure.

Fields are raw 64-bit words with no NaN-boxing — the same convention the
native cons-cell path uses — so a field holds either a nested `HeapRef`'s raw
address or a plain integer; storing anything else (a `Str`/`Float`/`Bool`)
traps. See `tests/gc_heap.rs` for the full round-trip and reclamation proofs.

**Field access needs a block's base address.** `gc_field_load` and
`gc_field_store` first ask `FlatHeap::payload_size_at_base` for the size of
the object that starts *exactly* at `obj`, and only then check
`idx*8 + 8 <= size`. Null, a freed or foreign address, an address inside an
object, and the address one past an object's end all trap with
`"<op>: HeapRef is not the base address of a live heap object"` before any memory
is touched. No IIR op produces such a `HeapRef`, but a host can pass one
through `VMCore::execute`'s arguments; checking the size alone against an
interior address would bound the access from the wrong starting point and let
it run past the object's end (issue #18471).

---

## JIT integration

A compiled handler that needs the host byte streams or the globals registers
with `register_compiled_handler`; it borrows both for each call through
`CompiledContext`, so compiled and interpreted code share one input position,
one end-of-input state and one output sink. `run_compiled` runs a compiled
entry point with the same start and end of run as `execute`.

`VMError::CompiledKindMismatch` is a compiled handler's refusal of a value its
register cannot carry without changing its kind. The interpreter never raises it.

```rust
vm.register_jit_handler("hot_fn", |args| {
    // Native Rust — bypasses the interpreter entirely.
    Ok(Value::Int(args[0].as_i64().unwrap_or(0) * 2))
});
```

The handler is called before the interpreter path whenever `call hot_fn …`
appears.  Unregister with `vm.unregister_jit_handler("hot_fn")`.

Handlers are **fallible** (`Fn(&[Value]) -> Result<Value, VMError>`): a handler
that returns `Err` — e.g. `VMError::Trap { kind }` for a compiled LANG83 trap —
stops the calling program right at the `call`, exactly as the same failure in
interpreted code would.  The caller's destination is never assigned and no
later instruction runs (fail closed).

---

## Language extensions (custom opcodes)

```rust
use vm_core::dispatch::{DispatchCtx, OpcodeHandler};

let handler: OpcodeHandler = Box::new(|ctx, _jit_handlers, instr| {
    // Access frame, memory, etc. through ctx.
    Ok(None)
});
vm.register_opcode("tetrad.move", handler);
```

Custom opcodes shadow the standard table. A handler that writes a register
uses `frame.assign(name, value)?` (by name) or `frame.store_index(idx, value)?`
(by index) — both return `Result` and fail with `RegisterLimitExceeded` or
`RegisterBudgetExceeded` rather than dropping a register or outgrowing the
VM's register budget. Growing `frame.registers` directly bypasses the budget.

---

## Host byte capabilities (LANG83 A3)

`host_read_byte` and `host_write_byte` reach the outside world only through two
traits the application injects. A new `VMCore` has neither, so either op fails
with `HostError::Denied` until it is granted.

```rust,ignore
vm.set_byte_input(my_input);   // impl ByteInput
vm.set_byte_output(my_output); // impl ByteOutput
vm.execute(&mut module, "main", &[])?;
```

End of input is sticky, the output is flushed before every read and when the
run ends, and a write outside `0..=255` traps `Trap.Overflow`.

## Configuration

| Field | Default | Effect |
|-------|---------|--------|
| `u8_wrap` | `false` | Mask all arithmetic `& 0xFF` (Tetrad mode) |
| `profiler_enabled` | `true` | Collect type-feedback observations |
| `max_frames` | 512 | Call-stack depth limit (raises `FrameOverflow`) |
| `max_register_slots` | 2²² (4,194,304) | Register slots (capacity) all live frames may hold together — 96 MiB of `Value`s (raises `RegisterBudgetExceeded`) |

---

## Crate layout

```
src/
├── lib.rs          — crate root, re-exports
├── value.rs        — Value enum
├── errors.rs       — VMError variants
├── frame.rs        — VMFrame
├── profiler.rs     — VMProfiler
├── builtins.rs     — BuiltinRegistry
├── dispatch.rs     — DispatchCtx + standard opcode handlers + dispatch loop
└── core.rs         — VMCore (public API)
```

---

## Tests

```
cargo test -p vm-core
```

94 tests across unit + integration suites, plus 6 doctests, all green.

## LANG83 operation support

**Strings (LANG83 PR5a).** `str_index` / `str_slice` out of range return
`VMError::Trap { kind: "Trap.Bounds" }` (the predicates `0 ≤ i < len` and
`0 ≤ a ≤ b ≤ len` are evaluated on the full `i64`), and `str_concat` returns
`VMError::Trap { kind: "Trap.Overflow" }` when the result would exceed the
module's string ceiling (`IIRModule::str_ceiling`, carried in
`DispatchCtx::str_max_bytes`), before allocating. A module whose `str_const`
is longer than the ceiling, or whose ceiling is above `STR_MAX_BYTES`, is
refused at load time with `VMError::InvalidModule { errors }` before any
instruction runs (`check_str_ceiling`, #18800), as every compiled column
refuses it.

`vm_core::op_support::op_support(name)` (and `op_support_table()`) is this backend's answer,
`Lowered` or `Refused(reason)`, for every operation in the
[LANG83](../../../specs/LANG83-iir-standard-operation-registry.md) standard registry
(`interpreter_ir::op_registry::STANDARD_OPS`). Here the answer is **derived**: an Op is lowered iff the standard dispatch table has a handler, a Builtin iff the default `BuiltinRegistry` registers it. No rich I/O form (`print_i64`, `putchar`, `print_str`, …) is lowered here: the lowering layer turns each into a core prelude call over the host byte ops first (LANG108). `lang-aot` refuses a
module that uses a refused op at compile time, with a typed error. Since LANG83 PR1b every registry op is lowered here, including `write_i64`
(no newline), `i64_div_floor`/`i64_mod_floor` (defined `Trap.DivZero` /
`Trap.Overflow` edges) and `trap`, which surfaces as `VMError::Trap { kind }`.
LANG83 PR4 adds the overflow-checked `i64_add_ovf`, `i64_sub_ovf`, `i64_mul_ovf`
and `i64_neg_ovf` (Rust `checked_*`; an out-of-range result is
`VMError::Trap { kind: "Trap.Overflow" }`).
LANG83 PR6c adds `f64_add`, `f64_sub`, `f64_mul`, `f64_div` and `f64_neg`
(Rust `f64` arithmetic on `Value::Float`: IEEE, never an error, so `1/0` is
`inf` and `-0.0` survives) and `f64_signbit` (`is_sign_negative()` as 0/1).
LANG83 PR7b adds the language-neutral float primitives `f64_class` (0 ±0,
1 finite non-zero, 2 ±Infinity, 3 NaN), `f64_digits` (the shortest round-trip
significand `D`) and `f64_exp10` (the exponent of `D`'s leading digit), each a
`Value::Int`. They are `vm_core::float_format::{f64_class, f64_digits,
f64_exp10}`, built on `shortest_digits(x) -> (u64, i32)`
(`shortest_digits(1.5) == (15, 0)`).

There is no float writer. LANG83 PR6a's default builtins `write_f64_py` and
`write_f64_js` printed a float in Python's `repr` or JavaScript's `toString`
layout; PR7e removed them, with `format_f64`, `python_repr` and
`js_to_string`, because a VM builtin may not carry one language's rules. A
compiler now prints a float with its own module-local helper built from the
three ops, integer arithmetic and byte output. `BuiltinRegistry::names()` lists
the registered builtins, and a test checks that no default one names a
language (`interpreter_ir::op_registry::language_name_violation`).

```rust
use vm_core::float_format::{f64_class, f64_digits, f64_exp10, shortest_digits};

assert_eq!(shortest_digits(1e16), (1, 16));
assert_eq!((f64_digits(0.1 + 0.2), f64_exp10(0.1 + 0.2)), (30000000000000004, -1));
// An exact tie rounds to the even digit, as Python and JavaScript do
// (Rust's own `{:e}` rounds this one up).
assert_eq!(shortest_digits(2f64.powi(-25)), (29802322387695312, -8));
assert_eq!(f64_class(f64::NAN), 3);
assert!(!vm_core::builtins::BuiltinRegistry::new().has("write_f64_py"));
```
