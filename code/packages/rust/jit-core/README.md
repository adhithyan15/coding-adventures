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
| `report` | `JitReport`, `ExecutionTier`, `RefusalReason` — did the JIT run? |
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
    // No parameters: `NullBackend` does not bind them
    // (`Backend::binds_params`), so it would not compile a function with any.
    vec![],
    "u8",
    vec![
        IIRInstr::new("const", Some("a".into()), vec![Operand::Int(40)], "u8"),
        IIRInstr::new("const", Some("b".into()), vec![Operand::Int(2)], "u8"),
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

// 3. Execute with JIT — Phase 1 compiles eagerly, Phase 2 runs the entry
//    (compiled if it compiled, else interpreted), Phase 3 promotes hot
//    functions.
let result = jit.execute_with_jit(&mut vm, &mut module, "add", &[]);
assert!(jit.is_compiled("add"));
```

## Did the JIT actually run?

The program's output is the same on either tier, so ask the engine:

```rust
let report = jit.report();
let main = report.function("main").unwrap();
println!("{} compiled / {} interpreted, refused because {:?}",
         main.compiled_entries, main.interpreted_entries, main.refusal);
assert_eq!(report.tier(), jit_core::ExecutionTier::Compiled);
```

For each function the report gives compiled or not, compiled and interpreted
entries, deopts, invalidation, compile time and a typed `RefusalReason`
(`UnsupportedOp`, `UnsupportedType`, `UnregisteredBuiltin`, `NotPromoted`, …).
It is engine-private: no program can read it (LANG108 §16.3). A backend says
why it refused by overriding `Backend::try_compile_function`; otherwise the
reason is `BackendDeclined`.

A function containing `label` or `jmp` infers as `PartiallyTyped`, so unless
its front end marks it `FullyTyped` it is compiled only once hot.

## Limits

Compiled code counts no instructions, pushes no frames and checks no heap
budget. So while the VM has `max_instructions` set, or a depth or heap limit
other than the default, `JITCore` runs nothing compiled and the report says
`LimitsNotEnforcedByTier`. This is temporary, until the compiled tier honours
fuel (LANG109 NJ09/NJ10).

A VM in `u8_wrap` mode likewise runs nothing compiled
(`VmModeNotSupportedByTier`), unless the backend answers `honours_u8_wrap`.

A function with parameters is compiled only if the backend answers
`binds_params` (`ParamsNotBoundByTier`). The default is `false`, because a
backend that ignores `run`'s `args` would read every parameter as zero.

The compiled entry runs only when there is one argument per parameter and each
is of the declared kind; otherwise the interpreter runs it and the report's
`entry_fallback` says `EntryArgumentsMismatch`. A function where some
path from the entry can run past the last instruction is not compiled
(`MayFallOffEnd`; an end that nothing reaches does not count), nor is one whose `ret`s are not all
provably of the declared return kind (`ReturnKindMismatch`), because compiled
code converts the result to that kind. A function that repeats a label name
is not compiled either (`DuplicateLabel`): the interpreter jumps to the first.
Nor is one whose `label`, `jmp` or `jmp_if_*` names its label with anything but
a variable operand (`MalformedLabel`): to the interpreter a string there defines
no label, and a branch on it is an error.

Nor is one with an operand of a kind the interpreter does not read in that
position (`OperandKindMismatch { op, index }`). CIR spells a string and a
variable the same way, so a string where vm-core reads a value, a variable where
it reads a string name (`trap`, `global_load`, `global_store`, `str_const`), or
anything but a variable where it reads a name (`call`, `call_builtin`, the type
of `cast` / `type_assert`) stays interpreted.

These stay interpreted too:

| `RefusalReason` | the function has |
|---|---|
| `OperandCountMismatch` | fewer operands than vm-core requires, or more than it reads |
| `MayReadUndefined` | a read that some path reaches before any write |
| `BuiltinLoweringMismatch` | a `call_builtin` that would become a typed op |
| `LanguageOpcode` | an op the VM has a `register_opcode` handler for |
| `UnsupportedOp` | an op the interpreter has no handler for (or the backend none) |

A compiled **callee** is checked on every `call`, since the VM may be driven
with `VMCore::execute` alone. Its handler declines, and the call is
interpreted, when the executing module's function of that name is not the one
compiled, when the arguments are not one per parameter and of the declared
kinds, when the VM has a limit or mode compiled code ignores, or when the
callee has both `ret` and `ret_void` and the call a destination. vm-core itself refuses a
missing callee and applies the frame limit first, and `register_opcode` removes
every handler (the next run through `JITCore` restores those still right). The
compiled entry, too, runs only for a module that defines it.

A builtin is the embedder's: `call_builtin` compiles when the backend knows the
name, so give the same builtins to the backend and the VM.

`JITCore` also removes only dead constants and moves, so a dead instruction
that would fail still fails.

`GenericCirJit` applies no backward-jump cap by default, as the interpreter
applies none. `with_step_cap(Some(n))` opts in to one; it is a budget per run,
and hitting it is an `Err` that the report shows as
`limit_hit: Some(TierLimit::BackwardJumps { cap: n })`.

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

Each parameter's prologue checks its argument against the declared type and
fails the call closed on a mismatch: `PARAM_I64` takes only an `Int`,
`PARAM_BOOL` a `Bool` (or an `Int`), `PARAM_F64` a `Float`. A register holds
an `i64` and cannot say whether it was an integer, `#f`, nil or a symbol, so
`GenericCirJit` refuses to compile a function whose parameter or result is
declared `any`, `str`, `symbol` or another kind it would lose (#18470): such a
function stays on the interpreter tier. Integer widths, `bool`, `f64` and a
`ref<…>` word (the tagged-word pipelines' values) compile as before.
A builtin call hands its arguments over the same way the interpreter would:
a boolean register (a `bool` parameter, a comparison's result) as
`Value::Bool`, through `CALL_BUILTIN_KINDS`, and an integer as `Value::Int`.

### Functions too big for a frame

vm-core refuses a module containing a function with more than 65,536 frame
registers (`VMError::RegisterLimitExceeded`, checked before anything runs).
`GenericCirJit` encodes register numbers in one byte, so a function that still
needs more than 256 registers after optimisation is declined and stays
interpreted — and `execute_with_jit` then returns the interpreter's typed error.
Neither tier drops a register silently (`tests/register_limit.rs`).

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
