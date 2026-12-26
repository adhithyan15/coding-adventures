# LANG107 — Validating the IIR pipeline

**Status:** Draft, 2026-12-25. Spec only. No code has landed for it.
**Tracks:** #22807 (this spec), parent #22579.
**Depends on:** [LANG01](LANG01-interpreter-ir.md), [LANG02](LANG02-vm-core.md),
[LANG83](LANG83-iir-standard-operation-registry.md), [VER00](VER00-verified-shipping-program.md).

Code citations name a file under `code/packages/rust/` and an approximate line. They describe the
tree at `d50a39bb8a9`.

## 1. Context

### 1.1 Why

IIR (`interpreter-ir`) is the one route from a language front end to every back end. It was built
before the VER standard. Four facts show the gap.

| Fact | Evidence |
|---|---|
| No verifier is mandatory. `IIRModule::validate()` exists, but consumers do not call it. They call only the string-literal checks. | `interpreter-ir/src/module.rs:281-284`, `:399`; `vm-core/src/core.rs:801` |
| `vm-core` is its own judge. There is no independent definition of what an IIR program means. | `lang-aot/tests/op_conformance.rs` compares columns with hand-written text |
| `lang_matrix` can see only the low 8 bits of a result on its exit-code columns. | `lang-aot/tests/lang_matrix.rs:46`, `:132` (`& 0xFF`) |
| The JIT column can pass while nothing was compiled. The fallback is silent. | #21482; `jit-core/src/core.rs:423-465` returns `false` with no reason |

### 1.2 Owner decisions (#22579, 2026-12-25)

- **Scope.** The core crates (`interpreter-ir`, `vm-core`, `lang-runtime-core`, `dynval-runtime`,
  `gc-core`, `vm-concurrency`, `vm-debug`), plus the JIT, AOT and the Wasm, JVM, CIL, BEAM and LLVM
  back ends. Front ends only supply test programs.
- **Oracle.** A new, independent reference interpreter, `iir-semantics`.
- **Pause.** New features built on IIR stop until the pause-lift condition in §9 is met. Bug fixes
  continue.
- **Fault tolerance** is its own track, separate from security review, fuzzing and property testing.
- **Platform interfaces.** All OS-specific and bare-metal facilities sit behind interfaces that can
  be replaced by fakes and fault injectors (§6).
- **Integer overflow traps** with a typed error (§3.5, LANG83 amendment A1).
- **Everything is a typed error**, and each one is easy to understand (§2.13).
- **Front-end isolation (#22858).** A front end stops at portable IIR and never knows what runs
  underneath.
- **Swappable engines (#22859).** IIR runs only through one engine interface, `IirEngine`. The
  observable contract is closed: output bytes (stdout and stderr, as two separate streams), outcome
  kind, trap kind and error code, and returned values. Everything else is unspecified and
  deliberately varied, including how the two streams interleave.
- **Language-blind optimizer (#22866).** Optimization is its own stage,
  `VerifiedModule<Portable> → VerifiedModule<Portable>`, re-verified on output. A pass never reads
  `module.language` or relies on a front end's shape. Every pass is translation-validated against
  the oracle, and "optimizer on/off/each pass alone/random order" is a perturbation dimension.
  Stages are absolute boundaries: each consumes only the previous stage's published contract.

### 1.3 Words

| Word | Meaning |
|---|---|
| module | an `IIRModule` |
| consumer | any code that executes, compiles or translates a module |
| column | one way to run a module: today VM, JIT, native, LLVM, WASM, JVM, CLR, BEAM. The list is **data**: each column is a row with op-support, feature, type and limit tables (LANG108 §4.2), so `twig-vm` and a tiny-target 4004 bytecode column (#22854) can join. LANG108 (in progress) is their home |
| oracle | `iir-semantics` |
| cell | one (program, column) pair in a ledger |
| fault | a failure injected from a layer below the code under test |

The words MUST, MUST NOT and MAY are requirements.

### 1.4 Where checks run (G rules)

Owner's standing rule (2026-12-25): "do not add or remove existing global checks and then move them
to run locally. We can catch problems or drifts later or add reconciliation step that runs only on
main runs."

| ID | Rule |
|---|---|
| G01 | This spec adds **no** check that runs on every PR. Its heavy and repo-wide checks (ratchets, ledgers, perturbation, the swap drill, Miri additions, fuzz campaigns) run **locally**, through documented scripts `code/scripts/iir-*.sh`. A contributor runs the scripts that apply before pushing. |
| G02 | Drift is caught by **one** reconciliation job (#22957) that runs only on pushes to `main` and on `workflow_dispatch`. It runs the same scripts, reports on a tracking issue, and never blocks a PR. |
| G03 | The per-package BUILD tests of a changed package are unaffected. No repo-wide or cross-column campaign is wired into a BUILD file. |
| G04 | A negative control runs in the same script as the check it controls, so it runs locally and in the main-only job. A script also tests that the job's step which invokes it is present and not commented out. |
| G05 | Existing heavy, repo-wide every-PR checks move to the same pattern: a local script plus the main-only job. The owner confirmed this on 2026-12-25 for `lang_matrix` (#22957). Per-package BUILD tests stay as they are. |

In this spec, a check that "fails" fails its local script and the main-only job. A missing or skipped
run is reported as not run, never as passed.

## 2. The verifier

### 2.1 Interface

A new module `interpreter-ir/src/verify.rs`:

```rust
pub fn verify(module: &IIRModule) -> Result<(), VerifyReport>;

pub fn verify_with(module: &IIRModule, options: &VerifyOptions)
    -> Result<(), VerifyReport>;

pub struct VerifyOptions<'a> {
    /// Which stage to check (§2.11).
    pub stage: StageId,             // Portable | Core | Lowered(ColumnId)
    /// Opcodes a consumer will register itself (`VMCore::register_opcode`).
    /// Empty by default.
    pub extension_ops: &'a [ExtensionOp],
    /// Accept registry ops whose lifecycle is `experimental` (§2.4). Off by default.
    pub experimental: bool,
}

pub struct ExtensionOp {
    pub name: String,
    pub min_srcs: usize,
    pub max_srcs: usize,
    pub dest: DestRule,             // Required | Forbidden | Optional
}

pub struct VerifyReport {
    pub errors: Vec<VerifyError>,   // never empty; capped
    pub suppressed: usize,          // errors past the cap
}
```

`verify` MUST:

- never panic, on any `IIRModule` value the type system allows;
- not mutate the module;
- return errors in a deterministic order (module rules, then function order, then instruction index,
  then rule ID). Where a check uses a map or set, it is a `BTreeMap`/`BTreeSet` or its output is
  sorted: `HashMap` iteration order comes from `RandomState`, which is ambient entropy (PI01);
- cap the number of stored errors, and bound the length of every name it copies into an error (as
  `module.rs` does with `BoundedErrors` and `error_name`);
- run in time `O(n log n)` in the module size, except the flow analysis of V22, which MUST be a
  worklist with bit sets and a stated bound.

`VerifyReport` is a new type. `IIRModule::validate()` stays during migration. Its callers move to
`verify`, then it is removed.

### 2.2 Error type

`VerifyError` follows the typed-error rules of §2.13: one closed enum, one variant per failure,
typed fields and no pre-formatted text.

```rust
pub enum VerifyError {
    DuplicateFunction { name: Name },                        // V01
    MissingEntryPoint { name: Name },                        // V02
    ExportNotFound { name: Name },                           // V03
    DuplicateExport { public_name: Name },                   // V04
    StrCeilingTooLarge { got: u64, max: u64 },               // V05
    StrLiteralTooLong { at: Location, len: u64, max: u64 },  // V06
    MisplacedBytesOperand { at: Location, operand: usize },  // V07
    BadImport { local_name: Name },                          // V08
    UnknownOp { at: Location },                              // V10
    ExperimentalOp { at: Location },                         // V10
    LoweredOnlyOp { at: Location },                          // V10
    ExtensionShadowsStandardOp { name: Name },               // V10
    MalformedBuiltinCall { at: Location },                   // V11
    WrongArity { at: Location, got: usize, min: usize, max: usize },          // V12
    WrongOperandKind { at: Location, operand: usize, want: Kind, got: Kind }, // V13
    DestMissing { at: Location },                            // V14
    DestForbidden { at: Location, dest: Name },              // V14
    MalformedLabel { at: Location },                         // V15
    DuplicateLabel { at: Location, label: Name, first: usize },               // V15
    BadBranchOperand { at: Location, operand: usize },       // V16
    UndefinedLabel { at: Location, label: Name },            // V17
    MalformedCatch { at: Location },                         // V18
    MissingLandingpad { at: Location, handler: Name },       // V18
    StrayLandingpad { at: Location },                        // V18
    UnknownCallee { at: Location, callee: Name },            // V19, V21
    CallArity { at: Location, callee: Name, got: usize, want: usize },        // V20
    UseBeforeDef { at: Location, variable: Name },           // V22
    EmptyBody { function: Name },                            // V23
    FallsOffEnd { at: Location },                            // V23
    BadTypeHint { at: Option<Location>, hint: Name },        // V24
    LimitExceeded { at: Option<Location>, limit: LimitId, got: u64, max: u64 }, // V25
    BadArrayHint { at: Location, hint: Name },               // V26
    BadTypeTarget { at: Location, target: Name },            // V27
    BadConstLiteral { at: Location, hint: Name },            // V28
    BadHostDecl { name: Name },                              // V29
    BadHostCall { at: Location },                            // V30
}

impl VerifyError {
    pub fn rule(&self) -> RuleId;                      // "V22"
    pub fn code(&self) -> ErrorCode;                   // "IIR-V022"
    pub fn trap_kind(&self) -> Option<TrapKind>;       // always None
}
```

`Name` is a bounded copy. `Location` is `{ function, index, op }` (§2.13 E2). Tests MUST assert on
the variant, `rule` or `code`, never on `Display` text.

### 2.3 Module rules

Rules V01 to V07 are every check `validate()` makes today (`module.rs:399-531`), except the two
branch and `catch` checks, which are V17 and V18.

| ID | Rule | Today |
|---|---|---|
| V01 | Function names are unique. | `validate()` |
| V02 | If `entry_point` is set, that function exists. | `validate()` |
| V03 | Every export names a function in this module. | `validate()` (LANG33) |
| V04 | No two exports share a `public_name()`. | `validate()` (LANG33) |
| V05 | `str_max_bytes`, if set, is at most `STR_MAX_BYTES`. | `str_ceiling_errors` |
| V06 | No `str_const` literal is longer than `str_ceiling()`. | `str_ceiling_errors` |
| V07 | `Operand::Bytes` appears only as the literal of `str_const`. | `bytes_operand_errors` |
| V08 | Import local names are unique and do not equal a local function name. | new |

### 2.4 Which ops exist

**One source.** `STANDARD_OPS` (`op_registry.rs:358`) is the only list of ops. There is no second
allow-list in `verify.rs`. #22812 moves every op in the table below that is not yet registered into
the registry: control flow, calls, memory, heap and concurrency. `is_known_op` is derived from it.

Each `OpSpec` (`op_registry.rs:258`) gains:

| Field | Values |
|---|---|
| `feature` | `Core`, `Dyn`, `Closures`, `Objects`, `Unwind`, `Coroutines`, `BigInt`, `TailCalls`, `Concurrency`, `HostFunctions` |
| `since` | the registry version that added the op |
| `lifecycle` | `experimental`, `stable` or `deprecated` |
| `lowered_only` | `true` if a `Portable` module MUST NOT hold the op (LANG108 §6.5) |
| `can_trap`, `has_effect` | read by optimizer passes (LANG108 §7.4, §11.3) |
| `tier` | `core`, `host` or `rich` (LANG83 A3) |
| `capabilities` | the set of host capabilities a `host` row needs, empty for all others. `host_call` is the one row whose set is per module: one entry for each declared function (LANG108 §17 DE12, HC03) |

The registry gains `REGISTRY_VERSION`.

`OpSpec` changes as follows.

- `arity: usize` becomes `min_srcs: usize` and `max_srcs: Option<usize>`. `None` means unbounded. For
  a `Builtin`, neither count includes the name.
- `dest: bool` becomes `dest: DestRule`, the enum `ExtensionOp` uses: `Required` (V14
  `DestMissing`), `Forbidden` (V14 `DestForbidden`), or `Optional` (`call`, `call_builtin` and
  `call_closure` only).
- `operand_types` holds one entry per operand up to `min_srcs`. A new
  `rest_type: Option<&'static str>` types every later operand.
- The operand vocabulary gains the codes of the table below (`v`, `var`, `bn`, `lbl`, `fn`, `name`,
  `type`). V13 maps each code to `Operand` variants.

Only two rules cannot be derived from a row: `const` (`Var` only with hint `symbol`) and the
`str_concat` exception. `deprecated` ops are accepted. Back-end `op_support` tables gain the new rows
mechanically.

**V10.** Every `instr.op` is exactly one of:

1. a `STANDARD_OPS` entry of kind `Op`; an `experimental` one only with `VerifyOptions.experimental`
   (else `ExperimentalOp`);
2. an extension op declared in `VerifyOptions`.

Anything else is `UnknownOp`. A registry `Builtin` name used as `instr.op` (for example `print_i64`)
is also `UnknownOp`.

At the `Portable` stage, a `lowered_only` op is `LoweredOnlyOp`. LANG108 §6.5 lists them: `gc_alloc`,
`gc_field_load`, `gc_field_store`, `gc_collect`, `safepoint`, `box`, `unbox`, `load_reg` and
`store_reg`. `alloc`, `field_load` and `field_store` are portable. A `call_builtin` to a name that is
not in the registry is lowered-only too (`LoweredOnlyOp`), and so is the type hint `any` (§2.9). From
the LANG108 §17.5 cutover, the only `call_builtin` a `Portable` module may hold is a `rich` row of
kind Builtin (else `LoweredOnlyOp`), and a `Core` module holds none. A column's `Lowered` IIR may
still use it for calls into its private runtime.

An `ExtensionOp` name MUST NOT equal a registry name. `vm-core` consults `extra_opcodes` before the
standard table (`dispatch.rs:2635`), so an extension could change what a standard op means.
`verify_with` reports it (`ExtensionShadowsStandardOp`) and `register_opcode` refuses it.

**Reserved ops.** `throw`, `catch`, `landingpad` and the concurrency ops are registered
`experimental`. Their shapes are not fixed (the rows and rules for them below are provisional), and
they are outside the pause-lift count (§9).

The registry rows #22812 adds or completes. Operand kinds:

| Code | Meaning |
|---|---|
| `v` | value: `Var`, `Int`, `Float`, `Bool` or `Str` |
| `var` | `Operand::Var` naming a register |
| `bn` | `Operand::Var` naming a builtin (`vm-core` reads `as_var()` only, `dispatch.rs:2085`) |
| `lbl` | `Operand::Var` naming a label |
| `fn` | a function name: `Operand::Var`, or `Operand::Str` for `alloc_closure` |
| `name` | a name that is not a register: `Var` or `Str` |
| `kind` | `Operand::Str` naming an exception kind |
| `type` | `Operand::Str` naming a type (the second operand of `cast` and `type_assert`) |

| Op | `srcs` | `dest` | In `is_known_op`? | `vm-core` runs it? |
|---|---|---|---|---|
| `const` | 1 literal, or `Var` symbol name when hint is `symbol` | yes | yes | yes |
| `mov` | `v` | yes | **no** | yes |
| `and` `or` `xor` `shl` `shr` | `v, v` | yes | yes | yes |
| `not` | `v` | yes | yes | yes |
| `label` | `lbl` | no | yes | yes |
| `jmp` | `lbl` | no | yes | yes |
| `jmp_if_true` `jmp_if_false` | `var, lbl` | no | yes | yes |
| `ret` | `v` | no | yes | yes |
| `ret_void` | none | no | yes | yes |
| `call` | `fn, v*` | optional | yes | yes |
| `call_builtin` | `bn, v*` | optional (V11) | yes | yes |
| `load_reg` `load_mem` | `v` | yes | yes | yes |
| `store_reg` `store_mem` | `v, v` | no | yes | yes |
| `global_load` | `name` | yes | yes | yes |
| `global_store` | `name, v` | no | yes | yes |
| `alloc_bytes` | `v` | yes | **no** | yes (a stub that returns 0) |
| `load_byte` | `v, v` | yes | **no** | yes |
| `store_byte` | `v, v, v` | no | **no** | yes |
| `alloc_array` | `v` | yes | yes | yes |
| `array_len` | `v` | yes | yes | yes |
| `array_get` | `v, v` | yes | yes | yes |
| `array_set` | `v, v, v` | no | yes | yes |
| `alloc` | `v` (0 operands is a deprecated form, LANG83 A2) | yes | yes | yes |
| `gc_alloc` | `v*` (0 to 2) | yes | **no** | yes |
| `field_load` `gc_field_load` | `v, v` | yes | `field_load` only | yes |
| `field_store` `gc_field_store` | `v, v, v` | no | `field_store` only | yes |
| `is_null` `box` `unbox` | `v` | yes | yes | yes |
| `safepoint` | none | no | yes | yes |
| `gc_collect` | none | no | **no** | yes |
| `io_in` | `v` | yes | yes | yes |
| `io_out` | `v, v` | no | yes | yes |
| `cast` | `v`, then optional type name | yes | yes | yes |
| `type_assert` | `v`, then optional type name | no | yes | yes |
| `throw` | `v` | no | yes | no |
| `catch` | `kind, lbl, lbl` | no | yes | no |
| `landingpad` | none | yes | yes | no |
| `alloc_closure` | `fn, v*` | yes | yes | no |
| `call_closure` | `v, v*` | optional | yes | no |
| `task_*` `group_*` `chan_*` `select_*` | as `is_concurrency` lists them | per op | yes | no |

Sources: `opcodes.rs:1077-1099` (`is_known_op`), `vm-core/src/dispatch.rs:2468-2570` (the dispatch
table), `iir-linker/src/merge.rs:497-503` (function-name slots).

The arity of each concurrency op is not recorded in the files read for this spec. The implementer of
#22812 MUST take it from LANG28 and the emitting code, and add it to the table above in the same PR.

Three notes on the table.

- **Disagreement.** `is_known_op` does not list `mov`, `alloc_bytes`, `load_byte`, `store_byte`,
  `gc_alloc`, `gc_field_load`, `gc_field_store` or `gc_collect`, yet `vm-core` executes them and
  front ends emit several (#22834). Registering them fixes it.
- **Naming.** `ret_void` starts with the dispatch prefix `ret_` (`op_registry.rs:540`), so the
  registry's name rule rejects it. #22812 adds it to `GRANDFATHERED_PREFIXED_NAMES` (`:551`).
  `ret_void` is a member of the family `ret_` dispatches, like `cmp_*`. #22812 updates the
  constant's doc comment and adds a test that every back end with a `ret_` arm handles `ret_void`
  first.
- `verify` checks that a module is well formed. It does not say that every column can lower every
  op. A column that cannot MUST refuse with a typed error (LANG83 "Backend contract").
- Front-end pseudo-ops (for example `apply` in `mccarthy-lisp-iir-compiler`) are not in the
  registry. They MUST be lowered before the front end's exit, where the `Portable` stage (§2.11)
  rejects them.

### 2.5 Shape rules

| ID | Rule |
|---|---|
| V11 | `call_builtin` `srcs[0]` is `Operand::Var` naming the builtin. If the name is a registry entry, `Builtin` **or `Op`**, V12 to V14 apply to the remaining operands (that entry's arity and operand kinds; arity excludes the name), except that `dest` MAY be absent. If it is not in the registry, the `Portable` stage refuses it (§2.4); at a `Lowered` stage only the name is checked, and an unbound builtin is a typed run-time error. |
| V12 | Operand count is within the registry row's range. |
| V13 | Operand kinds match. Registry `operand_types` map as follows: `int`, `i64`: `Var` or `Int`. `f64`: `Var` or `Float`. `num`: `Var`, `Int` or `Float`, plus `Bool` for `cmp_eq` and `cmp_ne`. `str`: `Var` or `Str`. `dyn`: `Var`. `literal`: `Str`, or `Bytes` for `str_const`. `kind`: `Str` in the closed trap table (`exception_kind::is_trap_kind`). |
| V14 | `dest` is present if the registry row requires it, absent if it forbids it. |

**The `Op` form of `call_builtin`.** `twig-aot` lowers three string ops to builtin calls
(`twig-aot/src/lib.rs:3949`, `:4007`, `:4061`: `str_concat`, `str_slice`, `str_index`).

**Temporary exception (#22862).** Until #22862 is fixed, `str_concat` in this form MAY carry a third integer operand, the string ceiling, which
`twig-aot` appends. The registry arity of `str_concat` is 2 (`op_registry.rs:380`). The exception
applies only at `Lowered(NativeAot)`, never at `Portable`. The PR that closes #22862 removes it from
this spec and from `verify`.

**`ret` has exactly one operand.** A `ret` with none is `WrongArity`; use `ret_void`. `vm-core`
accepts a bare `ret` (`dispatch.rs:782`) and `twig-dap` emits it (`twig-dap/src/lib.rs:457`, `:607`,
`:625`). `twig-dap` is a known fix.

`verify` checks literal kinds. It does not type-check variables. The run-time type of a `Var` is the
consumer's job.

### 2.6 Labels and branches

| ID | Rule |
|---|---|
| V15 | `label` has exactly one `Var` operand. Label names are unique within a function. |
| V16 | **The canonical branch-label position is `srcs[0]` for `jmp` and `srcs[1]` for `jmp_if_true` and `jmp_if_false`.** The operand is a `Var`. The `jmp_if_*` operands are `var, lbl`: the condition is a `Var` too (the Wasm, CIL and BEAM lowerers require one: `iir-to-wasm/src/lower.rs:3145`, `iir-to-cil-bytecode/src/lower.rs:1100`, `iir-to-beam/src/lower.rs:4280`). |
| V17 | Every branch label names a `label` in the same function. |
| V18 | (Provisional, §2.4.) `catch` is `(kind, try_end_label, handler_label)`. `srcs[0]` is a trap kind, `"Trap"` or `"*"`. `srcs[1]` and `srcs[2]` name labels in the same function, and the `try_end_label` comes after the `catch`. The handler label is immediately followed by `landingpad`. `landingpad` appears nowhere else. |

**Disagreement behind V16.** `validate()` reads the label from `srcs.last()` (`module.rs:437`).
`vm-core` reads `srcs.get(1)` (`dispatch.rs:714`, `:748`). LANG01's table says `(cond, label)`. A
three-operand `jmp_if_true c, a, b` passes `validate()` against `b` and jumps to `a`. The decision
is `srcs[1]`, with arity exactly 2 (V12).

**Duplicate labels.** `vm-core` takes the first one (`function.rs:246`). `validate()` collects into
a map, so the last one wins (`module.rs:427-434`). V15 refuses them.

The BEAM lowerer also reads the `jmp_if_*` label from `srcs.last()` (`lower.rs:4280`); with arity
exactly 2 the two positions are the same.

### 2.7 Calls

| ID | Rule |
|---|---|
| V19 | `call` `srcs[0]` names a function in this module, or the local name of one of its imports. |
| V20 | For a local callee, the number of arguments equals the number of parameters. |
| V21 | `alloc_closure` and the spawn ops name a local function or an import local name in their function-name slot. |

For an import, V20 is **deferred to the linker**. An `IIRImport` does not carry the callee's
parameter list in the importing module. The linker already refuses undeclared callees
(`iir-linker/src/resolve.rs:223`). The linker MUST call `verify` on the merged module, which applies
V20 to every call.

Today `vm-core` drops extra arguments and leaves missing parameters unset (`dispatch.rs`,
`handle_call`, `.take(n_params)`). V20 refuses both.

### 2.8 Flow rules

**V22, def-before-use.** This is a forward data-flow analysis over the function's control-flow
graph. It is **definite assignment**: a use is valid only if every path from the entry to it assigns
the variable.

- **Blocks.** Split at each `label` and after every terminator or conditional branch.
- **Initial state.** IN(entry) is the parameters. IN of every other block starts at ⊤ (all names).
- **Solve.** Run a worklist to a fixed point with IN(b) = ∩ OUT(preds). A block still at ⊤ is
  unreachable. Bound: O(blocks × ⌈names/64⌉ × edges).
- **Edges.** Fall-through and branch targets. There is no implicit fall-through after a terminator,
  so a label reached only by jumps takes the intersection of its jump sources.
- **Exceptions.** A `catch` protects the positional range `[catch_idx, index(try_end_label))`.
  IN(handler) is the ∩ of the IN-state of every instruction in that range. (The state at the `catch`
  alone is unsound when a jump enters the range.)
- **Transfer.** An instruction adds its `dest`. `landingpad` defines its `dest`. A `call`'s `dest`
  is defined after the call.
- **Uses.** Every `Var` operand in a value position. Labels, function names, builtin names, global
  names, type names and symbol literals are not uses.
- Unreachable instructions are not checked for V22 or V23. All other rules still apply to them.

It is not SSA. A variable MAY be assigned more than once. LANG01 calls `dest` "the SSA variable",
but front ends reassign variables in loops and `vm-core` allows it (`frame.rs`, `assign`).

`load_reg` and `store_reg` reach registers by index. V22 does not track them. A slot written only by
`store_reg` and read by name is a `UseBeforeDef`.

**V23, no falling off the end.** A function body is non-empty. If the last instruction is
reachable, it is `ret`, `ret_void`, `jmp`, `trap` or `throw` (`opcodes::is_terminator`,
`opcodes.rs:461`). Today `vm-core` silently pops the frame and writes nothing to the caller's `dest`
(`dispatch.rs:2608-2611`).

### 2.9 Type hints

**V24.** `type_hint`, parameter types and `return_type` each parse as:

```text
T := "u4" | "u8" | "u16" | "u32" | "u64" | "i8" | "i16" | "i32" | "i64"
   | "f32" | "f64" | "bool" | "str" | "any" | "dyn" | "void" | "symbol" | "closure"
   | "ref<" (T | "exception" | Name) ">" | "array<" T ">"
   | "task<" T ">" | "channel<" T ">" | "option<" T ">"
   | "task_group" | "select_set" | "cancel_token" | "deadline"
```

- `Name` is a non-empty heap-kind name of ASCII letters, digits and `_`. At the `Portable` stage,
  `ref<Name>` is valid only when `Name` is a record type the module declares, or `any` or
  `exception` (LANG108 §6.5). Any other heap-kind name, such as `ref<LispyPair>`, is a leak (#22858)
  and is `BadTypeHint` there.
- The grammar is versioned with the registry (`REGISTRY_VERSION`, §2.4). A new hint is a new
  version.
- `dyn` means a tagged dynamic value (LANG85 §2.1). `any` keeps its machine meaning.
- Nesting depth is at most 16.
- The hint `any` is lowered-only (LANG108 §6.5): at the `Portable` stage it is `BadTypeHint`.
  `ref<any>` is not affected.
- The concurrency hints are those of `opcodes::is_concurrency_type` (`opcodes.rs:982-989`; the
  prefixes are at `:924-926`).
- `u64` is **not** valid on integer arithmetic, compare or shift ops (`BadTypeHint`) until an
  unsigned family exists (§3.5). No front end emits it. It stays valid elsewhere.
- An `int_*_wrap` op needs a concrete integer hint (`u4` to `u32`, `i8` to `i64`). `any` is
  `BadTypeHint`. An `i64_*_overflows` op has the hint `bool`.
- `polymorphic` is a profiler value for `observed_type`. It is not a valid `type_hint`.
- `void` is not valid on an instruction that has a `dest`.

**Rules from [LANG83](LANG83-iir-standard-operation-registry.md) amendment A2.**

| ID | Rule |
|---|---|
| V26 | The `type_hint` of `alloc_array` is `array<T>`. |
| V27 | The target `T` of `cast` and `type_assert` is `srcs[1]` (`Operand::Str`) when present, else the `type_hint`. When both are present they are equal. `T` is in A2's list for that op. |
| V28 | A `const` with a narrow hint (`u4 u8 u16 u32 i8 i16 i32`) has a literal inside that type's range. A `const` with a `ref<…>` hint has no integer literal other than `0`, which means `Null`. |
| V29 | Host-function declarations are well formed: each name matches the grammar of LANG108 HC02, is at most 4,096 bytes, is unique, does not start with `__prelude_`, is not a registry name and is not in `REMOVED_BUILTINS`, the frozen list written at the cutover (LANG108 HC08); each parameter type and the result type is one HC02 allows. At most 65,536 declarations. |
| V30 | `host_call` `srcs[0]` is a `Var` naming a declared host function. The number of the other operands equals the declared parameter count, a literal operand fits its parameter type, and `dest` is present exactly when the declared result is not `void`, with the result type as its hint. |

**Disagreement.** `CONCRETE_TYPES` (`opcodes.rs:93-98`) omits `u4`, which `vm-core` masks
(`dispatch.rs:213`) and Nib front ends use. The corpus run of
#22813 may find more hints. Each one is either added here by a spec change or
filed as a front-end bug.

### 2.10 Ceilings

**V25.** Exceeding any ceiling is `LimitExceeded`.

| Item | Ceiling | Source |
|---|---|---|
| distinct registers per function (params plus `dest` names) | 65,536 | `VMFrame::MAX_FRAME_REGISTERS` (`frame.rs:343`) |
| `register_count` | 65,536 | same |
| literal index of `load_reg` / `store_reg` | 0 to 65,535 | `MAX_REGISTER_IDX` in `dispatch.rs` |
| functions per module | 65,536 | proposed (§10) |
| instructions per function | 1,048,576 | proposed (§10) |
| operands per instruction | 65,536 | proposed (§10) |
| bytes per identifier | 4,096 | proposed (§10) |
| bytes per type hint | 4,096 | proposed (§10) |
| parameters per function | 65,536 | proposed (§10) |

`verify` MUST use the constant from one place. There are three copies of 65,536 today:
`VMFrame::MAX_FRAME_REGISTERS` (`frame.rs:343`), `MAX_REGISTER_IDX`, which derives from it
(`dispatch.rs:814`), and `MAX_SAFE_PREALLOC` (`serialise.rs:172`). `vm-core` and `interpreter-ir`
MUST NOT hold independent copies.

`deserialise` today **lowers** a larger `register_count` to 65,536 without saying so
(`serialise.rs:605`). It MUST refuse instead (#22837). The other direction also fails: `serialise`
panics through `.expect` on a `register_count` or instruction count above `u32::MAX`
(`serialise.rs:323-329`). It MUST return a typed error (P1, #22856).

### 2.11 Three stages, `VerifiedModule`, and who MUST call `verify`

There are three stages. [LANG108](LANG108-iir-universal-target.md) §17 defines `Core` and the shared
lowering layer that produces it.

| Stage | Where | Checks |
|---|---|---|
| `Portable` | at front-end exit, on what the front end actually emits, and on the output of every portable pass | V01 to V30 against the registry; `lowered_only` ops and hints are refused (§2.4, §2.9), and so is any use of a `__prelude_` name |
| `Core` | on the output of the shared lowering layer and of every core pass, before anything runs or lowers the module | the `Portable` rules as amended by LANG108 §17 DE08: no `rich` row, no `call_builtin`, shipped prelude code byte for byte |
| `Lowered(column)` | after that column's lowering, before anything consumes the column IIR | V01 to V30 with `lowered_only` forms allowed, plus the column's op-support, feature, type and limit tables |

A consumer MUST verify before its first effect: before running, compiling, emitting or writing
anything. This is enforced by type, not by call-site obligations. `VerifiedModule` is a typestate
generic over the stage:

```rust
pub trait Stage: sealed::Sealed {}
pub struct Portable;                             // impl Stage
pub struct Core;                                 // impl Stage
pub struct Lowered { column: ColumnId }          // impl Stage; private field

pub struct VerifiedModule<S: Stage> { module: IIRModule, stage: S }   // private fields

// The only constructors.
pub fn verify_portable(module: IIRModule)
    -> Result<VerifiedModule<Portable>, VerifyError>;
/// For the shared lowering layer's output: no function outside the prelude
/// touches a `__prelude_` global.
pub fn verify_core(module: IIRModule)
    -> Result<VerifiedModule<Core>, VerifyError>;
/// For a core pass, which may have inlined prelude code into its callers: a
/// user function may access a `__prelude_` global only if `input` shows it
/// reaching that access through direct calls (LANG108 §17.2).
pub fn verify_core_pass(input: &VerifiedModule<Core>, output: IIRModule)
    -> Result<VerifiedModule<Core>, VerifyError>;
pub fn lower_verify(…, column: ColumnId)         // …: the column-lowered module and its options
    -> Result<VerifiedModule<Lowered>, VerifyError>;

impl<S: Stage> VerifiedModule<S> {
    pub fn module(&self) -> &IIRModule;
    pub fn into_module(self) -> IIRModule;       // gives up the proof
    pub fn profile_slots_mut(&mut self) -> ProfileSlots<'_>;  // profiler fields only
}

impl VerifiedModule<Core> {
    /// Derived from the host ops and host-function declarations present (LANG108 §17 DE12, HC03).
    pub fn required_capabilities(&self) -> CapabilitySet;
}

impl VerifiedModule<Lowered> {
    pub fn column(&self) -> ColumnId;            // the column it passed
}
```

The stage is in the type, so there is no `stage` field to test at run time. Only the column is a
value. `StageId` (§2.1) is the matching run-time choice that `verify_with` takes.

The constructors run the rules of §2.1. Their `VerifyError` is the first error in the report's
order. A tool that wants every error calls `verify_with`.

`verify_portable` takes no options. So a `VerifiedModule<Portable>` never holds an `experimental` op
or an extension op. Those opt-ins reach only `verify_with` and `lower_verify`.

Verification happens once, when the value is built. Calling `verify` on every run would cost
O(module) per call: `VMCore::execute` takes `&mut IIRModule` (`core.rs:448`) and is called
repeatedly. The `&mut` exists for profiler feedback, which `profile_slots_mut` provides without
letting a caller change instructions.

**Engines take `Core`.** `IirEngine::run` takes `&VerifiedModule<Core>` (§3.2). An engine
that needs column IIR lowers privately and calls `lower_verify` for its own column. `vm-core`'s own
entry point, for example, requires a `VerifiedModule<Lowered>` whose `column()` is the VM. Such
internal APIs are not part of the engine interface.

| Entry point | Location | Requires or builds |
|---|---|---|
| every front end's exit | `*-iir-compiler` | builds `Portable`; the builder or driver calls `verify_portable`, because a front end does not depend on `interpreter-ir` (LANG108 FI04) |
| the shared lowering layer | `iir-builtin-lowering` | takes `Portable`; builds `Core` with `verify_core` |
| `IirEngine::run` | `interpreter-ir` (new) | requires `Core` |
| `VMCore::execute`, `execute_traced` | `vm-core/src/core.rs:448`, `:557` | engine-internal: requires `Lowered` (VM), built with its `extra_opcodes` as `extension_ops`; keeps the register-budget check |
| `JITCore::execute_with_jit`, `compile`, `execute` | `jit-core/src/core.rs:200`, `:246`, `:266` | engine-internal: requires `Lowered` (JIT) |
| `AOTCore::compile` | `aot-core/src/core.rs:130` | requires `Lowered` (its column) |
| every `lang_aot::compile_*` that takes or builds a module | `lang-aot/src/lib.rs:1139-3240` | starts from `Portable`; runs the shared lowering to `Core`; calls `lower_verify` after the column's lowering passes |
| `twig-aot` `compile_module_to_*` | called from `lang-aot` | requires `Lowered` (its column) |
| `lower_iir_to_llvm` / `_wasm` / `_jvm` / `_cil` / `_beam` | `iir-to-*/src` | require `Lowered` (their column), as do their `validate_for_*` functions |
| `iir_linker::link` | `iir-linker` | checks inputs without V19 for imports, then builds `Portable` from the merged output |
| `serialise::deserialise` | `interpreter-ir/src/serialise.rs:482` | decode, then `verify_portable`; a second name, `deserialise_unverified`, is for tools and fuzzers only |

**Rewriting passes.** A pass (`IirPass`, LANG108 §7.1) takes a `VerifiedModule<Portable>` and
returns a `VerifiedModule<Portable>`. It re-verifies with `verify_portable` before it returns. A core
pass (LANG108 §17 CL08) does the same over `Core`, with `verify_core_pass`. A
rewrite function inside a pass MAY return a plain `IIRModule`; that value does not leave the pass.
A pass that cannot handle a module returns a typed `PassError` and leaves the input unchanged. The
input is borrowed, so an error cannot damage it.

Column lowering (`iir-builtin-lowering`, the `lang-aot` `lower_*` passes) is not an `IirPass`. Its
output is checked by `lower_verify`.

A module changed after it was verified (REPL `add_or_replace`) is unwrapped and verified again. No
"already verified" flag is stored on `IIRModule`.

### 2.12 When a front end's output is rejected

**Order of work.** `verify` and the corpus report (step 1 of #22813) land first. The enforcement PRs
follow. The sequence is PR order; there is no flag that turns enforcement on or off.

The implementer of #22813 runs every front end's corpus through `verify`, at both stages.
Lowered-only forms that front ends emit today are rejections at `Portable`, handled as below (LANG108
§6.5).

1. A rejection is a **front-end bug**. File it, with the rule ID and a minimal source program.
2. **A rule is never loosened to let output through.**
3. A rule that is itself wrong is changed only by a change to this spec, reviewed on its own, with
   the reason recorded.
4. Until the front end is fixed, its failing programs are cells in the ledger with an issue link.
   There is no skip flag and no environment variable that turns `verify` off.

### 2.13 Everything is a typed error (owner decision)

This applies to every layer of the pipeline, not only `verify`.

| ID | Rule |
|---|---|
| E1 | One closed enum per layer: `DecodeError`, `VerifyError`, `LinkError`, `PassError`, `LowerError` (one per back end), `VmError`, `JitError`, `AotError`, `SemError`,
`EngineError` (the `IirEngine` boundary; engine-neutral, see E8). The native JIT tier (LANG109) adds `SealError`, `CodeMemoryError`, `EntryError` and `TierRefusal`; its lowering errors are the back ends' `LowerError`, not `JitError`. No `Custom(String)`, `Other`, `Box<dyn Error>`, `Vec<String>` or newtype-over-`String` variants. Today's offenders include `VMError::Custom` (`vm-core/src/errors.rs:118`), `DeserialiseError(String)` (`serialise.rs:398`) and `validate() -> Vec<String>` (`module.rs:399`). |
| E2 | Every variant carries `at: Location { function, index, op }`, optional only for module-level errors, and the offending values as typed fields, not pre-formatted text. |
| E3 | `Display` is two sentences: what happened, with the values, then the likely cause. Example: "add overflowed i8: 100 + 100 = 200 is outside -128..=127. Use int_add_wrap if wrapping is intended." |
| E4 | `fn code(&self) -> ErrorCode`: stable, append-only, in the form `IIR-<L><nnn>` (for example `IIR-V022`, `IIR-T005`), where `<L>` is a layer letter. One table lives in `interpreter-ir`. The native tier's letters are `L` for every back end's `LowerError` variant (one number space), `Z` for `SealError`, `C` for `CodeMemoryError`, `N` for `EntryError` and `R` for `TierRefusal`. Codes that cross `IirEngine` use the engine-neutral letter `E` (E8). A test checks that codes are unique and that every variant has a message. |
| E5 | `fn trap_kind(&self) -> Option<TrapKind>`. Only program faults map to trap kinds. Budget, depth, host and internal-invariant errors return `None` and are their own variants: `StepBudgetExceeded`, `CallDepthExceeded`, `OutOfMemory`, `Host(..)`, `Internal(InvariantId)`. These are layer variants; at the `IirEngine` boundary a budget is an `Ending` (§3.2) and an internal failure is neutral (E8). |
| E6 | A shrink-only ratchet counts stringly variants per crate. It runs as G01 says. |
| E7 | **Cross-column surface.** The trap **kind** is mandatory in every column. Through `IirEngine` it is **only** in `Outcome` (`Ending::Trapped`, §3.2): an engine MUST NOT write a `trap:` line, or any other report of a trap, to an output interface. The **driver** (the composition root) prints the human line `trap: <kind>` to stderr from `Outcome`. A compiled artifact has no driver, so it reports through its column's LANG83 channel: it prints its own stderr line `trap: <kind>` through its runtime's output interface (§6.2), or uses the JVM/CLR exception message, the BEAM atom or the Wasm `__trap` id. The location is mandatory in the VM, JIT and oracle, and optional in AOT columns. |
| E7a | **Budget endings in a compiled artifact.** An artifact that ends by a budget rather than a trap (`HeapLimitExceeded`, `OutOfFuel`, `CallDepthExceeded`) prints `ending: <Ending>` to stderr through the same channel, and never a `trap:` line. A column's strict parser recognises `trap: <kind>` and `ending: <Ending>`; any other final report is `crash`. The line is removed from the compared stderr in both cases. Exit status is not compared. |
| E8 | **Engine-neutral boundary.** `EngineError`, `Outcome` and their codes come from one engine-neutral table in `interpreter-ir`. A layer-specific error or code (`VmError`, `JitError`, `Internal`) never crosses `IirEngine`: the engine maps it to a neutral one. The `Location` and value fields of an error are **diagnostics**: they are unspecified, and they change under optimization. Nothing compares them across engines. |
| E9 | **Diagnostics stay at the root.** The diagnostics interface is readable only by composition roots and per-engine tests. No test under the swap drill (LANG108 §8.4) asserts on it, and an engine MAY return nothing. No host call and no diagnostic exposes an engine's identity to a program. |

The ledger compares `(ending, kind, stdout, stderr)` only (§4), never exit codes, which differ across
abort, JVM and CLR. For an engine column the harness compares `Outcome.trap` (the kind in
`Ending::Trapped`) with the oracle's, and never strips anything from the engine's stderr. For an
artifact column, that column has one strict parser for its trap channel; anything it cannot parse is
`crash`. The parser takes the trap kind from the channel and removes the channel's `trap:` line from
stderr, because it is not program output (LANG108 §8.2), before the program's stderr bytes are
compared.

## 3. Reference semantics: `iir-semantics`

### 3.1 Scope

A new crate, `code/packages/rust/iir-semantics`. It is small and slow on purpose. It favours one
obvious line per rule over speed.

The oracle's scope is set by the registry and the normative sources of §3.9, **never by what
`vm-core` does**.

In scope:

- every non-experimental, portable `core` and `host` `STANDARD_OPS` entry that has a normative source (§3.9),
  including control flow and `call`;
- **closures and cells** (`alloc_closure`, `call_closure`, and the heap cell ops). The Twig lane
  depends on them, so they are covered before the pause lifts (§9);
- every LANG83 trap kind;
- ordered output.

The oracle runs `Core` modules, so a `rich` form reaches it as its core prelude function.

Not in the first version: the reserved ops (`throw`, `catch`, `landingpad`, concurrency, §2.4)
and any op with no normative source. For these the oracle returns `SemError::Unsupported`. The harness
lists such programs as a coverage gap. It never counts them as passing.

### 3.2 Interface

```rust
pub fn run(module: &VerifiedModule<Core>, entry: &str, args: &[Value],
           input: Option<&mut dyn ByteInput>, stdout: Option<&mut dyn ByteOutput>,
           stderr: Option<&mut dyn ByteOutput>, ports: Option<&mut dyn Ports>,
           host: Option<&mut dyn HostFunctions>,
           limits: Limits) -> Result<Outcome, SemError>;

pub struct Limits { pub fuel: u64, pub max_call_depth: u32, pub max_heap_bytes: u64 }
pub struct Outcome { pub result: Ending, pub stdout: Vec<u8>, pub stderr: Vec<u8> }
pub enum Ending {
    Returned(Option<Value>),
    Trapped(TrapKind),
    OutOfFuel,
    CallDepthExceeded,
    HeapLimitExceeded,
    Refused { reason: RefusalReason },  // LANG108 §4.3
}
pub enum SemError {
    Unsupported { at: Location },
    Undefined { at: Location, case: UndefinedCase },
    /// `at` is `None` before the first instruction; `name` is the host function, if one is involved.
    Host { at: Option<Location>, name: Option<Name>, error: HostError },
    Internal(InvariantId),
}

/// The program's input, as bytes. A host opens it in binary mode.
pub trait ByteInput {
    /// `Ok(None)` is end of input. The engine does not call again after it.
    fn read_byte(&mut self) -> Result<Option<u8>, HostError>;
}
/// One output stream. `stdout` and `stderr` are two separate injections.
pub trait ByteOutput {
    /// Writes all of `bytes`, in order, or fails.
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), HostError>;
    fn flush(&mut self) -> Result<(), HostError>;
}
pub trait Ports {
    fn io_in(&mut self, port: i64) -> Result<Value, HostError>;
    fn io_out(&mut self, port: i64, value: &Value) -> Result<(), HostError>;
}
/// The embedding application's own functions (LANG108 §17 HF rules).
pub trait HostFunctions {
    /// The signature the embedder binds for `id`, or `None` if it binds none.
    fn signature(&self, id: &str) -> Option<HostSignature>;
    /// `Ok(None)` exactly when the signature's result is `None`; anything else is `BadResult`.
    fn call(&mut self, id: &str, args: &[Value]) -> Result<Option<Value>, HostError>;
}
pub struct HostSignature { pub params: Vec<HostType>, pub result: Option<HostType> }  // None: void
/// One variant for each existing type hint (§2.9) that may cross: "u8" to "u64", "i8" to "i64",
/// "f64", "bool", "str" and "dyn".
pub enum HostType { U8, U16, U32, U64, I8, I16, I32, I64, F64, Bool, Str, Dyn }
/// `IIRModule::host_functions: Vec<HostFunctionDecl>` (LANG108 §4.1, §17 HC02).
pub struct HostFunctionDecl { pub name: String, pub signature: HostSignature }
pub enum HostError {                                     // LANG83 A3
    ReadFailed, WriteFailed, Denied, Unbound, SignatureMismatch, CallFailed, BadResult,
}
```

`ByteInput`, `ByteOutput` and `Ports` are the narrow interfaces for input, output and ports. There is
no single `Host` object (PI05): each is injected on its own, and `None` means not granted. LANG108
§17 DE11 to DE13 fix the grants, the capability manifest and the flush rules. None of those three has
a method for a builtin: engines have none (§17.1). `HostFunctions` is the fourth injection, for an
embedding application's own functions (LANG108 HF rules). `read_byte` replaces the earlier `read_input(InputRequest)`: parsing lines and
numbers is IIR in the core prelude, not a host's job. The bytes of each output stream, in order, are
part of the observable contract (LANG108 §8.2). The two streams are compared separately: how they
interleave, and how writes are chunked, are unspecified. Only program output goes through them. An
engine never writes a `trap:` line to them; the trap kind is in `Outcome` only (§2.13 E7). The oracle
has no default host (CLAUDE.md rule 17). `fuel` is one unit per executed instruction.

`ByteInput`, `ByteOutput`, `Ports`, `HostFunctions`, `HostSignature`, `HostType`, `HostFunctionDecl`, `HostError`, `Limits`, `Outcome`, `Ending`, `EngineError` and the
contract `Value` they use live in
`interpreter-ir`, so that every engine can use them. The oracle's internal representation of the
values of §3.3 is private and does not cross the boundary. `run` is the oracle's own API. The harness
and every driver reach the oracle, `vm-core` and `jit-core` only through `IirEngine` (#22859 HL-1,
LANG108 §8.1). The trait lives in `interpreter-ir`, and `IirEngine::run` takes
`&VerifiedModule<Core>`. Any lowering an engine needs is private to it (§2.11).

**Limits and endings.** Exceeding `fuel`, `max_call_depth` or `max_heap_bytes` is a typed budget
outcome: `OutOfFuel`, `CallDepthExceeded` or `HeapLimitExceeded`. Where a limit is hit is not
observable, because engines count differently: an `out-of-fuel` expectation means "does not finish
within the budget". A column passes with any typed budget outcome and a prefix of each output
stream. The step number is never compared.

`Refused { reason }` is a typed refusal at the engine boundary. It is allowed **only** for
`experimental` features and published limits: an engine in the swap set MUST accept every module
that uses only `stable` features (LANG108 HL16).

**Errors at the boundary.** `EngineError` covers what is not an outcome of the program: a host
failure, an internal failure of the engine, and, for the oracle, a `SemError::Unsupported` or
`Undefined` gap. Its codes are engine-neutral (§2.13 E8).

The oracle holds no state between calls. Each `IirEngine::run` starts from fresh program state
(LANG108 §8.1). `vm-core` keeps globals and memory across calls of its internal entry point, so its
engine adapter MUST use a **fresh VM for each run**.

### 3.3 Value model

| Value | Notes |
|---|---|
| `Int(i64)` | every integer width is held in 64 bits |
| `Float(f64)` | compare results bit for bit; all NaNs are one NaN |
| `Bool(bool)` | a comparison MAY appear as 0/1 in a column; the harness normalises where LANG83 allows both |
| `Str(bytes)` | immutable bytes, no encoding (LANG83 "What a string is in the IIR") |
| `Null` | |
| `Symbol(name)` | compared by name, not by intern id |
| `Ref(object)` | an abstract heap object; identity only, no address |
| `Array(object)` | |
| `Dyn` | an abstract kind plus payload (`Int` holding a full `i64`, `Nil`, `Pair`, `Symbol`). The LANG83 PR7f tagged word is a **column representation**, not the meaning: a value it cannot hold is that column's typed refusal (`Ending::Refused`, a published limit), never `Trap.Overflow` |

The oracle has no garbage collector. A collection MUST NOT change a result. `safepoint` and
`gc_collect` are lowered-only (§2.4), so the oracle never sees them.

### 3.4 Full width

The oracle reports the whole value. It never reduces a result to an exit code. A column that can
only report 8 bits is handled by the harness (§4.3).

### 3.5 Integer overflow

Integer overflow traps (owner decision on #22579, 2026-12-25). LANG83 amendment A1 is the normative
text; this section restates it.

**Three families.**

| Need | Ops | Users |
|---|---|---|
| trap (the default) | `add sub mul neg div mod shl shr` | ALGOL, COBOL, BASIC, typed Twig |
| wrap | `int_add_wrap int_sub_wrap int_mul_wrap int_neg_wrap int_shl_wrap` | Nib, Oct, Tetrad, Lua, Brainfuck |
| promote check | `i64_add_overflows i64_sub_overflows i64_mul_overflows i64_neg_overflows`, each returning `bool` | Smalltalk, Python, Ruby and Lisp promotion to bignums |

- **Checked ops.** Let `T` be the instruction's `type_hint`, one of `u4 u8 u16 u32 i8 i16 i32 i64`
  (untyped, or `any` at a `Lowered` stage, means `i64`). If the exact mathematical result is outside `T`'s range, `add sub
  mul neg` raise `Trap.Overflow`. Float operands follow IEEE and never trap.
- **`u64`.** It is not a valid hint on integer arithmetic, compare or shift ops (`BadTypeHint`)
  until an unsigned family exists. No front end emits `"u64"`.
- **`div` and `mod`.** `div`: a zero divisor raises `Trap.DivZero`; `MIN / -1`, or any quotient
  outside `T`, raises `Trap.Overflow`. `mod`: zero raises `Trap.DivZero`; `MIN mod -1` is 0. This
  matches `i64_div_floor` and `i64_mod_floor`. A `mod` result outside `T` raises `Trap.Overflow` (LANG83 A2).
- **Shifts.** `shl`: an amount outside `0..=N-1` raises `Trap.Overflow`, and so does a result
  outside `T`. `shr`: the same amount rule; it is an arithmetic shift of the exact value, and a
  result outside `T` raises `Trap.Overflow`.
- **Narrow ranges.** LANG83 A2 is the normative text for the narrow-range invariant: every narrow
  definition is in range (checked, trapping or reducing as the op says), and every op reads its
  operands as their exact values. So no operand is undefined, whatever the hint. `verify` proves only
  the `const` case (V28).
- **Wrap ops.** `add_wrap` would be an illegal name: LANG83's naming rule and `DISPATCH_PREFIXES`
  (`op_registry.rs:540`) would make native back ends read it as `add` with type suffix `wrap`. Each
  `int_*_wrap` op reduces its result modulo 2^N, zero-extending unsigned results and sign-extending
  signed ones. N comes from the hint, which must be a concrete integer type, never `any`. Nib's
  `+ - *` lower to these. `int_shl_wrap` still traps on an
  out-of-range amount.
- **Promote checks.** True exactly when the matching plain `i64` op would trap. They never trap.
- **Old names.** `i64_add_ovf`, `i64_sub_ovf`, `i64_mul_ovf`, `i64_neg_ovf` are deprecated aliases
  of the plain ops at hint `i64`.

**Cheapest identical lowering.**

| Case | Lowering |
|---|---|
| checked ops | reuse the `i64_*_ovf` shape (LANG83 "Shared lowering shape", already on x86-64, AArch64, LLVM, Wasm, JVM, textual CLR, BEAM, VM and JIT). For N < 64, add two signed compares against `T`'s constant bounds, then `trap 5` |
| checked, BEAM | the exact bignum op, then one range check against `T`'s bounds |
| promote checks | the same detection, stored as a `bool` |
| wrap ops | the native wrapping instruction. For N < 64, add `and mask` (unsigned) or `shl; sar` (signed) |
| wrap, BEAM | `band (2^N-1)`, then for signed types subtract 2^N if the result is ≥ 2^(N-1) |
| shifts | one unsigned compare, `amt >u N-1` |

**The oracle** computes in `i128` and range-checks against `T`, a different method from every back
end. No case here is `SemError::Undefined`.

**No configuration-dependent masking.** `VMCore::u8_wrap` and `with_u8_wrap` ("Tetrad mode",
`vm-core/src/core.rs:94`, `:361`) are removed. A module's meaning must not depend on VM
configuration. Brainfuck moves to `int_*_wrap` with a `u8` hint. The users to migrate are `vm-core`
and `brainfuck-iir-compiler` (`src/vm.rs:322`, and its `tests/jit_smoke.rs`, which asserts the
behaviour through `jit-core`).

**Disagreement.** Today `vm-core` uses plain `+ - *` and `-a` (`dispatch.rs:295-316`, `:525`), so
`add i64::MAX, 1` panics in a debug build and wraps in release (#22826, P0). It also clamps shift
amounts to 0..63 (`handle_shl`, `handle_shr`) and wraps `MIN / -1` in `div`.

### 3.6 Traps

The oracle raises exactly the closed table of LANG83: `Trap.Bounds`, `Trap.Null`, `Trap.DivZero`,
`Trap.ConvRange`, `Trap.Overflow`, `Trap.User`, `Trap.Unbound`, `Trap.Type` (LANG83 A2). Output written before a trap is part
of the outcome.

**Disagreement.** LANG83 and `opcodes::trap_kinds` say `unbox` traps `Trap.Null`. `vm-core` maps
`box` and `unbox` to one handler that copies its operand (`dispatch.rs:2541-2542`, `handle_box`).
This is #22832. LANG83 is right. `unbox` is lowered-only (§2.4), so the oracle never runs it, and the
fix is tested in `vm-core`, not against the oracle.

### 3.7 Independence

- Its scope is not defined by `vm-core` (§3.1, §3.9).
- `iir-semantics` depends on `interpreter-ir` only, which also defines `IirEngine` (LANG108 §8.1). It MUST NOT depend on `vm-core`, `gc-core`,
  `jit-core`, `dynval-runtime` or any back end, not even as a dev-dependency. A test reads
  `Cargo.toml` and enforces this.
- It MUST NOT call `interpreter-ir` helpers that *compute* results. It may use data types, the
  registry table and `verify`.
- Its author SHOULD write from LANG83 and this spec, not from `dispatch.rs`.
- The model is `nib-semantics`, which has no dependencies at all.

### 3.8 How the oracle is checked

1. It agrees with every hand-written expectation in `lang-aot/tests/op_conformance.rs`. A
   disagreement is investigated against LANG83. The expectation or the oracle is fixed, with the
   reason recorded.
2. **Mutation controls.** For each op, the crate has a named mutant (a test build option passed as a
   parameter, never a global) that changes that op's meaning. At least one test MUST fail for every
   mutant. A surviving mutant fails the crate's own tests (G03); a repo-wide mutation campaign runs as G01 says.
3. Edge tables (`MIN`, `MAX`, `-1`, `0`, NaN, `-0.0`, empty string) are written by hand from LANG83.
4. When every column disagrees with the oracle in the same way, that is a finding to investigate,
   not proof that the oracle is wrong.

### 3.9 Normative sources

Each op the oracle runs names the text it is written from. An op with **no normative source is
`Unsupported`** until a spec PR defines it. `dispatch.rs` is not a source.

| Ops | Normative source | Status |
|---|---|---|
| `const`, `add sub mul div mod neg` | LANG01 "Arithmetic"; LANG83 A1 | defined |
| `and or xor not` | LANG01 "Bitwise"; `LANG-FULL-IMPLEMENTATION.md` E2 for narrow widths | defined |
| `shl shr`, `int_*_wrap`, `i64_*_overflows` | LANG01 "Bitwise"; LANG83 A1, A2 (narrow ranges) | defined |
| `cmp_*` | LANG01 "Comparison"; LANG83 "Families" | defined |
| `jmp jmp_if_* label ret ret_void call` | LANG01 "Control flow", "Function calls"; V15 to V23 | defined |
| other registry ops (`i64_*`, `f64_*`, conversions, `str_*`, `print_str`, `trap`, `dyn_*`) and registry builtins | LANG83 | defined |
| `alloc_closure` `call_closure` | `LANG34-closures.md` | defined; **required before the lift** |
| cells: `alloc` `field_load` `field_store` `is_null` | LANG83 A2 "Cells" | defined; **required before the lift** |
| `mov` | LANG83 A2 "`mov`" | defined |
| `load_mem` `store_mem`, `io_in` `io_out`, `cast`, `type_assert` | LANG83 A2 "Byte memory", "Ports", "`cast`", "`type_assert`" | defined |
| lowered-only forms (§2.4): `gc_*`, `safepoint`, `box`, `unbox`, `load_reg` `store_reg` | not portable IIR | never reach the oracle |
| `alloc_bytes` `load_byte` `store_byte` | LANG83 A2 "Byte memory" | defined |
| `alloc_array` `array_*` | LANG83 A2 "Arrays" | defined |
| `global_load` `global_store` | LANG83 A2 "Globals" | defined |
| `host_call` | LANG83 A3; LANG108 §17 HF rules (the oracle calls a scripted fake) | defined |

An op with no row here is `Unsupported`, a gap the harness reports. LANG83 A2 (#22861) is the source
for the data ops above, and is a lift condition (§9). Where `vm-core` differs from A2 is tracked in
#22978.

## 4. Conformance ledger

### 4.1 Harness

`lang-aot/tests/iir_conformance/`, generalised from `lang-aot/tests/nib_conformance/`. Runners take a `VerifiedModule<Portable>` and lower it to `Core` (§2.11). Engine columns run through `IirEngine`. Compiled
columns lower it and call `lower_verify`. The corpus is the `op_conformance` cases plus the IIR that front ends emit for
`lang_matrix` rows, and later the generator of #22816.

A runner returns failure as data. It never panics on a column failure.

The full harness is run by `code/scripts/iir-conformance.sh` and by the main-only job, not by
`lang-aot`'s BUILD (G01 to G03).

The column list is data (§1.3). Adding a column adds a row of capability, type and limit tables; it
does not change the harness rules.

**Perturbation (#22859 HL-3).** Each run varies unspecified behaviour from a recorded seed: GC
schedule, JIT off/on/eager, hash seeds, register renaming (the canonical digest is unchanged),
allocation order, how output writes are chunked and interleaved, which conforming engine runs, and
the optimizer pipeline (#22866). A cell holds one
class, which must be the same under every perturbation. Perturbation runs and the swap drill (LANG108
§8.4) run as G01 and G02 say.

### 4.2 Schema

`iir-conformance-results.json`, keys sorted, no timestamps, no paths.

```json
{
  "about": "regenerate with IIR_CONFORMANCE=gen; do not edit",
  "schema": 1,
  "oracle": "iir-semantics 0.1.0",
  "programs": {
    "op-add-wrap-01": {
      "origin": "op_conformance",
      "digest": "sha256 of the canonical serialised module",
      "requires": ["Core"],
      "expect": { "ending": "trapped", "trap": "Trap.Overflow", "stdout_hex": "", "stderr_hex": "" },
      "cells": {
        "vm":  { "class": "crash", "detail": "host-panic", "issues": [22826] },
        "jit": { "class": "partial-jit", "detail": "some-interpreted" }
      }
    }
  }
}
```

**Program digest.** It is the sha256 of the **canonical** serialised form. Canonicalisation works per
function:

- registers are renamed `r0`, `r1`, … in order of first appearance: parameters first, then each
  instruction's `dest`, then its `srcs`;
- labels are renamed `L0`, `L1`, … the same way;
- function names, globals, builtin names, literals, hints and instruction order are unchanged.

The tool is `interpreter-ir::canon` (new): `canonicalise(&IIRModule) -> IIRModule` and
`canonical_digest`.

- `stderr_hex` is the program's own stderr. For an artifact column it excludes the `trap:` line
  (§2.13 E7). `stdout_hex` and `stderr_hex` are separate streams, each compared on its own.
- `requires` lists the program's features. `refused-ok` is checked against the column's capability,
  type and limit tables (LANG108), with a typed refusal reason.
- `expect.ending` is `returned`, `trapped`, `refused`, `out-of-fuel`, `call-depth-exceeded`,
  `heap-limit-exceeded` or `oracle-gap` (the oracle returned `Unsupported` or `Undefined`). `expect.trap` names the kind when `ending` is `trapped`.
- Values carry a type prefix (`i64:`, `f64:` with the bit pattern, `bool:`, `str:` in hex).
- `detail` is a **closed, normalised vocabulary** defined by the harness (for example `host-panic`,
  `signal`, `timeout`, `unparsed-trap`). Free panic text would break byte determinism.
- **Native columns (LANG109 NJ44).** Simulated native results are columns named
  `native-jit/<target>` and `native-aot/<target>`, where `<target>` is `x86_64-sysv`, `x86_64-ms`,
  `aarch64-linux` or `aarch64-macos`. A cell of these columns also has `evidence`: `sim-checked` or
  `sim-unchecked`. It comes from the committed table of targets (LANG109 NJ22), not from the host,
  so the ledger bytes do not depend on where it was regenerated. Hardware results go in the
  main-only job's report, not in the committed ledger.
- **Bool rule.** `Bool(b)` equals `Int(b)` only for the `dest` of `cmp_*`, `str_eq` and `is_null`.

### 4.3 Full-width observation

The harness MUST NOT compare `& 0xFF`. For a column with a full-width channel it reads that channel.
For native and LLVM, the harness adds a wrapper entry function, in IIR, that prints the result with
`print_i64` and compares stdout. If a wrapper cannot be built, the class is `pass-8bit`, never
`pass`.

### 4.4 Result classes

Reused from `nib_conformance/ledger.rs`:

| Class | Meaning |
|---|---|
| `pass` | ending, trap kind, stdout and stderr equal the oracle's |
| `wrong-result` | it built and ran, and something differs |
| `wrong-trap-kind` | it trapped, with another kind than the oracle's |
| `untyped-error` | it failed without a typed outcome or error, or, for an artifact column, without a parseable trap kind (§2.13) |
| `no-oracle` | the oracle returned `Unsupported` or `Undefined`; the cell is not compared and never counts as passing |
| `perturbation-divergent` | the observable outcome changed under a perturbation: a spec gap or an engine bug |
| `compile-error` | a valid module failed to lower, assemble, link or load |
| `crash` | signal, uncaught host exception, panic or timeout |
| `interpreted` | (JIT only) right value, no reached function ran compiled |
| `partial-jit` | (JIT only) right value, only some reached functions ran compiled |
| `pass-8bit` | checked modulo 256 only |
| `refused-ok` | a typed refusal that the program row expects, or a registry `Refused` |
| `refused-wrong-reason` | refused, but for another reason |
| `accepted-but-should-refuse` | a column accepted a module it must refuse |
| `not-run (tool missing: X)` | the host lacks the toolchain |
| `not-reached` | (native columns, LANG109) the simulator could not model the run, or the diagnostics do not show that native code ran. It is never a pass, and like any failing cell it carries an issue (§4.5) |

A cell compares `(ending, kind, stdout, stderr)` only, never exit codes. `stdout` and `stderr` are
compared separately; their interleaving and write chunking are unspecified. A returned value is
observed through stdout or a full-width return channel (§4.3).

A JIT cell is `pass` only if every reached function ran as compiled code (#21482).

`interpreted` and `partial-jit` are read through the engine's diagnostics interface, not the
observable contract. They are per-engine checks, outside the swap drill (§2.13 E9).

### 4.5 Ratchet

- The regenerated ledger MUST equal the committed one exactly. A worse cell fails. A better cell
  also fails until it is recorded.
- Every cell that is not `pass` or `refused-ok` carries at least one issue number, except `not-run`.
  A failing cell with no issue fails the check.
- `not-run` cells are left out of the comparison and print `SKIP`. The script and the
  main-only job name the columns that MUST run, and fail if one did not.
- No cell is ignored or quarantined. Removing a program needs a reason in the PR.
- Regenerating twice gives identical bytes.
- The check runs locally before pushing, and again in the main-only job, which reports drift (G01,
  G02).

Defect links follow `nib_conformance/defects.rs`: explicit rules, and every unexplained failure is
reported as `NEW`.

## 5. Hostile input

Fuzzing (#22817, #22818) asks one question: does the code survive input it did not expect? It is not
the fault model (§7), where the input is valid and the layers below fail.

### 5.1 Classes

| ID | Target | Class |
|---|---|---|
| H01 | `deserialise` | random bytes |
| H02 | `deserialise` | wrong magic or version; truncation at every byte offset |
| H03 | `deserialise` | counts and lengths of 0, huge, or past the end |
| H04 | `deserialise` | bad tags, invalid UTF-8, trailing bytes |
| H05 | `verify`, `vm-core` | unknown ops; wrong arity; wrong operand kinds |
| H06 | `verify`, `vm-core` | missing, duplicate or misplaced labels; broken `catch` |
| H07 | `verify`, `vm-core` | unknown callee; wrong argument count; recursion without end |
| H08 | `verify`, `vm-core` | use before def; falling off the end |
| H09 | `verify`, `vm-core` | every ceiling of V25 at the limit and one past it |
| H10 | `vm-core` | well-formed modules that loop forever or allocate without bound |
| H11 | `vm-core` | well-typed shape, wrong run-time types (a `str` where an `int` is needed) |
| H12 | `gc-core` | cycles, deep graphs, look-alike tagged words |
| H13 | every `iir-to-*` lowerer, `jit-core`, `aot-core`, `iir-linker` | any module `verify` accepts: returns `Ok` or a typed refusal |
| H14 | `iir-semantics` | never panics |

The fuzz engine these targets run on must catch panics and enforce step, allocation and time
budgets (#22830).

Fuzz campaigns run through `code/scripts/iir-fuzz.sh` and the main-only job (G01). Short, fixed-seed
regression tests of one package stay in that package's BUILD (G03).

H04 includes a known gap: versions before 1.3 accept trailing bytes (`serialise.rs`, the
`str_max_bytes` match). #22817 decides whether to refuse them by filing an issue.

### 5.2 Pass condition

Every input ends in a success or a **typed** error, under a step budget, a memory budget and a
wall-clock limit enforced by the harness.

Fail: a panic, abort, stack overflow, signal, unbounded allocation, a hang, or a module that
`verify` accepts and `vm-core` then rejects as malformed (`UnknownOpcode`, `UndefinedLabel`, missing
operand).

`vm-core`'s `max_instructions` is `None` by default (`core.rs:340`, #22828), so an endless loop runs
forever unless the caller sets a budget. Fuzz harnesses MUST set one.

Seeds are logged. Failures are minimised. A planted panic MUST be caught, as a control.

## 6. Platform interfaces

Owner requirement (2026-12-25): "All the OS specific or bare metal specific things should be behind
interfaces through which you can inject faults or mocks into it. I do not want any of our code to be
directly calling deep into the OS unless and until it sits at a level and behind an interface. This
way, adding support for a new OS is simply adding a new implementation of that interface rather than
adding things and if checks in 10 places."

**The rule.** No code in the pipeline calls an OS or bare-metal facility unless it sits in a
dedicated platform layer behind an interface.

### 6.1 Rules

| ID | Rule |
|---|---|
| PI01 | A direct OS call (`std::process`, `std::fs`, `std::env`, `std::net`, `std::time::{Instant, SystemTime}`, `std::thread`, `std::io` standard handles, `print!`/`println!`, `libc`, `windows-sys`, raw syscalls, inline asm) appears only inside an implementation of a platform interface. So does ambient entropy, including `HashMap`'s `RandomState`, wherever it can change observable behaviour. |
| PI02 | `cfg(target_os)`, `cfg(target_arch)`, `cfg(unix)`, `cfg(windows)`, `cfg(target_pointer_width)`, `cfg(target_endian)`, `cfg(target_family)` and `cfg(target_env)` appear only inside implementations of these interfaces, and in the manifest entries that select them. Never in core logic. |
| PI03 | Library crates take the interfaces as parameters. They do not construct a native implementation and do not default to one: platform seams have **no** library default (CLAUDE.md rules 16 and 17). Only policies (step budget, GC schedule) may have defaults. |
| PI04 | Concrete implementations are assembled at the application boundary (a program's `main`, or a test harness). |
| PI05 | One narrow trait per facility, shaped by what the consumer needs. No single `Platform` object is passed around. |
| PI06 | Each crate declares its needs in `required_capabilities.json`, and the interfaces are **generated** from it (rule 17). A hand-written trait is recorded as an explicit generation gap. Grants are scoped (rules 18 and 19). |
| PI07 | Every operation returns a typed error. No interface method panics on a platform failure. |
| PI08 | Each interface has a fake that accepts a fault plan (§7.3). Fakes live in separate `*-testkit` crates that appear only under `[dev-dependencies]`, and a manifest check enforces this (G01). No fake is reachable from a shipped artifact (VER00 §6.1). |
| PI09 | Supporting a new OS or CPU means adding one implementation per interface and wiring it at the boundary. A change to core logic is a defect in the interface. |
| PI10 | A shrink-only ratchet counts PI01 and PI02 violations per crate. A change that lowers a count lowers the recorded number. No count may rise. The count is lexical, so it is a **no-growth ratchet, not proof of absence**. It runs as G01 says. |
| PI11 | No interface takes a path (VER00 §8.6.4, VER38 §4.2). Resources are handles. For toolchains the interface is `NativeLinker::link(LinkRequest) -> bytes`, not a generic tool runner. |
| PI12 | `BlockSource`, `CodeMemory` and `StackBounds` are `unsafe trait`s, and so are the native tier's `NativeEntry`, `SlotTable`, `NativeStackMemory` and per-OS raw-call traits (LANG109 §6). A fault fake may only fail or delegate (for example `FailNth<B>`). A scripted or simulated implementation, which returns results of its own, is not a fail-or-delegate fault fake. |

Choosing a *code generation target* is data, not a `cfg`. Emitting x86-64 bytes on an ARM host needs
no interface.

### 6.2 Facilities

Scope includes `twig-aot`: its linker, runtime and in-process-exec surfaces.

| Facility | Interface (proposed name) | Direct use today |
|---|---|---|
| native linking (`ld`, `xcrun`, `cc`, Windows linkers) | `NativeLinker` (#22848) | `twig-aot/src/lib.rs:1058`, `:1096`, `:2443`, `:2569-2663`. clang, java, dotnet and erl are spawned by tests only |
| artifacts and sources | path-free `FileStore` / artifact sink over handles (#22849) | `lang-aot/src/lib.rs` `compile_file_to_*` |
| clocks and timers | `MonotonicClock` (#22853) | `jit-core/src/core.rs:424`; `aot-core/src/core.rs:131` |
| **executable memory** (its own capability category, not `ffi`): mmap/mprotect, `VirtualAlloc`, instruction-cache flush; it also covers the native tier's **native stacks** (LANG109 NJ08), under one byte quota | `CodeMemory` (#22850), `NativeStackMemory` | `jit-loader-macos/src/lib.rs:95`, `:111`, `:208`; `twig-aot/src/lib.rs:745-829`, which has no icache flush (#22843) |
| raw heap memory | `BlockSource` (#22845) | `gc-core/src/flat_heap.rs:71` (`std::alloc`) |
| stack bounds | `StackBounds` (#22852) | `gc-core-capi` |
| signals and exceptions | `FaultSignals` | native trap paths in the linked runtimes |
| program output (stdout and stderr) and input | `ProgramOutput` (#22847) and an input contract | `vm-core/src/builtins.rs:104`, `:417`; `dynval-runtime/src/builtins.rs:1333` |
| C runtime host calls | `twig_host.h` (#22851) | `twig-aot/runtime` |
| sockets (debugger) | `DebugTransport` (#22853) | `vm-debug/src/lib.rs:218` |
| environment and randomness | `Environment`, `Entropy` | `$CC` in `twig-aot`; no library randomness found |
| threads | `TaskExecutor` | none found; `vm-concurrency` has a virtual clock (`scheduler.rs:869-895`) |
| OS-selected linking entry points | chosen at the boundary | `lang-aot/src/lib.rs:3197-3240` (`cfg(target_os)` in a library) |

The full inventory is on #22825.

### 6.3 Migration

The audit and interface proposal are on **#22825**. The slices are:

| Slice | Issue | Content |
|---|---|---|
| PI-0 | #22842 | the no-growth ratchet `platform_access_policy.py`, before any migration. #22842 may use the earlier name `host_call_policy.py`, changed because `host_call` is now an op |
| PI-1 | #22843 | `twig-aot` arm64 in-process exec has no icache flush (P0) |
| PI-2 | #22845 | `BlockSource` in `gc-core` |
| PI-3 | #22846 | fallible collector worklists |
| PI-4 | #22847 | `ProgramOutput` for `vm-core` and `dynval-runtime` |
| PI-5 | #22848 | `NativeLinker` and adapters |
| PI-6 | #22849 | `lang-aot` returns bytes; artifact sink |
| PI-7 | #22850 | `CodeMemory` |
| PI-8 | #22851 | C runtime host header |
| PI-9 | #22852 | `StackBounds` |
| PI-10 | #22853 | clock, debug server, diagnostics, `cli-builder` |

Rules for the migration:

1. The ratchet (PI10) lands first, run by `code/scripts/iir-ratchets.sh` and the main-only job, modelled on `monkey_patch_policy.py`, with a negative control: an
   added `Command::new` fails it.
2. Move one facility at a time. Each move lowers the ratchet and adds no behaviour change.

The fault seams of #22819 MUST use these interfaces. A facility gets one interface, not one for
platform support and another for faults.

### 6.4 Unsafe isolation (UI rules)

Owner rule (2026-12-25, #22954): "unsafe code is kept away from safe code in their own crates. I
assume JIT compilation requires unsafe code. But even the unsafe code should remain behind interfaces
and we should be able to inject faults and other things into that interface so that the code that
relies on the unsafe code is designed to handle all the faults from the beginning."

These rules extend the platform rules (§6.1) from OS calls to all `unsafe` code, and give the fault
model (§7) its seams. They apply to every crate in the pipeline: the core crates, the JIT, AOT, the
back ends, `iir-semantics`, the harnesses and the `*-iir-compiler` front ends.

| ID | Rule |
|---|---|
| UI01 | `unsafe` (blocks, `fn`, `impl`, `trait`, `#[unsafe(..)]` attributes) appears only in small, dedicated crates named on a committed allowlist: executable memory, raw heap blocks, FFI shims, the native-entry trampoline and the like. Each entry states the purpose and the interface. |
| UI02 | Every other crate in scope has `#![forbid(unsafe_code)]` in each target root, or `unsafe_code = "forbid"` under `[lints.rust]`, which covers all targets. Tests are included: a test that needs `unsafe` belongs to an allowlisted crate or uses a safe helper from one. |
| UI03 | An unsafe crate exposes a narrow interface (one trait per facility, PI05). Methods are safe where possible, and a safe function is sound for **every** input: it never runs unchecked bytes and never relies on who produced a value (a front end, a pass). An `unsafe trait` is used only where the obligation sits with the implementor, as for `BlockSource`, `CodeMemory` and `StackBounds` (PI12). |
| UI04 | Safety contracts are written down: `# Safety` on each `unsafe fn` and `unsafe trait`, `// SAFETY:` on each block and `impl`. `unsafe_op_in_unsafe_fn` is denied, so no operation hides in an `unsafe fn` body. |
| UI05 | Consumers receive the interface by injection, with **no default** (PI03, PI04). |
| UI06 | Each interface ships with its fault-injecting fake, and consumers are tested against it from their first version. The fake may only fail or delegate (`FailNth<B>`, PI08, PI12), so it needs no unsound behaviour to inject a fault. The fault fake is this fail-or-delegate one. Other test implementations, such as scripted or simulated ones, MAY sit beside it, but they do not replace it. An interface without a fake, or a consumer without fault tests, is not done. |
| UI07 | Every fault becomes a typed error (§2.13) or a reported fallback (§7.1): never a panic, a hang or UB. Every fallible operation on the interface is a fault-plan point with a `SeamId` (§7.3), a ledger cell (§7.6) and a negative control (§7.7). |
| UI08 | Every unsafe crate runs under Miri, through `code/scripts/iir-miri.sh` and the main-only job (G01). Additions such as `gc-core` go there, **not** into the every-PR `miri-blocking` job (G05). OS-facing parts sit behind a small internal interface with a mock OS layer, so the logic above the system call runs under Miri. What Miri cannot run (inline assembly, real system calls, foreign code) is listed per crate and reported as not covered, never as passed. |
| UI09 | Every change to an allowlisted crate gets its own security review. Each such crate has a recorded line-coverage floor of at least 95%, which may rise and never falls. |
| UI10 | **Allowlist ratchet.** The allowlist only shrinks; an addition needs review. A temporary entry names its migration issue. Negative control: `unsafe` added to a crate that is not listed fails the check. |
| UI11 | **Forbid ratchet.** Every crate in scope that is not listed carries the UI02 setting. Negative control: removing it from one crate fails the check. |
| UI12 | **Site-count ratchet.** Each listed crate has a recorded count of unsafe sites, tests included. A change that lowers a count lowers the record; no count rises. The count is lexical, so it is a no-growth ratchet, not proof of soundness. Negative control: one added `unsafe` block fails the check. |

The three UI ratchets and their controls run through `code/scripts/iir-ratchets.sh` and the
main-only job (G01, G02, G04).

The interfaces of §6.2 are the first of these seams:

| Unsafe facility | Interface | Fault seam |
|---|---|---|
| raw heap blocks | `BlockSource` | F01 |
| executable memory | `CodeMemory` | F05 |
| native entry (LANG109) | `NativeEntry`, `SlotTable` | F05; F04 inside native code |
| native stack (LANG109) | `NativeStackMemory` | F05 |
| stack bounds and stack scan | `StackBounds` | F01, F02 |

A facility gets one interface (§6.3). Where unsafe code has no row here (FFI shims, tagged-pointer
heap access), the change that isolates it defines the interface under UI03 to UI07.

C sources linked into artifacts are outside the Rust lint. They stay behind `twig_host.h` (§6.2), and
the ratchets MUST NOT report them as checked. The per-crate inventory, the recommended crate splits
and the proposed ratchet seeds are on #22954.

## 7. Fault model

The pipeline is built on unreliable layers. This section says what happens when one of them fails.
It is separate from fuzzing (§5) and from security review.

### 7.1 The graceful outcome

Every fault ends in exactly one of:

| Outcome | Meaning |
|---|---|
| typed error | a variant a caller can match on; not a formatted string alone |
| reported fallback | a correct result by another route, with the reason recorded where a test can read it |
| documented retry | a bounded number of retries, written in the crate's README, then a typed error |
| masked | the fault had no effect on the operation; the result is correct |

Never: a panic, an abort, a hang, a wrong result, silently missing output, or corrupted state.

A retry or a fallback MUST NOT repeat an effect that already happened. A function that has produced
output is not re-run in the interpreter.

### 7.2 Layers and seams

| ID | Layer | Seam (§6 where it is a platform facility) | Faults | Graceful outcome |
|---|---|---|---|---|
| F01 | allocation, GC heap | `BlockSource` under `gc-core`; also vm-core arrays | fail the Nth allocation routed through the injected allocator, including during a collection or compaction; hit a VM ceiling | typed out-of-memory error; heap still consistent |
| F02 | GC schedule | a `GcSchedule` policy | collect at every safepoint; force moving collection; finalizer fails or resurrects | masked: same result as the oracle |
| F03 | host capabilities used by builtins | `ProgramOutput`, `FileStore`, `Environment` | write error, short write, short read, EOF, interrupted | typed error; EOF as the builtin documents it |
| F04 | clock and step budget | `MonotonicClock`, a `StepBudget` | expire at instruction N, inside a call, inside a protected region; clock jumps | typed budget error; frames unwound |
| F05 | JIT compile and deopt | the `jit-core` backend trait; `CodeMemory`; for the native tier also sealing, `NativeStackMemory` and `NativeEntry` (LANG109) | refuse, fail part-way, fail to map or protect memory or a native stack, fail to publish or enter, fail every guard | reported fallback with a reason; or typed error |
| F06 | AOT toolchains | `NativeLinker`, `FileStore` | tool missing, crashes, non-zero exit, killed, times out, partial or empty output, linker failure | typed error naming the tool and stage; no artifact left that looks complete |
| F07 | reading module bytes | `FileStore` | read errors and short reads before decode (truncation and bit flips are H02 and H03, §5) | typed read or decode error |
| F08 | `vm-concurrency` | `TaskExecutor`, the scheduler's choice function, `MonotonicClock` | task trap or typed error, cancel at every suspension point, starvation, reordered wake-ups | typed error in the joining task; siblings and channels consistent; no lost wake-up |
| F09 | signals, exceptions | `FaultSignals` | a fault delivered during compiled code | typed error or a documented process exit with a reason; never a resumed corrupt frame |
| F10 | debug transport | `DebugTransport` | peer closes, partial message | the program continues or stops as documented; the VM stays usable |

**Limit of F01.** It covers allocations routed through the injected allocator and the VM's own
ceilings. Global-allocator exhaustion is out of scope, and this is documented.

Current gaps that the fault track will meet first:

- The collector grows about a dozen `Vec`s and a `HashSet` during mark and sweep
  (`gc-core/src/flat_heap.rs`), which abort on out-of-memory. #22846 makes them fallible, so F01
  mid-collection becomes testable.
- `gc-core` allocation failure reaches the caller as a null pointer, and `vm-core` turns it into
  `VMError::Custom` text (`handle_gc_alloc`, #22838). That is not a typed out-of-memory error.
- The step limit is also `VMError::Custom` (`dispatch.rs:2663-2667`, #22828).
- `JITCore::compile_fn` returns `false` with no reason (`core.rs:461-464`, #22839).
- `HeapKind::finalizer` is declared (`gc-core/src/kind.rs:79`), but no code reads it. Finalizer
  faults are `not-live` until finalizers exist (#22840).
- Byte corruption that leaves a valid, different module cannot be detected. The format has no
  checksum (§10). F07 asserts only that decoding never panics and that an accepted module passes
  `verify`.

### 7.3 Fault plans

A fault plan is data. It is deterministic and seeded.

```rust
pub struct FaultPlan { pub seed: u64, pub faults: Vec<Fault> }
pub struct Fault { pub seam: SeamId, pub at: u64, pub effect: Effect }
```

`SeamId` is a closed enum with one value per injected operation (for example `BlockAlloc`,
`OutputWrite`, `CodeReserve`, `CodeCommit`, `CodeRelease`, `CodeSeal`, `NativeStackMap`,
`NativePublish`, `NativeEnter`, `Link`). The seven code and native names replace the single
`CodeInstall` seam (LANG109 §13). `Effect` is a closed enum of the failures a seam's contract can
return (for example `Fail(ErrorCode)`, `Short(n)`, `Expire`). **v1 fault plans inject a single
fault.**

The runner (#22820) does this for each corpus program:

1. **Count.** Run with a counting fake. Record how many times each seam is reached.
2. **Fail each in turn.** For each seam and each `n` up to the count, run again and fail the `n`th
   call.
3. **Bound.** If a count is too large, sample with the seed. Record the seed and the sample size in
   the ledger. Always include the first and last.
4. **Check** the outcome (§7.1) and the invariants (§7.4).
5. **Reach.** Assert the planned fault actually fired. A fault that never fires is a harness
   failure.

Two runs with the same seed give the same ledger.

### 7.4 Post-fault invariants

After every injected fault:

| ID | Invariant | How it is checked |
|---|---|---|
| I01 | The heap passes its consistency check: headers, lists, byte counts, remembered set. | needs a new `FlatHeap::check_consistency()` |
| I02 | No frame is left on the VM stack after `execute` returns an error. | already holds (`core.rs:455-457`); keep a test |
| I03 | No half-built JIT entry: a registered handler has a complete cache entry and mapped code. | cache inspection and the fake's accounting |
| I04 | No leaked executable memory, child process or partial output file. | only through the fakes' own accounting |
| I05 | Output is a prefix of the oracle's for a typed error, and equal to it for masked, retried and fallback outcomes. | compare stdout and stderr |
| I06 | The same VM instance then runs a known program correctly. | run with the plan disarmed |
| I07 | Scheduler queues hold no dead task; no task is in two queues. | scheduler inspection |

I02, I03 and I06 inspect engine internals. They use per-engine diagnostics, and fault cells are per
engine by design.

I06 matters because `vm-core` keeps `globals`, `memory`, `arrays` and the heap across calls
(`core.rs`, `run_entry`).

### 7.5 Injection

- Faults enter only through injected collaborators. No monkey patching, no environment variable, no
  global flag (CLAUDE.md rule 20).
- Production behaviour is unchanged when the real implementation is passed.
- A platform seam has **no default inside a library** (PI03): the application boundary passes the
  implementation. Only a policy (step budget, GC schedule) MAY have a default in its options struct.
  #22819's words "with a production default" are read this way (§10, Q9).
- Fault code is not reachable from a shipped artifact.

### 7.6 Fault ledger

`iir-fault-results.json`, with the same rules as §4.5 (two-way ratchet, issue links, run as G01 says, deterministic
bytes).

```json
{
  "schema": 1,
  "programs": {
    "call-loop-01": {
      "cells": {
        "F01/vm": { "points": 12, "tried": 12, "seed": 7,
                    "outcomes": { "typed-error": 11, "masked": 1 } },
        "F05/jit": { "points": 2, "tried": 2, "seed": 7,
                     "outcomes": { "fallback-without-reason": 2 },
                     "issues": [21482] }
      }
    }
  }
}
```

Good outcomes: `typed-error`, `reported-fallback`, `retried`, `masked`. Bad outcomes: `panic`,
`hang`, `wrong-result`, `untyped-error`, `fallback-without-reason`, `invariant-broken:I0n`,
`not-reached`. Every bad outcome needs an issue.

### 7.7 Negative controls

Each seam has at least one sabotaged handler, injected like any other implementation, and a test
that shows the ledger turns red (#22821). Examples:

| Seam | Sabotage | Expected outcome |
|---|---|---|
| F01 | the VM swallows the out-of-memory error | `wrong-result` or `invariant-broken:I01` |
| F03 | swallow a write error | `wrong-result` |
| F04 | ignore the budget | `hang` (caught by the harness limit) |
| F05 | drop the fallback reason | `fallback-without-reason` |
| F06 | treat a non-zero exit as success | `wrong-result` or `untyped-error` |
| F08 | drop a wake-up | `hang` |

A seam without a control is not counted as tested.

The fault plans, the ledger and these controls run through `code/scripts/iir-faults.sh` and the
main-only job (G01, G04).

### 7.8 Relation to VER E2

VER00 §6 describes a simulated host with fault plans, and §6.4 puts chaos injection in the
capability wrappers. VER00 also says a rung that is not live is reported `not-live`, never `pass`.
The concrete plan there is for TypeScript (D21a). This spec does not assume a live Rust simulated
host.

So: the seams and ledger of this section are pipeline evidence. They do **not** claim VER rung E2.
Assurance reports say `not-live` until VER says otherwise. The traits of §6 SHOULD be shaped so that
a later simulated host can implement them.

## 8. Priority and triage

| Label | Meaning | Examples |
|---|---|---|
| P0 | silent wrong result, memory unsafety, or corrupted state | a column returns 44 for 300; a GC use-after-free; a fault leaves a heap that later gives a wrong answer |
| P1 | panic, hang, a malformed module that is accepted, or an untyped error on a path the ledger compares | overflow panic; endless loop with no budget; dangling label reaches the dispatch loop; panic under a fault |
| P2 | missing gate or missing evidence | no coverage gate; a seam with no control; elsewhere, an untyped or unreported failure that is otherwise correct |
| P3 | cleanup | duplicate code, stale comments |

A finding that fits two levels takes the higher one.

Triage flow:

1. Reproduce it with a small module or a fixed seed.
2. File one issue per defect, with the reproducer, the column and the label.
3. Link it under "Findings" on #22579, in rank order.
4. Add it to the ledger cell that shows it.
5. A P0 is taken before any other work in this effort.
6. A fix adds a test that fails without it, and updates the ledger (regenerated locally, G01) in the same PR. One PR closes one
   issue.

## 9. Pause and pause-lift

**Paused:** new features on IIR. This includes Lua on IIR (#22516) and new Nib and Oct language
features. A new op, type or trap kind is a new feature.

**Not paused:** bug fixes on existing lanes, this validation work, and changes needed to satisfy
`verify`. Also not paused:

- fixes for ranked findings;
- platform-interface migrations (§6.3);
- ops and LANG83 amendments required by an owner decision on #22579 (amendment A1 is one, and the
  builtin cutover of LANG108 §17.5 is another);
- the Tetrad front end, under the owner exemption on #22854.

**The pause lifts when all of these hold:**

1. Every entry point of §2.11 requires or builds a `VerifiedModule`, so `verify` runs at each of them.
2. The conformance ledger (§4) and the fault ledger (§7.6) are reproduced by their local scripts
   and are green in the main-only reconciliation job (G02).
3. No P0 is open.
4. Every P1 is fixed, or has a recorded owner decision.
5. The oracle covers closures and cells (§3.1).
6. LANG83 A2 (#22861) has merged, and no corpus program has `expect.ending` `oracle-gap`, except
   programs that use `experimental` ops.
7. The builtin cutover of [LANG108](LANG108-iir-universal-target.md) §17.5 (the CO rules) is done:
   its PRs 1 to 3 have merged. A program that needs a paused feature (for example a G15 `Dyn` kind)
   stays recorded as broken, and does not hold PR 3 or this condition.

Reserved (`experimental`) ops and their ledger cells are outside this count.

The owner confirms the lift on #22579.

The platform-interface migration (§6.3) is required work. Completing it is not a lift condition
(§10, Q10). But before the lift the ratchet MUST run from its local
script and be green in the main-only job, and every seam used by F01 to F06 MUST
already be an injected interface.

## 10. Decisions

Q1 is an **owner decision**. Each other row is a **default chosen by the backlog manager on
independent review; the owner may override** it.

| ID | Question | Decision | By |
|---|---|---|---|
| Q1 | Does `type_hint` bound results to its width? | Checked ops trap `Trap.Overflow` when the exact result leaves the hint's range, signed or unsigned. `int_*_wrap` reduces modulo 2^N. | owner decision |
| Q2 | `div` and `mod` by zero, and `MIN / -1`? | By zero: `Trap.DivZero`. `MIN / -1`: `Trap.Overflow`. `MIN mod -1` = 0. | default |
| Q3 | Out-of-range shift amounts, and `shr`? | An amount outside `0..=N-1` raises `Trap.Overflow`. Checked `shl` also traps on lost bits; `int_shl_wrap` discards them. `shr` is arithmetic on the 64-bit value. | default |
| Q4 | Unsigned 64-bit? | No unsigned 64-bit semantics yet. `u64` on integer ops is `BadTypeHint`. | default |
| Q5 | Should allow-list ops move into `STANDARD_OPS`? | Yes, now, as part of #22812: one source of truth (§2.4). | default |
| Q6 | Closures, exceptions and concurrency in the oracle? | Closures and cells are in before the pause lifts. `throw`, `catch`, `landingpad` and concurrency are reserved and experimental. | default |
| Q7 | Ceilings? | Accept the proposed ceilings; also bound type-hint length to 4,096 and parameters to 65,536. Check against the corpus. | default |
| Q8 | Are `twig-aot` and the linked C runtimes in scope? | Yes. | default |
| Q9 | Production defaults (#22819) or rule 17? | Rule 17 / PI03 wins for platform facilities. Policies may have defaults. | default |
| Q10 | Must the platform-interface migration finish before the pause lifts? | No, but the ratchet must run locally and be green in the main-only job, and every seam in F01 to F06 must already be an injected interface. | default |
| Q11 | A checksum on the module format? | Not for now. Record the gap. | default |

## 11. Delivery map

| Phase | Issue | Content |
|---|---|---|
| 0 spec | #22807 | this document |
| 1 measure | #22808 | confirm suspected defects |
| 1 | #22809 | Miri on `gc-core`, `vm-core`, `dynval-runtime`, in the local script and the main-only job (G01) |
| 1 | #22810 | gate audit |
| 1 | #22811 | baseline run of `lang_matrix`, `op_conformance`, `nib_conformance` |
| 2 verifier | #22812 | `interpreter-ir::verify()` and the registry move (§2) |
| 2 | #22813 | corpus report, then `VerifiedModule` at every entry point (§2.11, §2.12) |
| 2 errors | to be filed | LANG83 amendment A1: `int_*_wrap`, `i64_*_overflows`, trapping plain ops |
| 2 errors | to be filed | typed-error migration and ratchet (§2.13) |
| 2 errors | to be filed | removal of `u8_wrap` (§3.5) |
| 3 oracle | #22814 | `iir-semantics` (§3) |
| 4 conformance | to be filed | `interpreter-ir::canon` (§4.2) |
| 4 | #22815 | harness and ledger (§4) |
| 5 generated and hostile | #22816 | random IIR generator |
| 5 | #22830 | `test-bootstrap` fuzz engine: panics and budgets (blocks #22817) |
| 5 | #22817 | malformed-module fuzzing (§5) |
| 5 | #22818 | GC hostile tests |
| platform | #22825 | audit and interface proposal (§6) |
| platform | #22842, #22843, #22845 to #22853 | PI-0 to PI-10 (§6.3) |
| checks | #22957 | the main-only reconciliation job; `lang_matrix` leaves per-PR CI (§1.4) |
| unsafe | #22954 | unsafe isolation: inventory, the three UI ratchets, crate splits (§6.4) |
| fault | #22819 | seams (§7.2) |
| fault | #22820 | fault-plan runner and ledger (§7.3, §7.6) |
| fault | #22821 | negative controls (§7.7) |
| 6 rank and fix | per finding | listed on #22579 |
| 7 VER | #22822 | VER evidence per crate |
| 7 | #22823 | Warrant contracts for the pipeline boundaries |
| 3 oracle | #22861 | LANG83 A2 (blocks #22814) |
| 6 rank and fix | #22862 | `str_concat` third operand (§2.5) |
| interfaces | #22858 | front-end isolation (§1.2) |
| interfaces | #22859 | swappable engines; HL-3 lands with #22815 |
| interfaces | #22864 | reverse leaks |
| interfaces | #22866 | optimizer stage; OP-1 and OP-3 land with #22815 |
| related | #22854 | Tetrad on IIR (epic) |
| related | #22831 | IIR direction: any language on IIR; LANG108, in progress (§12) |

### Findings so far, and the rule that covers each

| Issue | Finding | Covered by |
|---|---|---|
| #22826 | integer overflow panics or wraps | §3.5, LANG83 A1 |
| #22827 | `jmp_if_*` label position differs | V16, V17 |
| #22828 | no default step budget; step limit untyped | §2.13 E5, §5.2, F04 |
| #22829 | `deserialise` does not validate | §2.11, V10, V17 |
| #22832 | `unbox` of null does not trap | §3.6 |
| #22833 | duplicate labels resolve differently | V15 |
| #22834 | `is_known_op` rejects ops `vm-core` runs | §2.4, V10 |
| #22835 | `CONCRETE_TYPES` omits `u4` | V24 (§2.9) |
| #22836 | extra arguments dropped; falling off the end | V20, V23 |
| #22837 | `register_count` clamped; trailing bytes accepted | §2.10 (V25), H04 |
| #22838 | allocation failures are strings | §2.13, F01 |
| #22839 | `compile_fn` returns a bare `false` | §2.13, F05 |
| #22840 | finalizers never run | §7.2 (F02 `not-live`) |
| #22841 | LANG01 says `dest` is SSA | §2.8 (V22) |
| #22843 | no icache flush in in-process arm64 exec | §6.2 `CodeMemory`, F05 |
| #22856 | `serialise` panics on oversized counts | §2.10, §2.13 |

The order of work: the spec first. Phase 1 runs in parallel. #22812 precedes #22813. The engine
contract types (LANG108 slice 25a) follow both, and #22814 and #22815 need them. #22815 needs
#22814. #22814 needs #22861. #22842 precedes the other platform slices, and the slices for
a seam precede that seam's work in #22819. #22820 needs #22819 and #22815.

## 12. Forward compatibility (pending #22831)

The IIR direction work (#22831: any language on IIR, possibly one or two runtime profiles, front
ends that never see IIR internals) may add ops, types and runtime profiles. LANG108 (in progress) is
its home. So the verifier, the oracle and the ledgers MUST be **data-driven** from the registry and
from per-back-end capability, type and limit tables. Growth then means adding table rows, not
rewriting rules. The registry (§2.4), the normative sources (§3.9), the error codes (§2.13) and the
ledger's columns (§4) are such tables.

Smalltalk-style integer promotion is expressed by a front end as an explicit check-then-promote
sequence (§3.5). It never changes the trap semantics of the plain ops.
