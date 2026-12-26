# jit-core (Rust)

JIT compilation engine for InterpreterIR.  This is the Rust port of the
Python `jit-core` package (LANG03).

## What it does

`jit-core` sits between the `vm-core` interpreter and the native backend.
It monitors function call counts and type-feedback slots, specialises hot
`IIRFunction`s into typed `CIRInstr` sequences, optimises them with constant
folding + dead-code elimination, and registers compiled handlers with `vm-core`
so subsequent calls bypass the interpreter.

```text
IIRModule (interpreter-ir)
    │
    ▼  vm-core interprets + profiles
VMProfiler fills IIRInstr.observed_type / .observation_count
    │
    ▼  jit-core detects hot functions
specialise()         IIRFunction → Vec<CIRInstr>  (typed + guarded)
CIROptimizer::run()  Vec<CIRInstr> → Vec<CIRInstr>  (folded + DCE'd)
Backend::compile()   Vec<CIRInstr> → Vec<u8>  (native binary)
    │
    ▼  vm-core JIT handler fires on next call
Backend::run()       Vec<u8> + args → Value
```

## Tiered compilation

Nib `u4` arithmetic carries a four-bit result width through specialization;
the generic compiled tier masks it modulo sixteen while retaining the integer
carrier ABI. The [finite canary contract](../../../specs/nib-u4-compiled-conformance.md)
describes the source-based Nib and Oct domains and the required compiled-path
checks. Interpreter fallback remains a valid runtime behavior for unsupported
operations, but it cannot satisfy those compiled-backend canaries.

| Tier | Default threshold | Trigger |
|---|---|---|
| `FullyTyped` | 0 | Before the very first interpreted call |
| `PartiallyTyped` | 10 | After 10 interpreted calls |
| `Untyped` | 100 | After 100 interpreted calls |

A threshold of `0` compiles the function before any interpreted execution —
useful for ahead-of-time compilation of statically-typed code.

## Deoptimisation

If a compiled function's type guards fire too often the JIT permanently
invalidates it.  The deopt threshold is `deopt_count / exec_count > 0.10`.
Invalidated functions run interpreted forever — recompiling a chronically
deopting function wastes CPU without improving throughput.

## Module structure

| Module | Contents |
|---|---|
| `errors` | `JITError`, `DeoptimizerError`, `UnspecializableError` |
| `cir` | `CIRInstr`, `CIROperand` — typed compiler IR |
| `backend` | `Backend` trait, `NullBackend`, `EchoBackend` |
| `optimizer` | `CIROptimizer` — constant folding + dead-code elimination |
| `specialise` | `specialise()` — IIRFunction → Vec\<CIRInstr\> |
| `cache` | `JITCache`, `JITCacheEntry` |
| `core` | `JITCore` — the top-level API |

## Quick start

```rust
use jit_core::core::JITCore;
use jit_core::backend::NullBackend;
use vm_core::core::VMCore;
use interpreter_ir::{IIRModule, IIRFunction, IIRInstr, Operand};

// 1. Build an IIRModule.
let fn_ = IIRFunction::new(
    "add",
    vec![("a".into(), "u8".into()), ("b".into(), "u8".into())],
    "u8",
    vec![
        IIRInstr::new("add", Some("v0".into()), vec![
            Operand::Var("a".into()), Operand::Var("b".into()),
        ], "u8"),
        IIRInstr::new("ret", None, vec![Operand::Var("v0".into())], "u8"),
    ],
);
let mut module = IIRModule::new("hello", "tetrad");
module.add_or_replace(fn_);

// 2. Attach JITCore to a VMCore.
let mut vm = VMCore::new();
let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));

// 3. Execute with JIT — Phase 1 compiles eagerly, Phase 2 interprets,
//    Phase 3 promotes hot functions.
let result = jit.execute_with_jit(&mut vm, &mut module, "add", &[]);
assert!(jit.is_compiled("add"));
```

## Implementing a backend

```rust
use jit_core::backend::Backend;
use jit_core::cir::CIRInstr;
use vm_core::value::Value;

pub struct MyBackend;

impl Backend for MyBackend {
    fn name(&self) -> &str { "my-backend" }

    fn compile(&self, ir: &[CIRInstr]) -> Option<Vec<u8>> {
        // Translate CIRInstr list to your binary format.
        // Return None if compilation is not possible.
        Some(vec![0u8])  // stub
    }

    fn run(&self, binary: &[u8], args: &[Value]) -> Value {
        // Execute the binary with the given arguments.  `args` are the call
        // arguments in parameter-declaration order — bind them to wherever
        // your `compile_function` placed the parameters.
        Value::Null  // stub
    }

    // Optional: if `run` can fail, record the failure and return it (once)
    // from here.  `JITCore` calls this after EVERY run and turns `Some(err)`
    // into an `Err` that stops the whole program — never a silent `Null`.
    // fn take_error(&self) -> Option<VMError> { None }
}
```

### Run-time failures fail closed

`run` returns a plain `Value`, so a backend whose compiled code can fail (a
LANG83 `trap`, an `i64_div_floor` overflow, a `div` by zero, a malformed
binary, fuel exhaustion) records the failure on the side and implements
`Backend::take_error`.  `JITCore` drains it after every run — in the handler it
registers with vm-core and in `JITCore::execute` — so the failure surfaces as
`Err(VMError::…)` from `execute` / `execute_with_jit`, and an interpreted caller
of a failing compiled function stops at the `call`.  `GenericCirJit` maps its
error slot to `VMError::Trap { kind }` (`trap: <kind>`),
`VMError::DivisionByZero`, or `VMError::Custom`, and the slot is empty again
when `JITCore` returns. An embedder's builtin callback can fail the run the
same way: it captures `error_handle()`, stores a message, and returns any
placeholder. The interpreter stops right after that `CALL_BUILTIN`.

### Compiling functions with parameters

`Backend::compile` receives only the CIR instruction stream — no parameter
list — so a backend that compiles a function taking arguments can't know which
registers carry them.  Override `compile_function` instead: `jit-core` calls it
from its compile path with a `FunctionContext` (name, parameters in declaration
order, return type), and the trait's default forwards to `compile` for IR-only
backends that don't care.

`GenericCirJit` uses this to make parameter passing work generically: it
pre-binds the parameters to registers `0..n` in declaration order, and its
`run` seeds those registers from the incoming `args` (argument `i` → register
`i`).  That's why a function like `double(x) -> x + x`, compiled and called as
`double(21)`, correctly returns `42` — the same register-VM/JIT contract any
future frontend reuses with zero per-language code. (Before v0.4.0 `run`
ignored its `args`, so such a function read its parameter as `0`.)

Each parameter's prologue takes exactly one kind: `PARAM_I64` an `Int`,
`PARAM_BOOL` a `Bool`, `PARAM_F64` a `Float`. A type hint does not say what a
caller passes (Oct types a `bool` parameter `i64`), so `JITCore` asks
`Backend::accepts_args` before running compiled code, and a call it cannot
carry is interpreted (`VMError::CompiledHandlerDeclined`, raised before
anything runs and never seen by the program). A register holds
an `i64` and cannot say whether it was an integer, `#f`, nil or a symbol, so
`GenericCirJit` refuses to compile a function whose parameter or result is
declared `any`, `str`, `symbol` or another kind it would lose (#18470): such a
function stays on the interpreter tier. Integer widths, `bool`, `f64` and a
`ref<…>` word (the tagged-word pipelines' values) compile as before.
A builtin call hands its arguments over the same way the interpreter would:
a boolean register (a `bool` parameter, a comparison's result) as
`Value::Bool`, through `CALL_BUILTIN_KINDS`, and an integer as `Value::Int`.

A builtin's untyped (`any`) result has no known kind, so a function that
returns or forwards it is refused, unless the builtin was registered with
`register_int_builtin`, whose callback returns `i64` by signature.

### Functions too big for a frame

vm-core refuses a module containing a function with more than 65,536 frame
registers (`VMError::RegisterLimitExceeded`, checked before anything runs).
`GenericCirJit` encodes register numbers in one byte, so a function that still
needs more than 256 registers after optimisation is declined and stays
interpreted — and `execute_with_jit` then returns the interpreter's typed error.
Neither tier drops a register silently (`tests/register_limit.rs`).

## Calls between functions

`GenericCirJit` compiles `call` (#23695). Compiled code calls nothing by
itself. Each compiled function runs as an ordinary frame on the VM's stack
(`vm_core::compiled`) and yields every `call` to the VM, which makes it exactly
as the interpreter would:

```text
  VM frames:  main (compiled) -> f (interpreted) -> g (compiled)
              one dispatch loop drives all of them
```

So the callee may be compiled or not, and call depth
(`FrameOverflow`), the register-slot budget, the step limit
(`max_instructions`) and traps behave as on the interpreter, with no native
stack used per level. A call whose argument kinds the compiled callee cannot
carry is interpreted.

A compiled register does not say whether `1` is `#t`, so the kind of a call's
result is worked out from the callee's instructions for those argument kinds
(`callees`). A caller that reads a result no register can hold (a float, a
string, nothing) stays on the interpreter.

```rust,ignore
let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
for name in module.function_names() {
    jit.compile(&mut vm, &module, &name)?; // Ok(false): stays interpreted
}
jit.execute(&mut vm, &mut module, "main", &[])?;
```

A call result's kind rests on three things, and each is enforced:

- vm-core keeps globals between runs, so compiled code checks on entry that
  each global still holds a kind this module could have stored.
- An opcode extension may redefine any op, so a VM with one compiles no
  `call`, and registering one drops compiled functions.
- A callee changed after compiling is refused at run time with
  `CompiledKindMismatch`, never converted and never ignored.

The analysis has a fixed budget of instruction visits per module pass. Past
it, everything is unknown and callers stay interpreted.

## CIRInstr mnemonic conventions

| Category | Pattern | Examples |
|---|---|---|
| Integer arithmetic | `{op}_{type}` | `add_u8`, `sub_i32`, `mul_u64` |
| Float arithmetic | `{op}_f64` | `add_f64`, `div_f64` |
| Comparisons | `cmp_{rel}_{type}` | `cmp_eq_u8`, `cmp_lt_f64` |
| Constants | `const_{type}` | `const_u8`, `const_bool`, `const_f64` |
| Control flow | unchanged | `label`, `jmp`, `jmp_if_true` |
| Returns | `ret_{type}` / `ret_void` | `ret_u8`, `ret_void` |
| Runtime calls | `call_runtime` | `srcs[0]` = runtime name |
| Type guards | `type_assert` | `deopt_to` set to IIR index |

## Dependencies

- `interpreter-ir` — `IIRFunction`, `IIRInstr`, `Operand`, `SlotState`
- `vm-core` — `VMCore`, `Value`, `VMError`

## Tests

```bash
cargo test -p jit-core
# 91 unit tests + 8 doc-tests
```

## Position in the LANG pipeline

```
LANG01  interpreter-ir  — IIR bytecode format
LANG02  vm-core         — register interpreter
LANG03  jit-core        — THIS PACKAGE: JIT specialisation + compilation
LANG04  (future)        — codegen-core bridge
```

## Host byte I/O and globals (LANG83 A3)

`GenericCirJit` compiles `host_read_byte` and `host_write_byte` against the
`ByteInput` / `ByteOutput` the application granted the `VMCore`; the backend
never opens a stream of its own. `JITCore` lends them (and the VM's globals) to
each call through `Backend::run_with_context`. End of input, flush before a
read, the `Trap.Overflow` / `Trap.Type` write traps and the typed `Denied` /
`ReadFailed` / `WriteFailed` errors are vm-core's. `Backend::run`, with no VM
behind it, refuses a host op as `Denied`.

The JIT also compiles `and_*` and integer or `bool` `global_load` /
`global_store`, which the core I/O prelude needs. It does not compile `call`,
so a function that calls the prelude runs on the interpreter tier while the
call-free prelude functions run compiled.

### Value kinds in compiled code

A register is one word; it cannot say whether `1` is the integer one or `#t`,
and `cmp_eq`, a global and a builtin can tell. So the compiler derives each
register's kind from what vm-core's handler for the writing instruction would
produce, not from the type hint: `and_bool` yields an `Int`, `const` and `mov`
keep their source's kind, `cmp_*` yields a `Bool`. A `global_load`'s hint says
nothing about what the global holds (Oct types every load `i64`), so its
register's kind is unknown; so is an `any`-typed builtin result's. Both ops are
typed by the frontend's `type_hint` alone, never by the profile.

| case | what happens |
|------|--------------|
| kind known | `global_store`, builtin arguments and `ret` hand on that kind |
| `global_load` hinted integer or `bool` (the global may hold `Int` or `Bool`), used only by branches and arithmetic | compiled |
| `global_load` hinted `f64`, `str` or `any` | function not compiled |
| kind unknown and observed (global, builtin, `ret`, tape, equality) | function not compiled; the interpreter runs it |
| run time: a load meets neither `Int` nor `Bool`, or a `bool`-typed builtin result is not a `Bool` | the run fails with `VMError::CompiledKindMismatch` |

The last row can happen after the program has produced output. It takes a
global or builtin used at a type it does not hold. One known gap: `cmp_eq` of
two operands of *known* but different kinds compares their words.

## LANG83 operation support

`jit_core::op_support::op_support(name)` (and `OP_SUPPORT`) is this backend's answer,
`Lowered` or `Refused(reason)`, for every operation in the
[LANG83](../../../specs/LANG83-iir-standard-operation-registry.md) standard registry
(`interpreter_ir::op_registry::STANDARD_OPS`). "Lowered" means `GenericCirJit` compiles the op to JIT bytecode. An op that only runs because `JITCore` falls back to the vm-core interpreter is declared `Refused`, so interpreter fallback cannot pass as JIT support. A test checks every row against the real compiler. `lang-aot` refuses a
module that uses a refused op at compile time, with a typed error. Since LANG83 PR1b, `GenericCirJit` compiles `i64_div_floor`/`i64_mod_floor`
(`DIV_FLOOR_I64`/`MOD_FLOOR_I64`), `trap` (`TRAP`, error slot
`trap: <kind>`, surfaced by `JITCore` as `VMError::Trap`) and `write_i64` (`CALL_BUILTIN`), so all four are `Lowered`. LANG83 PR4 adds
`i64_add_ovf`/`i64_sub_ovf`/`i64_mul_ovf`/`i64_neg_ovf` (`ADD_OVF_I64`/`SUB_OVF_I64`/
`MUL_OVF_I64`/`NEG_OVF_I64`, Rust `checked_*`): an out-of-range result writes
`trap: Trap.Overflow` to the error slot, which `JITCore` drains into
`VMError::Trap` so an interpreted caller stops too. `CIRInstr::is_pure` treats all
four as impure, so dead-code elimination keeps an unused checked op.
LANG83 PR6a made `const_f64` compile to the float's bits and an `f64`
parameter load through a checked `PARAM_F64` prologue. Its float writers
`write_f64_py` / `write_f64_js` (the `CALL_BUILTIN_F64` bytecode, 0x51) were
removed in LANG83 PR7e: 0x51 is now an unknown opcode, and a `call_builtin`
of a float register refuses the function like any other use of a float
register outside the float ops below.
LANG83 PR6c adds `ADD_F64` … `DIV_F64`, `NEG_F64`, `SIGNBIT_F64` and `RET_F64`:
the destinations of `f64_add`/`f64_sub`/`f64_mul`/`f64_div`/`f64_neg` are float
registers too (holding the bits), the ops compute in Rust `f64` (never a trap),
and `f64_signbit` writes an ordinary integer register.
LANG83 PR7b adds `CLASS_F64` / `DIGITS_F64` / `EXP10_F64` (`f64_class`,
`f64_digits`, `f64_exp10`): like `SIGNBIT_F64`, a float register in and an
integer register out, computed by `vm_core::float_format`. A compiler's
float-layout helper (`__py_write_float`, `__js_write_number`) is integer code
over these; its call-free parts compile here, and the parts with a `call` run
on the interpreter tier.
The LANG83 conversions follow: `int_to_real` (`I64_TO_F64`, Rust `as f64`)
reads an integer register and writes a float register, and
`real_to_int_trunc`/`real_to_int_floor` (`F64_TO_I64_TRUNC`/`F64_TO_I64_FLOOR`)
read a float register and write an integer one. A source of the wrong class
refuses the function. A failed narrowing (a non-finite value, or one outside
i64) writes vm-core's own `real_to_i64_checked` text to the error slot, and
`JITCore` returns it as the same `VMError::Custom`, so both tiers fail
identically.
