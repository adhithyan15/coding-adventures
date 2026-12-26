# LANG108 — IIR as a universal target

**Status:** Draft, 2026-12-25. Spec only. No code has landed for it.
**Tracks:** #22831 (direction), parent #22579 (validation), #22854 (Tetrad and tiny targets),
#22858 (front-end isolation), #22859 (swappable engines), #22864 (reverse leaks), #22866
(optimizer stage), #22890 (performance evidence, §16), #22957 (the main-only reconciliation job).
**Depends on:** [LANG01](LANG01-interpreter-ir.md),
[LANG83](LANG83-iir-standard-operation-registry.md),
[LANG85](LANG85-uniform-dynamic-value-representation.md),
[LANG107](LANG107-iir-pipeline-validation.md).

Code citations name a file under `code/packages/rust/` and an approximate line. They come from
reading the source. Nothing was run, so every "today" claim is a claim about the code, not a test
result.

The words MUST, MUST NOT and MAY are requirements.

## Why this spec

The owner set these goals (#22831, #22579 and follow-ups, 2026-12-25). Everything below serves
them.

| # | Goal |
|---|---|
| O1 | **Any language runs on IIR.** |
| O2 | **Real languages and historical ones are first-class test targets.** Lua, JavaScript, Ruby and Python on one side; Smalltalk first on the other. The repository is a wayback machine, so old languages come back and run on the same stack. |
| O3 | **Languages never see IIR internals, or anything underneath.** A language stops at compiling to IIR instructions. It does not know whether a VM exists, or what does. |
| O4 | **The boundary stops at each stage, and the interfaces are absolute.** Nothing leaks across them. |
| O5 | **Any implementation can be swapped and nobody notices.** Hyrum's law must have nothing to hold on to. |
| O6 | **An optimizer can run on any front end's IIR** without breaking it, and without knowing who wrote it. |
| O7 | **Every failure is a typed, plain-English error.** It has a stable code, says where it happened (function, instruction, op) and with which values, and gives a likely cause. |
| O8 | **Every OS or bare-metal facility sits behind an injectable interface** (LANG107 §6). |

The instruction set may grow to meet these goals. It grows by the rules in §11.

LANG107 says how to check that IIR does what it claims. This spec says what IIR is meant to become.
It is written so that validation does not freeze today's limits in place.

## Where checks run

This is the owner's standing CI rule. It governs every check in this spec:

> do not add or remove existing global checks and then move them to run locally. We can catch
> problems or drifts later or add reconciliation step that runs only on main runs.

| ID | Rule |
|---|---|
| CK01 | This spec adds no global check: nothing new runs on every PR, and nothing is scheduled. |
| CK02 | A heavy or repo-wide check runs locally through a documented script, `code/scripts/iir-*.sh`. |
| CK03 | Drift is caught by one reconciliation job that runs only on pushes to `main` and on `workflow_dispatch`. It runs the same scripts, reports, and never blocks a PR. #22957 is its home. |
| CK04 | A check's negative controls run in the same script, so they run in the same job. |
| CK05 | Per-package `BUILD` tests of a changed package are unaffected. A repo-wide check is not placed in one. |
| CK06 | Existing heavy, repo-wide every-PR checks move to the same pattern (local script plus the main-only job). The owner confirmed this on 2026-12-25 for `lang_matrix` (#22957). |

The scripts named below are planned. None exists yet.

| Script | Checks |
|---|---|
| `code/scripts/iir-ratchets.sh` | FI15 to FI19, the construction counts of §13.1, HL14 |
| `code/scripts/iir-perturbation.sh` | HL06 to HL09 over the conformance corpus |
| `code/scripts/iir-swap-drill.sh` | HL10, HL11, HL16 |
| `code/scripts/iir-translation-validation.sh` | OP09 to OP11 |
| `code/scripts/iir-perf.sh` | §16 |

A "ratchet" here is a committed baseline that only shrinks. Because it blocks no PR, a count can
rise on `main`. The job then reports it, and the fix is ordinary follow-up work.

## 1. Goals and non-goals

### 1.1 Goals

1. One IIR, one verifier, one reference interpreter (`iir-semantics`).
2. A static typed core, plus an abstract dynamic-value layer on top of it.
3. Each language defines its own meaning in IIR, in a library called a *prelude*.
4. Each back end chooses its own representation, or refuses with a typed error.
5. A front end talks to a typed builder and nothing else.
6. Optimization is its own stage, portable in and portable out.
7. Every engine sits behind one interface, with a closed, written observable contract.

### 1.2 Non-goals

| Non-goal | Reason |
|---|---|
| A second runtime (a "Lisp runtime" and a "static runtime") | The split is not real at the instruction level (§2.3). It would need two oracles and no rule for a program that mixes typed and dynamic code. Twig already mixes them. |
| A universal Semantic IR to IIR bridge | SIR is a source-to-source waist (SIR10). It carries ownership and effects so that it can print readable TypeScript, Rust or Go. Routing every executing language through it would put a second IR with different goals in the path (#21028). |
| One value representation on every back end | JVM, CLR, BEAM and Wasm-GC cannot use our tagged word without giving up their own GC and objects. |
| A language's rules inside a back end or an optimizer | Meaning is IIR (§2). |
| Perfect support for every feature on every back end | A typed refusal with a documented subset is a correct outcome. A miscompile is not. |
| Identical performance across engines | Speed is unspecified (§8.2). |

SIR still gives two patterns worth copying: a module-level feature manifest for fast rejection, and
"disambiguation is the front end's job".

### 1.3 Words

| Word | Meaning |
|---|---|
| module | an `IIRModule` |
| front end | code that turns source text into a module |
| back end | code that runs, compiles or translates a module |
| column | one way to run a module (VM, JIT, native, LLVM, Wasm, JVM, CLR, BEAM, and so on), as in LANG107 |
| engine | an implementation of the execution interface (§8.1) |
| pass | a portable-to-portable transformation of a module (§7) |
| driver | a composition root: the program or test harness that picks concrete implementations and wires them |
| registry | `STANDARD_OPS` in `interpreter-ir` (LANG83) |
| prelude | a module of IIR functions, written per language, that states the language's meaning |
| portable IIR | registry ops only, no column shaping; what front ends emit and passes return |
| column IIR | a portable module after one column's lowering passes |
| feature | a named capability a module needs, such as `closures` |
| refusal | a typed error raised because a column cannot do something |

## 2. Layers

### 2.1 Where the code stands: the runtime map

We already have more than two runtimes by accident. The table is the evidence.

| Crate | Value model | Who uses it | Evidence |
|---|---|---|---|
| `interpreter-ir` | none; ops are strings, registers are names, types are strings | everyone | `interpreter-ir/src/instr.rs:1-20` |
| `vm-core` | Rust enum `Value { Int(i64), Float, Bool, Str, HeapRef, Symbol(u32), Null }`; heap is `gc-core` `FlatHeap` | 39 crates depend on it, among them `jit-core`, `vm-runtime`, `lang-aot` and many front ends | `vm-core/src/value.rs:99-129` |
| `lang-runtime-core` | `LangBinding` trait: an 8-byte `Value` and 18 methods (`send_message`, `load_property`, `apply_callable`, ...) | only `dynval-runtime` implements it | `lang-runtime-core/src/binding.rs:175-464` |
| `dynval-runtime` | `LispyValue`, a tagged `i64` (int, nil, symbol, bool, pointer); cons and closure objects; process-global intern table | `twig-vm`, the CAS VMs, McCarthy Lisp, `lang-aot`, `twig-aot` | `dynval-runtime/src/lib.rs:1-60`, `dynval-runtime/src/intern.rs:65` |
| `twig-vm` | a **second IIR interpreter** (`dispatch.rs` is 7,178 lines); registers are `HashMap<String, LispyValue>`; does not depend on `vm-core` | Twig, McCarthy Lisp, Macsyma, Reduce, Maple, Derive | `twig-vm/Cargo.toml:7-16`, `twig-vm/src/dispatch.rs:128` |
| `iir-builtin-lowering` | rewrites `call_builtin "cons"` and friends into one of three forms | `lang-aot`, per column | `lang-aot/src/lib.rs:1160-1186`, `:1307-1315` |
| `twig-aot/runtime/*.c` | the tagged word again, in C (1,304 lines) | native and LLVM columns | `twig-aot/runtime/twig_runtime.c`, `twig-aot/runtime/dynval_runtime.c` |
| `iir-to-wasm`, `-jvm-class-file`, `-cil-bytecode`, `-beam` | host objects: `anyref` and `i31ref`, `Object`/`Integer`, boxed `object`, Erlang terms | managed columns | LANG85 §6 |
| `vm-runtime` | `vm-core` packaged for linking | AOT fallback | LANG15 |

So one Twig pair has four forms today:

| Column | A Twig pair is |
|---|---|
| `twig-vm` | a `LispyValue` |
| `vm-core` | a `FlatHeap` object (`iir-builtin-lowering/src/vm_lisp.rs`) |
| native, LLVM | a tagged word (`iir-builtin-lowering/src/dyn_repr.rs`) |
| Wasm, JVM, CLR, BEAM | a host object (`iir-builtin-lowering/src/dyn_repr_structural.rs`) |

`lang-aot/src/lib.rs` picks by calling a different list of `lower_*` passes in each
`compile_iir_to_*` function. That list is the real, unwritten description of what each column
runs. This spec makes it explicit.

Three more facts matter.

1. **`LangBinding` stalled.** LANG20 planned for `vm-core` to call it and to add `send`,
   `load_property` and `store_property` ops. Neither landed: `vm-core` never names `LangBinding`.
2. **The other approach works.** LANG83 says "representation is the IIR's; meaning is the
   language's" (`iir-builtin-lowering/src/lisp_semantics.rs:1-25`). The compiler emits truthiness
   and equality as IIR over `dyn_*` primitives. A Rust trait cannot be lowered to a `.class` or
   `.beam` file. IIR can.
3. **Some defined ops run nowhere.** No consumer handles `throw`, `catch`, `landingpad` or any
   `task_*` or `chan_*` op. `vm-core` has no closures (LANG107 §2.4); `twig-vm` and the managed
   back ends do.

### 2.2 The stages

```mermaid
flowchart TB
  FE["front end<br/>(parser and lowering)"] --> B["iir-builder<br/>typed API"]
  P["language prelude<br/>(IIR library)"] --> L["iir-linker"]
  B --> M["portable IIR"]
  M --> L
  L --> V1["verify: Portable stage"]
  V1 --> O["optimizer passes<br/>portable in, portable out"]
  O --> CL["shared core lowering (§17)"]
  CL --> VC["verify: Core stage"]
  VC --> E["engines<br/>(iir-semantics, vm-core, jit-core)"]
  VC --> LW["column lowering passes"]
  LW --> V2["verify: Lowered(column) stage"]
  V2 --> C["native / LLVM / Wasm /<br/>JVM / CLR / BEAM / tiny"]
  E --> H["host interfaces"]
  C --> H
```

| Layer | Who writes it | What it holds | Who may see inside |
|---|---|---|---|
| Portable IIR | `iir-builder`, passes | registry ops, declared types, declared features | the verifier, passes, engines, back ends |
| Language prelude | each language | truthiness, equality, method lookup, `doesNotUnderstand:`, metatable fallback, promotion | the same; it is ordinary portable IIR |
| Column IIR | a column's passes | representation choices and column shaping (tagged words, cons-cell fusion, trampolines) | that column only |

Rules:

- A front end MUST emit portable IIR. It MUST NOT emit column IIR.
- A pass or lowering MUST NOT change what a program means.
- `verify` runs at three named stages: **Portable** at front-end exit (and after each portable
  pass), **Core** after the shared lowering layer (and after each core pass, §17.3), and
  **Lowered(column)** before a column consumes its own IIR. LANG107 §2.11 owns who calls it.
- The oracle judges portable IIR. It never judges a column's representation.
- Engines and column lowerings consume `Core`, never `Portable` (§17.2).
- Meaning lives in the prelude. `LangBinding` MUST NOT be the cross-column contract (§13.3).

### 2.3 Lisp-flavoured or not

The owner asked whether we need two kinds of runtime. We do not.

| Aspect | Lisp-flavoured | Static | A different runtime? |
|---|---|---|---|
| Values | one uniform self-describing value | unboxed typed scalars | No. LANG85 §2.1 already puts both in one function: `Dyn` and `Raw(T)`, decided by declared type. |
| Closures, environments | everywhere | rare (ALGOL call-by-name needs thunks) | No. A shared need. |
| Symbols, interning | core | not needed | A service a module asks for. |
| Conses, lists | the data model | arrays and records | Both are heap objects with typed fields. |
| Dynamic dispatch | by tag | static calls | The real gap: **no object model exists at all.** |
| GC precision | any slot may hold a pointer | pointer slots known statically | The same collector. LANG85 makes `dyn` slots precise roots. |
| Tail calls | required by Scheme | optional | A kind of call. |
| Eval, macro time | core | none | A host service: compile and link a module at run time. |

No row needs a second instruction set or a second interpreter. The split that does exist is not
Lisp against static. It is **tagged-word columns against host-object columns**, and that is a back
end fact.

## 3. Value model

### 3.1 Static types

A portable module declares a type for every register, parameter and return. The builder offers a
closed `Type` enum:

| Type | Meaning |
|---|---|
| `U4` `U8` `U16` `U32` `U64` `I8` `I16` `I32` `I64` | fixed-width integers |
| `F32` `F64` | floats |
| `Bool` | true or false |
| `Str` | an immutable byte string (LANG83 "What a string is in the IIR") |
| `Dyn` | a self-describing value (§3.2) |
| `Ref(kind)` | a reference to a heap record of a named kind |
| `Array(T)` | an array of `T` |
| `Closure` | a function value with captured state |

`U64` is not valid on integer arithmetic, compare or shift ops until an unsigned family exists
(LANG107 §2.9).

The serialised form of a type stays a string (LANG01). The grammar of those strings is owned by
LANG107 §2.9. `dyn` is part of it (LANG85 §2.1), and the grammar is versioned with the registry
(§11.1).

### 3.2 Abstract `Dyn`

`Dyn` is **abstract**: a kind plus a payload. It is not a bit pattern.

| Kind | Payload | Status |
|---|---|---|
| integer | a full `i64` | today |
| nil | none | today |
| boolean | `true` or `false` | today |
| symbol | a name (compared by name) | today |
| pair | two `Dyn` values | today |
| float | `f64` | planned (G15) |
| string | bytes | planned (G15) |
| array | `Dyn` elements | planned (G15) |
| object | a reference to an object with a class | planned (G15, with G5) |

- The oracle holds the abstract value. It MUST NOT define `Dyn` as a tagged word.
- A dynamic integer is a full `i64`. A column that cannot hold a value MUST raise a typed error. It
  MUST NOT truncate or wrap it.
- A language MAY narrow the range as part of its own meaning. Twig does: its integers are 61-bit
  fixnums on every column, and out-of-range results raise `Trap.Overflow` (LANG85 §5.4 and §11.1).
  That rule is IIR emitted by Twig's front end or prelude. It is not a limit of `Dyn`.

### 3.3 Representation is the column's choice

| Column family | `Dyn` today | Holds a full `i64`? |
|---|---|---|
| Oracle (`iir-semantics`) | abstract kind and payload | yes |
| `vm-core` | `Value` enum and `FlatHeap` objects | yes |
| `twig-vm` | `LispyValue` tagged word | no |
| native, LLVM | tagged word (LANG85) | no; 61 bits. Beyond that, a typed run-time refusal; never `Trap.Overflow`, which is program meaning. Boxing MAY come later. |
| Wasm, JVM, CLR, BEAM | host objects and terms | depends on the lowering; each column's limit table says (§4.2) |

A typed region stays raw (LANG85 §3). `Dyn` costs nothing in a module that never uses it.

## 4. Features

A **feature set** is a declared set of features. It is not a runtime.

A module lists what it requires. A column publishes what it lowers. A mismatch is a typed refusal
before any code runs.

### 4.1 The module manifest

The serialised module header records:

| Field | Meaning |
|---|---|
| `registry_version` | the `REGISTRY_VERSION` the module was written against |
| `features` | the required feature tags |
| `scalar_types` | the scalar types the module uses, including the widest integer |
| `host_functions` | the host-function declarations (§17.1 HC02): `IIRModule::host_functions: Vec<HostFunctionDecl>`, each a name and a `HostSignature` (LANG107 §3.2) |

Feature tags, one per `OpSpec` (§11.3):

| Tag | Covers |
|---|---|
| `Core` | scalar ops, branches, calls, and portable memory and arrays |
| `Dyn` | the dynamic-value ops |
| `Closures` | closures and cells |
| `Objects` | records with classes and message send |
| `Unwind` | raise, handlers, non-local return |
| `Coroutines` | one-shot stack switching |
| `BigInt` | arbitrary-precision integers |
| `TailCalls` | guaranteed tail calls |
| `Concurrency` | tasks and channels |
| `HostFunctions` | `host_call` to an embedder's functions (§17.1 HF rules) |

Later features (`identity_swap`, `heap_snapshot`, `reflection`) get their own tags when they are
specified.

The verifier MUST reject a module that uses a feature it does not declare. A module that declares a
feature it does not use is legal.

### 4.2 Column tables

Every column publishes four tables. Columns are data, not a fixed list, so `twig-vm` and a tiny
target can join.

| Table | Answers | Today |
|---|---|---|
| Op support | is each registry op `Lowered` or `Refused`? | exists: `OpSupport` and `check_op_support_table` (`interpreter-ir/src/op_registry.rs:180`, `:778`) |
| Feature support | is each feature lowered? A column refuses once per module, not once per op. | new |
| Type support | which scalar types can the column hold? | new |
| Limits | registers, call depth, memory, `Dyn` integer range | new |

Without type and limit tables a column cannot say "I do `add`, but only at 8 bits".

### 4.3 Typed refusals

The free-text reason in `OpSupport::Refused` is replaced by a typed `RefusalReason`. A sketch of
the cases, not a final API:

| Case | Example message |
|---|---|
| unsupported op | "The JVM column cannot run `obj_become`, used in `Account>>swap` at instruction 4." |
| unsupported feature | "This module needs coroutines. The native column does not have them yet." |
| unsupported type | "The 4004 bytecode column holds at most 8-bit integers. `main` uses `i64`." |
| limit exceeded | "Call depth 9 is needed. This column allows 4." |
| newer registry | "This module was written for registry version 3. This build reads version 2." |

Rules:

- A refusal MUST happen before the first effect whenever the manifest or the module text is enough
  to decide it.
- Some limits show only at run time, such as a `Dyn` integer too large for a tagged column. Then the
  column MUST raise a typed refusal. It MUST NOT return a wrong value or raise a trap.
- Through `IirEngine`, a refusal is `Ending::Refused { reason }` (LANG107 §3.2). An engine may refuse
  only `experimental` features and published limits (HL16).
- The conformance ledger records each program's `requires` and the typed refusal reason, so
  `refused-ok` (LANG107 §4.4) is checked against the tables, not against message strings.

## 5. The front-end contract

This section is a hard rule, not a guideline.

**A front end stops at portable IIR.** It does not know whether a VM exists underneath, or what
does. The typed builder crate, `iir-builder`, is the only supported way to produce IIR.

### 5.1 What front ends can see today

| Leak | Evidence |
|---|---|
| Raw op strings | Front ends have their own `emit(op: &str, ...)`: `python-iir-compiler/src/int_lower.rs:1130`, `cobol-iir-compiler/src/lib.rs:305`, `dartmouth-basic-iir-compiler/src/lib.rs:385`. There are more than 400 `IIRInstr::new` call sites in the front-end crates. |
| Hand-made register names | A scheme per crate: `py{n}` (`python-iir-compiler/src/int_lower.rs:1125`), `v{n}` (`mccarthy-lisp-iir-compiler/src/lib.rs:781`), `_n{i}` (`nib-iir-compiler/src/lib.rs:1492`), `_t{i}` (`dartmouth-basic-iir-compiler/src/lib.rs:382`), `__t{n}_{prefix}` (`twig-ir-compiler/src/compiler.rs:584`), `itm_{name}` (`cobol-iir-compiler/src/lib.rs:471`). #18440 was the result. |
| Type-hint strings | About 2,000 literals such as `"i64"`, `"any"` and `"ref<any>"` in front-end sources (600 in COBOL alone). |
| Heap and GC knowledge | `"ref<LispyPair>"` is spelled in Twig (19 literals in `twig-ir-compiler/src/compiler.rs`) and in seven CAS and Lisp front ends. Brainfuck emits `load_mem` and `store_mem` directly. |
| Column shaping: BEAM | Twig keeps instructions adjacent "for `iir-to-beam`'s cons-cell fusion look-ahead" (`twig-ir-compiler/src/compiler.rs:3697`). |
| Column shaping: CLR | Nib avoids `jmp_if_true` because "the CLR textual `.il` path has no `jmp_if_true`" (`nib-iir-compiler/src/lib.rs:1117`). |
| Column shaping: validators | Twig rewrites `any` because "the IIR-to-* validators reject `any`" (`twig-ir-compiler/src/compiler.rs:1954`). |
| Runtime coupling | 7 of 21 `*-iir-compiler` crates have a normal dependency on `vm-core` (ALGOL, Brainfuck, BASIC, JavaScript, Perl, Python, Ruby). Brainfuck and BASIC also depend on `jit-core`. The #22858 inventory, which covers 25 front ends and lifters, counts 10 that link `vm-core`. |

### 5.2 What the builder offers

| Leak | Replacement |
|---|---|
| op strings | one method per registry op, generated from `STANDARD_OPS`. A misspelt op is a Rust compile error. |
| register names | opaque `Reg` handles from `f.new_reg(ty)`. User variables use `f.named(source_name)`, mangled into a namespace no pass can generate. This closes the #18440 class. |
| type strings | the `Type` enum of §3.1 |
| heap kinds, GC | `b.record_type("Pair", fields)`, `b.new_record(...)`, `b.field_get(...)`. Column lowering inserts `safepoint`. |
| column shaping | none. The column normalises (§6). |
| runtime coupling | `run_source` and every `run_*` move to driver crates. |

`IIRInstr`'s string fields stay. They are the serialised form, not the front-end API.

### 5.3 Preludes

A prelude is a library of portable IIR, built with `iir-builder` and linked with the program by
`iir-linker`.

- It states the language's meaning: truthiness, equality, method lookup, `doesNotUnderstand:`,
  metatable fallback, numeric promotion.
- Language builtins (`cons`, `py_print_float`) stop being unregistered `call_builtin` names. They
  become prelude functions. A prelude uses registry builtins for the neutral work underneath.
- It is verified like any module.
- There is one prelude per language, with no per-column variant and no column-conditional code; FI06
  to FI11 bind preludes. Passes and column lowering treat it as ordinary IIR: they MUST NOT recognise
  a prelude function by name, symbol, module or language, nor substitute an implementation.
  The one exception is a proven intrinsic for the shared core prelude (§17.4).
- It reaches the outside world only through host calls and `rich` forms, backed by injected
  interfaces (O8, §17.1).

The IIR supplies representation-neutral primitives only. It learns no language's rules.

### 5.4 The port rule: canonical form

Moving a front end onto the builder MUST NOT change behaviour. A port is judged like this:

- The old and new output MUST be **byte-identical after canonical renaming**. Registers are renamed
  `r0`, `r1`, ... and labels `L0`, `L1`, ..., in order of first appearance. Nothing else changes.
- The tool is `interpreter-ir::canon` (`canonicalise`, `canonical_digest`).
- The conformance ledger's program digest is the sha256 of the canonical form, so digests survive
  the builder migration.
- Every port MUST also leave every ledger cell unchanged, because some passes depend on how names
  are spelled.

This compares two builds of one front end during a port. It is not a promise about IIR shape
(OP07).

## 6. Layer boundaries and isolation

### 6.1 A front end's only output

| ID | Rule |
|---|---|
| FI01 | A front end's only output is portable IIR, produced through `iir-builder`, plus typed diagnostics. |
| FI02 | A front-end crate MAY depend only on: its own lexer, parser and type-checker crates (and the generic lexer and parser engines they use), `iir-builder`, and its language prelude. Any other dependency is an explicit, reviewed allowlist entry. |
| FI03 | It MUST NOT depend on `vm-core`, `jit-core`, `aot-core`, `lang-aot`, any `iir-to-*` back end, `gc-core`, `dynval-runtime`, `lang-runtime-core` or `twig-vm`. Dev-dependencies on these crates MUST NOT exist in the end state. They are counted from the first ratchet as a separate shrink-only number; run-the-program tests move to driver or conformance crates (#22858). |
| FI04 | It MUST NOT use `interpreter-ir`'s instruction constructors. It does not depend on `interpreter-ir`; the builder re-exports only opaque handles and contract types. |
| FI05 | `run_source` and `run_*` live in driver crates, which are composition roots. A driver may run IIR, but it builds IIR only through `iir-builder` (#22858). |

### 6.2 No knowledge flows down to the front end

| ID | Rule |
|---|---|
| FI06 | No back-end or column name appears in front-end code. |
| FI07 | No output is shaped for a back end's quirks: no adjacency tricks, no avoided ops, no renamed types (the three "column shaping" rows of §5.1). |
| FI08 | No heap-kind or representation name, such as `ref<LispyPair>`. |
| FI09 | No GC, safepoint or other collector op. |
| FI10 | A front end takes no target, profile, feature budget, column table or refusal as input, and has no Cargo feature or `cfg` per column. A driver MUST NOT re-invoke a front end with different options after a refusal. The builder derives the manifest's `features` from the ops used; the front end does not declare them. |
| FI11 | No op, type or register name is spelled as a string, and no pseudo-op is left for someone else to lower. |

A column that cannot handle the natural form MUST normalise it in its own pass, or refuse with a
typed error. The front end does not change.

### 6.3 No knowledge flows up from the layers below

| ID | Rule |
|---|---|
| FI12 | No stage after the front end reads `module.language`, or any other origin tag, to change what a program means. The field is for diagnostics only. |
| FI13 | Language meaning comes only from the prelude and the IIR itself. |
| FI14 | The front end returns the program together with its prelude, and the driver links them. A driver MUST NOT apply a lowering chosen by source language. Such a pass belongs in the front end or the prelude. |

What the code does today (searched `interpreter-ir`, `vm-core`, `jit-core`, `aot-core`,
`lang-aot`, `iir-to-*`, `iir-builtin-lowering`, `twig-aot`, `twig-vm`, `iir-linker`):

| Finding | Evidence |
|---|---|
| No semantic branch on `module.language` was found. The old `is_lisp_language` gate has been removed: "An IR that needs to know its source language is not language-agnostic." | `iir-builtin-lowering/src/dyn_repr.rs:156-161` |
| Doc comments still describe that gate. They are stale. | `iir-builtin-lowering/src/dynamic_arith.rs:60`, `:172` |
| The driver runs a Brainfuck-only lowering chosen by `Language`. This breaks FI14. | `lang-aot/src/lib.rs:743-751`, `:3297` |
| The linker copies the first module's `language` onto the merged module. Harmless while FI12 holds. | `iir-linker/src/merge.rs:231` |
| The JIT driver gives McCarthy Lisp and Macsyma their own lowering sequences, chosen by entry point. | `lang-aot/src/jit_lisp.rs:184`, `:218` |

Some layers carry one language's meaning without reading its name. #22864 tracks these.

| Finding | Evidence |
|---|---|
| The shared `lower_dyn_repr` pass applies Lisp truthiness, `not`, `equal?` and exit-code rules to any module that reaches it. | `lang-aot/src/lib.rs:1180`, `lang-aot/src/jit_lisp.rs:188` |
| A Lisp type name, `ref<LispyPair>`, is part of back-end contracts. | `iir-to-wasm/src/validate.rs:27-31` and the other back ends (#22864) |
| Language names appear in emitted symbols. | `iir-to-cil-bytecode/src/il_text.rs:33` (`MccarthyEntry`) |

Each moves into a prelude, a neutral pass selected by declared features, or a neutral contract.

### 6.4 The boundary table

The stages are: front end, builder, Portable verify, optimizer, shared core lowering, Core verify,
core passes, engine or column lowering, Lowered verify, back end, host (#22866, §17). Each stage consumes **only** the published contract of the stage before
it. Nothing skips a stage, and nothing reaches back. Names marked "proposed" do not exist yet.

| Boundary | Interface | Owner crate | What may cross |
|---|---|---|---|
| front end to builder | the `iir-builder` API (proposed) | `iir-builder` | opaque handles, `Type`, names of user symbols, source spans, typed errors |
| builder to linker | `iir_linker::link` | `iir-linker` | portable modules, imports, exports |
| linker to verifier | portable `IIRModule` in, `VerifiedModule<Portable>` out (proposed) | `interpreter-ir` | a portable module and its manifest; or a `VerifyReport` |
| verifier to optimizer | `IirPass` (§7.1, proposed) | contract in `interpreter-ir`; pass manager in its own crate | `VerifiedModule<Portable>` both ways, or a typed `PassError` |
| optimizer to shared lowering | the lowering layer (§17.3, proposed) | `iir-builtin-lowering`; the core prelude in `interpreter-ir` | `VerifiedModule<Portable>` in; `VerifiedModule<Core>` out, or a typed error |
| core module to engine | `IirEngine` (§8.1, proposed) | `interpreter-ir` | a `VerifiedModule<Core>`, arguments, the granted host interfaces, `Limits`; an `Outcome` or `EngineError` |
| core module to column lowering | a column lowering trait (proposed), with its tables (§4.2) | contract in `interpreter-ir`; each back end implements it | `VerifiedModule<Core>` in; `VerifiedModule<Lowered>` for that column, or a typed refusal |
| lowering to emitter | `VerifiedModule<Lowered>` for that column | inside one back end | column IIR; never visible outside that column |
| runtime to collector | `BlockSource` and `GcSchedule` (LANG107 §7.2, proposed) | `gc-core` | opaque references; typed out-of-memory errors |
| engine or artifact to host | the platform interfaces of LANG107 §6 (`ProgramOutput`, `FileStore`, `MonotonicClock`, `NativeLinker`, `CodeMemory`, ...) | as #22825 decides | bytes, typed errors, scoped capabilities |
| driver | the composition root | each program or test harness | the only code that names concrete implementations |

An interpreting engine takes a `Core` module (§17.2). Any further lowering it needs is private to it,
and its result is still verified at the Lowered stage.

`VerifiedModule<S: Stage>` is LANG107 §2.11's typestate. `S` is `Portable`, `Core` or `Lowered`; a
`Lowered` value carries its column as a value (`.column()`). It can be built only by verifying. It offers no
way to change instructions; only profiler fields are writable. `profile_slots_mut` is
engine-private: no profile data from one engine reaches another. To change a module, take it out and
verify it again. The matching run-time choice of stage, which `verify_with` takes, is the enum
`StageId`.

### 6.5 Portable and lowered-only forms

LANG107 §2.9 leaves this to LANG108: which ops and type hints are **lowered-only**. The registry row
records it, and the `Portable` stage refuses them. *(Proposed default; owner may override.)*

| Form | Stage | Reason |
|---|---|---|
| `gc_alloc`, `gc_field_load`, `gc_field_store`, `gc_collect`, `safepoint` | lowered-only | collector knowledge (FI09) |
| `box`, `unbox` | lowered-only | representation conversions |
| `load_reg`, `store_reg` | lowered-only | registers by index; portable code uses opaque handles |
| `alloc`, `field_load`, `field_store` | portable | the record ops behind `b.new_record` and `b.field_get` |
| `ref<Name>` | portable only when `Name` is a record type the module declares, or `any` or `exception` | heap-kind names are otherwise a leak |
| `call_builtin` to a name not in the registry | lowered-only | otherwise an unregistered name is a private front-end-to-runtime channel; no host interface has a method for one. After the §17.5 cutover the only portable `call_builtin` names are `rich` rows, and a `Core` module holds no `call_builtin` at all (DE08) |
| the type hint `any` | lowered-only | the builder's `Type` has no `any` |

The builder offers no lowered-only op.

[LANG83](LANG83-iir-standard-operation-registry.md) amendment A2 decides `load_mem` and `store_mem`
against the byte ops. Both forms are portable, but flat memory (`load_mem`, `store_mem`) is
`deprecated` in favour of byte buffers, and the Brainfuck port uses byte buffers. Today's front ends emit several lowered-only forms. They are ledger cells until
ported; the rule is not loosened (LANG107 §2.12).

### 6.6 Enforcement

| ID | Check |
|---|---|
| FI15 | A dependency-allowlist check reads the `Cargo.toml` of every front-end crate (`*-iir-compiler`, `twig-ir-compiler`, and their preludes), and counts dev-dependencies from the first ratchet as a separate shrink-only number (FI03, #22858). |
| FI16 | A lexical detector scans front-end and prelude sources for column names, representation names and `IIRInstr::new`. |
| FI17 | A test walks each front end's resolved normal and dev-dependency graphs, separately, and fails if either contains a runtime, back-end, GC or engine crate. A direct-dependency check alone would miss a transitive one. |
| FI18 | FI15 to FI17 are shrink-only ratchets with a committed baseline, in the style of `monkey_patch_policy.py`. A fix lowers its entry in the same change. No count may rise. They run through `code/scripts/iir-ratchets.sh` and the main-only job (CK02, CK03), not in per-PR CI. |
| FI19 | Each check has a negative control: a planted forbidden dependency, a planted column name and a planted constructor call each fail it. The controls run in the same script and job (CK04). |

#22858 holds the inventory and the seed counts. Drivers that construct IIR are counted as their own
category.

## 7. The optimizer stage

An optimizer runs on any front end's IIR. It does not know or care who wrote it.

### 7.1 The pass interface

| ID | Rule |
|---|---|
| OP01 | Optimization is its own stage with one interface shape: a verified module of one stage in, the same stage out, verified again. Portable passes run before the shared lowering (`Portable` to `Portable`); core passes run after it (`Core` to `Core`, §17.3 CL08). Every OP rule binds both. |
| OP02 | A pass may use only the IIR specification (LANG01, LANG83, LANG107) and the module's declared features. |
| OP03 | A pass MUST NOT read `module.language`. |
| OP04 | A pass MUST NOT match front-end idioms by name: register-name schemes, emitted symbol names, representation names. |
| OP05 | A pass MUST NOT depend on how a particular front end shapes its code. |
| OP06 | A pass that cannot handle a module returns a typed error and leaves the module unchanged. It never produces output that does not verify. |
| OP14 | The pipeline is chosen without reference to source language, engine or column. Column-specific optimization lives in column lowering. |
| OP15 | A pass MUST NOT read profile slots, diagnostics or any engine output. |
| OP17 | `PassError` never reaches the program's outcome; the manager skips the pass. |

A proposed shape:

```rust
pub trait IirPass {
    fn name(&self) -> &'static str;
    fn run(&self, module: &VerifiedModule<Portable>)
        -> Result<VerifiedModule<Portable>, PassError>;
}
```

The sketch shows the portable pass. A core pass has the same shape over `VerifiedModule<Core>`.
The input is borrowed, so an error cannot damage it. The return type cannot be built without
`verify`, so OP01 holds by construction. A **pass manager** runs a list of passes chosen by the
driver (within OP14). A rewrite function inside a pass may return a plain `IIRModule` (LANG107 §2.11); the pass
verifies it before returning.

The rule IDs OP01 to OP17 here are not the slice labels OP-1 to OP-5 of #22866.

### 7.2 What a front end may rely on

| ID | Rule |
|---|---|
| OP07 | A front end may rely only on the closed observable contract (§8.2). It MUST NOT rely on its IIR keeping any shape. |

A pass may change register names, the order of instructions beyond data and control dependencies,
dead code and redundant moves.

### 7.3 Correctness

| ID | Rule |
|---|---|
| OP08 | For every module `m`, the observable contract of the optimized module equals that of `m`: the same outcome, trap kind and code, output bytes and return values. Only the resources used may differ. |
| OP16 | A pass MUST NOT remove or introduce non-termination. |
| OP09 | **Translation validation.** The oracle runs before and after each pass and pipeline, on the whole conformance corpus and on generated programs (#22816). It runs through `code/scripts/iir-translation-validation.sh` and the main-only job (CK02, CK03). |
| OP10 | **Perturbation.** Pipeline on, off, each pass alone and random order are perturbation dimensions of the harness (§8.3). |
| OP11 | **Negative control.** A deliberately miscompiling pass, such as a constant folder that ignores the overflow trap, MUST turn the ledger red. It runs in the same script and job as OP09 (CK04). |

A pass that removes instructions can change when fuel runs out. That point is already unspecified
(§8.1).

### 7.4 Traps are observable

| ID | Rule |
|---|---|
| OP12 | A pass MUST NOT remove a possibly trapping op, or move it across another observable effect, unless it proves the op cannot trap. The proof may use only the contract and the integer rules of §9. An op is possibly trapping if its registry row can trap, or if the row is narrow-checked (LANG83 amendment A2) and its type hint is narrow. |
| OP13 | A constant fold MUST obey the integer family. Folding a plain op whose result is out of range folds to the trap, never to a wrapped value. |

So a plain `add` with an unused result is not dead code unless it cannot overflow. The same holds
for `sub`, `mul`, `neg`, `div`, `mod`, `shl` and `shr`, which can all trap. A `mov` or a load with a
narrow hint is not dead code either, unless it is proved in range.

### 7.5 Today's passes

| Pass | What it really is | What must happen |
|---|---|---|
| `jit-core` `CIROptimizer` (constant folding, dead-code elimination) | works on CIR, the JIT and AOT internal form, not on portable IIR (`jit-core/src/optimizer.rs:1-30`, `aot-core/src/core.rs:210`) | move its optimizations to an `IirPass`, or keep it as a column-internal pass that still obeys OP12 and OP13 |
| `iir-refinement-pass` | a checker of refinement obligations, not an optimizer; wired into `twig-aot` (`twig-aot/src/lib.rs:411`) | moves under `IirPass` (#22866) as a pass that checks and returns the module unchanged; it reads only declared annotations |
| `iir-builtin-lowering` | **column lowering**, not portable optimization | belongs to the column lowering stage |
| `lang-aot` `lower_*` passes | column lowering | the same |

Two problems are already visible in `CIROptimizer`, from reading it. Fixing them is bug #22868:

- It folds `add`, `sub` and `mul` with wrapping arithmetic (`jit-core/src/optimizer.rs:283-285`).
  Under the trap rule that breaks OP13 for an out-of-range result.
- Its dead-code rule keeps only ops with side effects, and its header's list does not include `add`
  or `div` (`jit-core/src/optimizer.rs:17-30`). Removing one that would trap breaks OP12.

A front end also runs it today (`brainfuck-iir-compiler/src/vm.rs:271`), which breaks FI03.

## 8. Swappability and Hyrum's law

If the VM were replaced tomorrow, nobody outside the engine crates should be able to tell. Hyrum's
law says that with enough users, every observable behaviour gets relied on. The answer is to keep
what is observable small, written down and enforced, and to make everything else unreliable.

### 8.1 One engine interface

| ID | Rule |
|---|---|
| HL01 | Drivers, tools and tests run IIR only through one narrow execution interface. |
| HL02 | `vm-core`, `jit-core` (interpreter plus compiled code), `iir-semantics` (the oracle) and `twig-vm` (while it lives) implement it. A compiled column MAY implement it through an adapter. |
| HL03 | Only a composition root names a concrete engine. |

The rule IDs HL01 to HL16 (with HL05a and HL05b) here are not the slice labels HL-1 to HL-6 of #22859.

A proposed shape:

```rust
pub trait IirEngine {
    fn run(
        &mut self,
        module: &VerifiedModule<Core>,
        entry: &str,
        args: &[Value],          // contract values, not an engine's values
        // One narrow interface per facility. `None` means "not granted" (§17.1 DE11).
        input: Option<&mut dyn ByteInput>,
        stdout: Option<&mut dyn ByteOutput>,
        stderr: Option<&mut dyn ByteOutput>,
        ports: Option<&mut dyn Ports>,
        host: Option<&mut dyn HostFunctions>,   // the embedder's functions (§17.1 HF)
        limits: Limits,          // fuel, max_call_depth, max_heap_bytes
    ) -> Result<Outcome, EngineError>;
}
```

Choices behind the shape:

- The trait and its contract types live in `interpreter-ir`. So `iir-semantics` can implement it
  and still depend on `interpreter-ir` only (LANG107 §3.7).
- It takes a `Core` verified module (§17.2), so no engine can be handed an unchecked one or a form
  it must give its own meaning. A runner inside the engine that needs a `Lowered` stage (LANG107
  §2.11) lowers and verifies privately.
- Each `run` starts from fresh program state. A REPL needs state that lasts across calls; that is a
  separate session interface with its own contract.
- Debugging, profiling and coverage are not on this trait (§8.2).
- `ByteInput`, `ByteOutput`, `Ports`, `HostFunctions`, `Limits`, `Outcome`, `Ending`, `EngineError` and the contract
  `Value` are those of LANG107 §3.2, and live in `interpreter-ir`. `Ports` is defined over the
  contract `Value`. No engine's internal value type crosses this trait.
- There is no single host object. A driver injects each facility on its own, and only the ones the
  module's capability manifest names and the driver chooses to grant (§17.1).
- Exceeding `fuel`, `max_call_depth` or `max_heap_bytes` is a typed budget outcome. The point at
  which a limit is hit is unspecified, because engines count differently.

### 8.2 The observable contract

| ID | Rule |
|---|---|
| HL04 | The observable contract is **closed**. The table below is the whole of it. |
| HL05 | Everything else is **UNSPECIFIED** and may change without notice. No caller may rely on it. |
| HL05a | `EngineError`, `Outcome` and their codes come from one engine-neutral table in `interpreter-ir`. A layer-specific code (`VmError`, `JitError`, `Internal`) never crosses `IirEngine`. An error's `Location` and value fields are diagnostics: unspecified, and they change under optimization. |
| HL05b | The diagnostics interface is readable only by composition roots and per-engine tests; no test under the swap drill asserts on it, and an engine MAY return nothing. No host call or diagnostic exposes engine identity to a program. |

| Observable | Detail |
|---|---|
| output bytes | program output written through the `stdout` and `stderr` `ByteOutput`s, each stream in order; interleaving between the two streams and the chunking of writes are unspecified |
| outcome kind | returned, trapped, out of fuel, call depth exceeded, heap limit exceeded, or refused |
| port traffic | the ordered sequence of `(port, value)` writes (`io_out`) and of `io_in` requests made through `Ports`; its interleaving with stdout and stderr is unspecified |
| host calls | each `host_call` an engine makes: the function name and the argument values, in program order (§17.1 HC05) |
| trap kind and error code | the closed trap table (LANG83) and stable error codes |
| returned values | the abstract value of §3, with floats bit for bit and all NaNs as one |

Unspecified, for example:

- timing and performance;
- the interleaving of stdout and stderr;
- the chunking of writes;
- an error's location and value fields;
- memory addresses and heap layout;
- register names;
- GC timing and finalization order;
- whether code was interpreted or compiled;
- the wording of an error message, beyond its stable code;
- `Debug` output;
- iteration order of unordered collections;
- deoptimisation and profiling counters.

Counters and profiles are exposed only through a **diagnostics interface** that is versioned on its
own. They are never part of program semantics. A language that promises an order (such as insertion
order) MUST build it in its prelude.

An error still carries its location and values, for people to read (O7). Programs and tests match on
the code. Through `IirEngine` the trap kind is only in `Outcome`; an engine never writes it to an
output interface. The driver prints the human `trap: <kind>` line to stderr from `Outcome`. A compiled artifact
prints its own line, and that column's parser strips it (LANG107 §2.13 E7). Neither line is program
output.

### 8.3 Perturbation: unspecified things are unreliable on purpose

| ID | Rule |
|---|---|
| HL06 | The conformance harness runs each program under a recorded perturbation seed. The full perturbation run is `code/scripts/iir-perturbation.sh`, locally and in the main-only job (CK02, CK03). |
| HL07 | The seed varies the unspecified things that are cheap to vary (table below). |
| HL08 | Any observable difference is a spec gap or an engine or pass bug. Fix the spec or the code. It enters the ledger as `perturbation-divergent`. |
| HL09 | Perturbation is injected through options with production defaults. No global flag and no environment variable (LANG107 §7.5). |

| Varied | Range |
|---|---|
| GC schedule | collect at every safepoint, or never (where memory allows). Uses LANG107's `GcSchedule`. |
| JIT | on, off, or compile at first call |
| hash seeds | randomised per seed, through an injected entropy source |
| register and label names | renamed before the engine sees the module |
| our heap | allocation order and address offsets |
| output streams | interleaving and write chunking |
| error locations | the location and value fields of errors |
| engine | a different conforming engine per run |
| optimizer pipeline | on, off, each pass alone, random order |

The seed is in the ledger, so regenerating gives the same bytes (LANG107 §4.5).

### 8.4 The swap drill

| ID | Rule |
|---|---|
| HL10 | The swap drill runs the whole conformance ledger and every driver test suite with the engine swapped: at least `vm-core` with `iir-semantics`, and `vm-core` with `jit-core`. It is `code/scripts/iir-swap-drill.sh`, run locally and by the main-only job; it is not a per-PR check (CK01 to CK03). |
| HL11 | A test that passes on only one engine depends on unspecified behaviour. It is a finding. |
| HL16 | An engine in the swap set MUST accept every module using only `stable` features. Refusal is allowed only for `experimental` features and published limits. Differences in refusal sets are the only permitted visible difference, and the drill reports them. |

A drill passes when nothing outside the engine crates notices the swap. Programs the oracle answers
with `Unsupported` (LANG107 §3.1) are listed as gaps in the drill. They never count as passing. A gap
is not a permitted refusal: it is open work against HL16. LANG83 amendment A2 (#22861) closed that
work for the data ops.

### 8.5 Opaque public surfaces

| ID | Rule |
|---|---|
| HL12 | Engine and runtime crates export only contract types: opaque handles, sealed traits and `#[non_exhaustive]` enums. |
| HL13 | No internal type (`Frame`, `Value`, `FlatHeap`, `LispyValue`) crosses the engine interface. |
| HL14 | A public-API ratchet keeps a committed list of exported items per crate. The list may shrink. Growth needs a written justification. It runs, with its negative control, through `code/scripts/iir-ratchets.sh` and the main-only job (CK02 to CK04). |

Today the surfaces are wide. `vm-core` exports its `frame`, `dispatch`, `value` and `profiler`
modules (`vm-core/src/lib.rs:42-60`). `twig-vm` re-exports `LispyValue` and `LangBinding`
(`twig-vm/src/lib.rs:90-92`). The `Value` in §8.1 is a new contract type, not either of these.

A sealed trait cannot be implemented outside its family. `IirEngine` itself is implemented by
several crates, so it is guarded by review and the public-API list, not by the language alone.

### 8.6 The same rule at every boundary

| ID | Rule |
|---|---|
| HL15 | Each boundary in §6.4 has a written contract, at least two implementations (the real one plus the oracle, a fake or a fault implementation), and perturbation of its unspecified behaviour. |

| Boundary | Contract | Second implementation | What is perturbed |
|---|---|---|---|
| verifier | LANG107 §2 | a test fake that only rejects, to prove consumers obey | `detail` wording is not contract |
| optimizer | §7 | the identity pass, and the miscompiling control | pipeline choice and order |
| column lowering | tables and refusals (§4) | the oracle, as the judge of meaning | register names, pass-local temporaries |
| collector | `BlockSource`, `GcSchedule` | a fault `BlockSource` (LANG107 §7) | schedule, addresses, allocation order |
| platform interfaces | LANG107 §6 | a fake with a fault plan (PI08) | short reads and writes, clock jumps, ordering the contract does not fix |

A fake can never create a `VerifiedModule`.

## 9. Integer semantics

There are three families. The op chooses the behaviour. No VM mode or back-end option may change
it.

| Need | Ops | Result on overflow | Users |
|---|---|---|---|
| **trap** (default) | `add`, `sub`, `mul`, `neg`, `div`, `mod`, `shl`, `shr` | a typed trap: `Trap.Overflow`, or `Trap.DivZero` | ALGOL, COBOL, BASIC, typed Twig |
| **wrap** | `int_add_wrap`, `int_sub_wrap`, `int_mul_wrap`, `int_neg_wrap`, `int_shl_wrap` | two's-complement wrap at the hinted width | Lua, Nib, Oct, Tetrad, Brainfuck |
| **promote** | `i64_add_overflows`, `i64_sub_overflows`, `i64_mul_overflows`, `i64_neg_overflows` | returns `bool`; the language picks the next step | Smalltalk, Python, Ruby, Lisp |

Rules:

- **Trap.** This is the owner's decision (#22579). It replaces LANG83's wrap rule for plain ops. A
  plain op traps when the exact result leaves the range of its type hint; an untyped op means `i64`
  (portable IIR has no `any`, §6.5).
- **Wrap.** The width comes from the type hint, which MUST be a concrete integer type. `any` and
  `dyn` are not allowed. `int_` is not a dispatch prefix, so the family is five registry rows with
  one verifier rule, not one row per width.
- **Promote.** The width is in the name because the result type is `bool`. Each check is pure and
  never traps.
- The `i64_add_ovf`, `i64_sub_ovf`, `i64_mul_ovf` and `i64_neg_ovf` ops become **deprecated
  aliases** of the plain ops at `i64`.

A promoting `+`, as a prelude writes it:

```text
    over = i64_add_overflows a, b        ; bool
    jmp_if_true over, L_big
    r    = int_add_wrap a, b   [i64]     ; known not to wrap here
    ...make a Dyn integer from r with the portable dyn_* constructor, return...
L_big:
    ...bigint_add on a and b (G8), return...
```

So plain `add` still traps, and Smalltalk never emits plain `add` on an integer that may promote.

`vm-core` has a VM-wide `u8_wrap` flag (`vm-core/src/core.rs:94`). It MUST go. Tetrad emits
`int_add_wrap` with a `u8` hint instead.

LANG107 §3.5 and LANG83 amendments A1 and A2 are the normative text. A1 covers narrow widths,
division by zero, `MIN / -1` and shift amounts. A2 (#22861) defines the narrow-range invariant and
amends A1: `shr` and `mod` can also trap `Trap.Overflow` under a narrow hint. This spec adds no rule
there.

## 10. Planned extensions

Every row is **planned** and **experimental**. None has fixed op shapes. Names in the Direction
column show the idea only. Each extension needs its own spec (§11).

Columns: VM = `vm-core` and JIT; N = native and LLVM; W = Wasm; J/C = JVM and CLR; B = BEAM.
Cost is S, M, L or `ref` (refuse). Priority 1 is first.

| # | Feature | Today | Direction | VM | N | W | J/C | B | Pri |
|---|---|---|---|---|---|---|---|---|---|
| G1 | Closures, upvalues | ops exist; `vm-core` lacks them; native uses a cons-chain pass; capture by value only | keep `alloc_closure` and `call_closure`; add mutable cells | M | S | S | S | S | 1 |
| G2 | Exceptions, unwinding, non-local return | ops defined, run nowhere | redesign: protected regions, raise, unwind to a marked frame; traps catchable by kind | M | L | M | S | S | 1 |
| G3 | Coroutines, generators | none | one-shot coroutines | M | L | L (CPS pass) | L (CPS pass) | S | 2 |
| G4 | Continuations, `thisContext` | none | one-shot via G3; multi-shot refused | L | L | ref | ref | ref | 4 |
| G5 | Dynamic dispatch, object model | none | objects with classes and message send with a miss hook; shapes and inline caches are column internals | M | M | M | S | S | 1 |
| G6 | Varargs, multiple returns | none | multiple return into a tuple; varargs as a trailing array | S | S | S | M | S | 2 |
| G7 | Proper tail calls | none | tail-call terminators; a column that cannot guarantee them uses a trampoline pass or refuses | S | M | S | M | S | 2 |
| G8 | Bignums, promotion | `bignum-core` exists, not wired | `bigint_*` builtins behind the promote checks of §9 | S | M | M | S | S | 1 |
| G9 | Unicode strings | `str` is bytes with no encoding (LANG83) | keep bytes; a `text` library for code points, UTF-16 views, case mapping | S | S | S | S | S | 3 |
| G10 | Laziness | none | closures plus cells; no new op | – | – | – | – | – | 4 |
| G11 | Threads, actors | the ops are defined, run nowhere | wire `task_*` and `chan_*` to a scheduler behind the platform interface, after G3 | L | L | L | M | S | 3 |
| G12 | Modules, linking | static merge in `iir-linker` (LANG33) | late binding through a module-load host service | M | M | M | M | S | 2 |
| G13 | Reflection, eval | none | `eval` is a front end offered as a host service, plus G12; reflection over G5 | M | L | ref | ref | ref | 3 |
| G14 | Identity swap, heap snapshot | none | our own heap only | M | M | ref | ref | ref | 4 |
| G15 | Dynamic float, string, array, object | no dynamic form (LANG85 §2.5) | abstract `Dyn` gains those kinds | S | M | S | S | S | 1 |

Each host service in G11, G12 and G13 is an injected interface (O8). No library constructs a native
one. An `eval` service compiles source without the calling program learning which engine runs the
result.

## 11. Growth rules

### 11.1 Versioning

- The registry has a `REGISTRY_VERSION`. Each `OpSpec` has a `since`.
- A serialised module records its registry version and its required features.
- A consumer MUST refuse a newer module with a typed error.
- The type-string grammar is versioned with the registry.

### 11.2 One table

Every op lives in `STANDARD_OPS`. That includes the control-flow, call, memory and heap ops that
LANG107 §2.4 lists. The verifier, the builder and the oracle's coverage test read this one table.
There is no second list of ops.

### 11.3 Feature tags

Each `OpSpec` gains a `feature` (§4.1), `since` and `lifecycle` (LANG107 §2.4). The verifier checks that a module uses only the features it
declares. Verifier shape rules are derived from the row. A row also says whether the op can trap or
has an effect, so passes obey OP12 from the same table, and whether it is lowered-only (§6.5).

### 11.4 Lifecycle

| Stage | Meaning |
|---|---|
| `experimental` | accepted only with an opt-in in `VerifyOptions`; shapes may change; not yet part of the stable set |
| `stable` | covered by the oracle, conformance programs and every column table |
| `deprecated` | still accepted; the builder stops offering it; removed by a later spec |

`throw`, `catch`, `landingpad` and the concurrency ops are reserved and unstable. G2 and G11 will
redesign them.

### 11.5 Lockstep

A PR that adds a stable op MUST also add:

1. its registry row, with `feature` and `since`;
2. its rule in the oracle, unless lowered-only;
3. conformance programs;
4. a `Lowered` or `Refused` entry in every column table.

A test fails if a stable, portable registry op has no oracle rule. Lowered-only ops (§6.5) are
exempt: the oracle never sees them (LANG107 §2.4). So are `rich` rows, whose meaning is their core
prelude function. LANG83 amendment A2 (#22861) closed the data-op gaps that LANG107 §3.9 listed.
An experimental op has at least its row and a refusal in every column that does not lower it.

While the LANG107 pause holds, no new feature lands, except what an owner decision requires or
exempts: the wrap and promote families of §9, and the Tetrad front end (#22854). Spec work MAY
proceed.

## 12. The language ladder

### 12.1 Where front ends stand

| Front end | What it is today | Model |
|---|---|---|
| Twig | the only full dynamic language: closures, pairs, symbols, records | dynamic |
| McCarthy Lisp, Macsyma, Maxima, Reduce, Axiom, Maple, Wolfram, Derive | Lisp style: `cons`, symbols, `ref<LispyPair>` | dynamic |
| Python, Ruby, Perl, JavaScript | **numeric slices only**: `print` of `i64` and `f64` arithmetic (`ruby-iir-compiler/src/lib.rs:1-40`) | static scalars |
| ALGOL 60, COBOL, Dartmouth BASIC, FLOW-MATIC | typed scalars, arrays, strings | static |
| Nib, Oct, Brainfuck | fixed-width integers, byte memory | static |
| Tetrad | not on Rust IIR; its own bytecode (TET03) on the Python `vm-core` | static `u8` |

Our only dynamic languages on IIR are Lisps. No object model, exception or coroutine has ever run
on it.

### 12.2 The ladder

Each rung proves a capability and gates the next.

| Rung | Languages | Proves |
|---|---|---|
| 0 | Brainfuck, Tetrad, Nib, Oct | narrow integers, wrap ops, byte memory, the builder, tiny targets |
| 1 | ALGOL 60, BASIC, COBOL | typed scalars, arrays, strings, trap on overflow |
| 2 | Twig, McCarthy Lisp | `Dyn`, closures, symbols, GC |
| 3 | Scheme | tail calls, multiple values, one-shot continuations |
| 4 | Lua | object model, exceptions, coroutines, late-bound modules |
| 5 | Smalltalk | sends everywhere, bignum promotion, non-local return, reflection |
| 6 | JavaScript, Python, Ruby | Unicode, large libraries, real conformance suites |
| 7 | Prolog, APL | control and data models unlike the rest |

| Language | Blocking gaps | Notes |
|---|---|---|
| Tetrad | none in the IIR core; needs wrap ops and the tiny-target column | first new builder client |
| Lua 5.4 | G1 cells, G2, G5, G6, G15, then G3, G12 | the reference implementation and `lua-bridge` allow differential tests |
| JavaScript | G1, G2, G5, G9, G15, then G3 | a test262 runner spec exists (V8C09) |
| Python, Ruby | G1, G2, G5, G8, G15 | Ruby blocks need non-local return |
| Smalltalk-80 | G2, G5, G8; G4 and G14 for the full image | §12.3 |
| Scheme | G7, G6, G4 one-shot | a natural extension of Twig |
| Prolog | G1, G7 | unification and the trail are prelude code; backtracking compiles to closures |
| APL | G15 arrays | rank-polymorphic arrays are heap data plus a prelude |

**Historical languages come back in this order:** Smalltalk-80 (the purest test of G5 and G2),
Scheme (the cheapest step from Twig; proves tail calls and continuations), Prolog (the only test of
non-deterministic control), then Forth (a quick check that a stack language maps to registers), APL
and SNOBOL4. Existing Prolog and APL work in the repository runs outside IIR.

In the three tables below:

| Word | Meaning |
|---|---|
| plan | the column will lower it (cost from §10) |
| lowered | `Lowered` in the column table |
| **refuse** | a typed refusal, by design |

These are targets, not claims. Today most rows are refused everywhere.

### 12.3 Worked example: Smalltalk

Smalltalk is the design test for "one IIR".

| Smalltalk feature | How it maps |
|---|---|
| message send, `doesNotUnderstand:` | an object send; on a miss it calls the class hook in the Smalltalk prelude (G5) |
| SmallInteger to LargeInteger | explicit IIR: `i64_add_overflows`, then `int_add_wrap` or bignum add (§9, G8) |
| blocks with non-local return | unwind to a marked home frame; a dead home frame calls the prelude's `cannotReturn:` (G2) |
| metaclasses, reflection | classes are ordinary objects; method tables are data the prelude owns |
| `become:` | needs an object table or a heap walk; feature `identity_swap` (G14) |
| `thisContext`, resumable exceptions | frames as first-class objects; the hardest item. One-shot continuations cover resumption (G4). Editing `thisContext` is refused at first. |
| image snapshot | serialise heap and globals; our own heap only (G14) |

| Requirement | VM, JIT | Native, LLVM | Wasm | JVM, CLR | BEAM |
|---|---|---|---|---|---|
| send and object model (G5) | plan (M) | plan (M) | plan (M) | plan (S) | plan (S) |
| non-local return (G2) | plan (M) | plan (L) | plan (M) | plan (S) | plan (S) |
| integer promotion (G8) | plan (S) | plan (M) | plan (M) | plan (S) | plan (S) |
| dynamic floats, strings, arrays (G15) | plan (S) | plan (M) | plan (S) | plan (S) | plan (S) |
| one-shot continuations (G4) | plan (L) | plan (L) | **refuse** | **refuse** | **refuse** |
| editing `thisContext` | **refuse** (at first) | **refuse** (at first) | **refuse** | **refuse** | **refuse** |
| `become:` (G14) | plan (M) | plan (M) | **refuse** | **refuse** | **refuse** |
| image snapshot (G14) | plan (M) | plan (M) | **refuse** | **refuse** | **refuse** |

Outcome: a full Smalltalk-80 image runs only on our own columns. Host columns get a documented
subset. A program that calls `become:` and targets the JVM gets a typed refusal that names
`become:`.

Smalltalk does not force a second runtime. It forces three things we lack: an object model,
unwinding, and an honest refusal list.

### 12.4 Worked example: Lua

| Lua feature | How it maps |
|---|---|
| integers wrap by definition | `int_add_wrap` and its family with an `i64` hint (§9) |
| integer and float subtypes | `Dyn` integer and float kinds (G15); the prelude picks |
| tables and metatables | object ops plus prelude fallbacks (G5) |
| closures over mutable locals | closures and cells (G1) |
| `error` and `pcall` | unwinding (G2) |
| multiple returns, varargs | tuple return and a trailing array (G6) |
| coroutines | one-shot coroutines (G3) |
| byte strings | `Str` is already bytes |
| `require`, `load` | late-bound modules (G12) and, for source text, the `eval` service (G13) |

| Requirement | VM, JIT | Native, LLVM | Wasm | JVM, CLR | BEAM |
|---|---|---|---|---|---|
| wrap ops (§9) | plan | plan | plan | plan | plan |
| closures and cells (G1) | plan (M) | plan (S) | plan (S) | plan (S) | plan (S) |
| tables, metatables (G5) | plan (M) | plan (M) | plan (M) | plan (S) | plan (S) |
| `error`, `pcall` (G2) | plan (M) | plan (L) | plan (M) | plan (S) | plan (S) |
| multiple returns (G6) | plan (S) | plan (S) | plan (S) | plan (M) | plan (S) |
| coroutines (G3) | plan (M) | plan (L) | plan (L, CPS) | plan (L, CPS) | plan (S) |
| `require` of a module (G12) | plan (M) | plan (M) | plan (M) | plan (M) | plan (S) |
| `load` of source text (G13) | plan (M) | plan (L) | **refuse** | **refuse** | **refuse** |

The memo behind this spec did not study weak tables, `__gc` finalizers or the debug library.
Finalizers do not run today (LANG107 §7.2), and their order is unspecified (§8.2). The Lua spec
MUST state each one as lowered or refused.

### 12.5 Worked example: a tiny 4004-class target

Tetrad stays as a live language (#22854). Its pipeline is:

```mermaid
flowchart LR
  T["Tetrad source"] --> I["portable IIR"] --> V["verify"] --> BC["iir-to-tiny-bytecode"]
  BC --> INT["interpreter ROM<br/>4 KB ROM, 128 B RAM"]
  INT --> S["Intel 4004 simulators / Ingot-4"]
```

This column is the same kind of thing as JVM or BEAM: a host interpreter that we target.

- The bytecode is **language-neutral**. It is a compact encoding of the narrow-width `Core` subset.
  Nib, Oct and Brainfuck programs inside the subset run on the same interpreter. TET03 MAY be the
  starting point for the encoding.
- It is **distinct from the native 4004 column** (`lang_aot::compile_file_to_intel4004_bin`,
  `lang-aot/src/lib.rs:2849`). The ledger shows both side by side, so each checks the other.
- #22854 calls this back end `iir-to-tetrad-bytecode`. This spec renames it.

| The module needs | Tiny column answer |
|---|---|
| `Core` ops on `u4`, `u8` | lowered |
| `u16` | undecided; lowered or **refuse** by the column's own spec |
| `u32`, `u64`, `i8` to `i64` | **refuse** (type table) |
| `f32`, `f64`, `str` | **refuse** (type table) |
| plain `add` with a `u8` hint | lowered; it traps past 255 (LANG107 §3.5) |
| `int_add_wrap` with a `u8` hint | lowered |
| heap records, arrays of `Dyn` | **refuse** |
| `Dyn`, `Closures`, `Objects`, `Unwind`, `Coroutines`, `BigInt`, `Concurrency` | **refuse** (from the manifest) |
| `in()` and `out()` | lowered, as the portable ops `io_in` and `io_out` (LANG83 amendment A2) |
| call depth beyond the limit (#22854 proposes 4 frames) | **refuse** (limit table), or a typed run-time `CallDepthExceeded` outcome when only run time can tell |
| code or data beyond the ROM or RAM budget | **refuse** (limit table) |

Ledger rules:

- Every value fits in 8 bits, so observation is exact. `pass-8bit` is not needed.
- A program outside the subset is `refused-ok`, checked against the tables.
- The interpreter ROM is itself code under test.

## 13. Migration

### 13.1 The front-end ratchet

The ratchets of §6.6 record today's debt and only shrink. They run locally and in the main-only job,
and block no PR (CK01 to CK03).

1. Add the dependency and lexical checks with today's baseline.
2. Ship `iir-builder`, and count `IIRInstr::new` and formatted register names per crate.
3. Port two templates: Brainfuck (one construction site) and McCarthy Lisp.
4. Port the single-`emit` front ends mechanically (COBOL, BASIC, Oct, Perl), then Nib, ALGOL and
   Twig, then the rest.
5. When the counts reach zero, make `IIRInstr::new` available only to `interpreter-ir`, the builder
   and passes.

Each port obeys §5.4.

Today's dependency debt, from the manifests of the 21 `*-iir-compiler` crates: 7 have a normal
dependency on `vm-core` (2 of them also on `jit-core`). Counting dev-dependencies, 11 reach
`vm-core` or `jit-core`. None depends on `lang-aot`. All 21 depend on `interpreter-ir` directly.

### 13.2 `twig-vm`

`twig-vm` is a second interpreter with its own semantics.

1. It joins the conformance ledger as a column, with no semantic change.
2. It implements `IirEngine` while it lives (HL02).
3. It is retired once `vm-core` has closures and abstract `Dyn`.

### 13.3 `LangBinding`

`LangBinding` becomes a detail of the native path, or is removed. It is not the contract between a
language and a column. Preludes are.

### 13.4 What must not be locked in

| Trap | Rule |
|---|---|
| register names as module identity | digests are over the canonical form (§5.4) |
| a fixed list of columns | columns are data with tables (§4.2) |
| `Dyn` as a tagged word | `Dyn` is abstract (§3.2) |
| a second list of ops | everything is in `STANDARD_OPS` (§11.2) |
| free-text refusal reasons | typed `RefusalReason` (§4.3) |
| one engine's behaviour as the definition | the closed contract and the swap drill (§8) |

LANG107 already carries what these rules rely on: an abstract `Dyn` in the oracle, the trap rule and
three integer families, all ops in the registry, two verifier stages, `dyn` in the type grammar,
closures in the oracle, and the `perturbation-divergent` ledger class.

## 14. Decisions

The design memo asked seven questions. Each default below is adopted on #22831.

| # | Question | Decision |
|---|---|---|
| 1 | Keep `twig-vm`, or fold it into `vm-core`? | A ledger column now; retire once `vm-core` has closures and abstract `Dyn`. *(default; owner may override)* |
| 2 | May some languages be fully supported only on our own columns? | Yes. A typed refusal with a documented subset beats emulating our heap inside every host. *(default; owner may override)* |
| 3 | Should language meaning live in IIR preludes? | Yes, with `LangBinding` demoted to a native-path detail. *(default; owner may override)* |
| 4 | Are abstract dynamic integers full `i64`? | Yes. Tagged columns refuse, or later box, values beyond 61 bits. *(default; owner may override)* |
| 5 | May spec-only work on objects, unwinding and Smalltalk proceed during the pause? | Yes for specs. No code until the pause lifts. *(default; owner may override)* |
| 6 | First real language after the pause: Lua or Smalltalk? | Lua first. Smalltalk second, on the same object model. *(default; owner may override)* |
| 7 | Should the 4004 bytecode be language-neutral? | Yes (§12.5). *(default; owner may override)* |

The isolation rules (§5, §6), the optimizer rules (§7) and the swappability rules (§8) are owner
requirements, not defaults.

## 15. Delivery

**Unblocked** means it can start now. **Blocked** names what it waits for: an issue under #22579,
another slice, a LANG107 open question, or the pause lift. Slices 24 to 32 carry the isolation,
swappability and optimizer rules; their order follows their blockers, not their numbers.

| # | Slice | Scope | Status |
|---|---|---|---|
| 1 | LANG108 spec | this document | unblocked |
| 2 | LANG107 amendments | the items listed in §13.4; typestate `VerifiedModule<S>`, pass signature, a stderr output, `IirEngine::run(&VerifiedModule<Core>)` with separate host interfaces (§17), engine-neutral codes (HL05a) | unblocked (in the LANG107 draft) |
| 3 | Registry absorbs the allow-list ops; adds `feature`, `since`, `lifecycle`, version | data only; lands with #22812 | unblocked |
| 4 | Wrap and promote ops | registry, all columns, oracle | blocked: #22814 |
| 4a | P0 overflow trap #22826, with the fold and dead-code fix #22868 in the same PR | `vm-core` checked `add`/`sub`/`mul`/`neg`, `jit-core` fold and DCE; regression tests against `op_conformance` expectations; does not wait for the oracle | blocked: #22867 (LANG107 merge) |
| 5 | `iir-builder` crate | generated methods, opaque registers, `Type` enum | blocked: #22812 |
| 6 | Front-end construction ratchet | `IIRInstr::new` and register-name counts; in `iir-ratchets.sh` and the main-only job (#22957) | blocked: slice 5 |
| 7 | Port Brainfuck and McCarthy Lisp | canonical form unchanged (§5.4) | blocked: slice 5; `interpreter-ir::canon`; #22815 |
| 8 | Module manifest; typed refusals; type and limit tables | serialised header | blocked: #22812 |
| 9 | Tetrad IIR front end | replaces `tetrad.move`; a new front end during the pause, under the owner exemption on #22854 | blocked: slices 4, 5 |
| 10 | Tiny-target bytecode back end and ledger column (#22854) | neutral encoding; 4004 interpreter | blocked: slices 8, 9; #22815 |
| 11a | Abstract `Dyn` in the oracle | validation work; today's kinds | blocked: #22814 |
| 11b | Float and string `Dyn` kinds | G15; closes their part of LANG85 §2.5 | blocked: slice 11a; pause lift |
| 12 | Closures and cells in `vm-core` and the oracle | G1 | blocked: #22814 |
| 13 | `twig-vm` as a ledger column | no semantic change | blocked: #22815 |
| 14 | Object-model spec, then ops (experimental) | G5 | spec unblocked; code blocked: pause lift |
| 15 | Unwinding spec, then ops (experimental) | G2 | spec unblocked; code blocked: pause lift |
| 16 | Tail calls and multiple returns | G7, G6 | blocked: pause lift |
| 17 | Bignum builtins on `bignum-core` | G8 | blocked: slice 4 |
| 18 | Remaining front-end ports | one issue per front end | blocked: slice 7 |
| 19 | Lua on IIR (#22516) | rung 4 | blocked: slices 5, 11a, 11b, 12, 14, 15, 16, 21, 23 |
| 20 | Smalltalk-80 spec and front end | rung 5 | spec unblocked; code blocked: slices 11a, 11b, 12, 14, 15, 17 |
| 21 | Coroutines | G3 | blocked: slice 15 |
| 22 | Scheme on Twig's lane | rung 3 | blocked: slices 16, 21 |
| 23 | Late-bound modules and `eval` service | G12, G13 | blocked: pause lift |
| 24 | Front-end isolation checks (#22858) | FI15 to FI19 with today's baseline, in `iir-ratchets.sh` and the main-only job (#22957); reverse leaks under #22864 | unblocked |
| 25a | `IirEngine` contract types (#22859 HL-1) | the trait and its types in `interpreter-ir`; blocks #22814, #22815 | blocked: #22812, #22813 |
| 25b | Drivers moved onto `IirEngine` (#22859 HL-1) | `run_*` leaves front ends | blocked: slice 25a; #22813 |
| 26 | Perturbation mode in the harness (#22859 HL-3) | HL06 to HL09; `iir-perturbation.sh` and the main-only job (#22957) | blocked: slice 25b; #22815 |
| 27 | Swap drill (#22859 HL-4) | HL10, HL11, HL16; `iir-swap-drill.sh` and the main-only job (#22957) | blocked: slice 25b; #22814; #22815 |
| 28 | Public-API ratchet (#22859 HL-5) | HL12 to HL14 with today's baseline, in `iir-ratchets.sh` and the main-only job (#22957) | unblocked |
| 29 | `IirPass` interface and pass manager (#22866 OP-1) | OP01 to OP06, OP14 to OP17; lands with #22815 (LANG107 §11) | blocked: #22812, #22813 |
| 30 | `jit-core` optimizer under the interface (#22866 OP-2) | §7.5; the fold and dead-code fix (OP12, OP13) is bug #22868 and lands earlier, in slice 4a with #22826 | blocked: slice 29 |
| 31 | Translation-validation tests (#22866 OP-3) | OP09, OP10; `iir-translation-validation.sh` and the main-only job (#22957) | blocked: slice 29; #22814; #22815 |
| 32 | Miscompiling-pass negative control (#22866 OP-4) | OP11, in the same script and job as slice 31 | blocked: slice 31 |
| PE-0 | JIT capability inventory (#22890) | what `jit-core` compiles, its back ends, ops and fallbacks; which corpus programs get native code (#21482); what diagnostics report today against PE08 | unblocked |
| PE-1 | Performance evidence rules (#22890) | §16; lands with slice 1 | unblocked |
| PE-2 | `iir-engine-microbenchmark` crate (#22890) | a composition root: §16.2 to §16.5 over today's entry points, then `IirEngine` | unblocked; the `IirEngine` migration is blocked: slice 25a; the optimizer pair: slice 29; the Tetrad workload: slice 9 |
| PE-3 | Evidence collection and showcase page (#22890) | §16.6; `iir-perf.sh` and the main-only job (#22957) | blocked: PE-2 |
| PE-4 | Regression watch, advisory (#22890) | §16.7; in the main-only job (#22957) | blocked: PE-3 |

The pause (LANG107 §9) also covers slices that add a feature, even where the table names only an
issue. Slice 4 is exempt because an owner decision requires it, and slice 9 by the owner exemption on
#22854.

## 16. Performance evidence

Adding a JIT should help, and the repository should be able to show it (#22890). The showing MUST
NOT turn speed into something a program or a test can rely on.

The measurement method already exists. This section cites it and adds only what engine pairs need:

- [VER07](VER07-microbenchmarks.md): wall-clock time is advisory, and shared CI runners never gate
  on it (§1);
- [VER07b](VER07b-polyglot-microbenchmark-comparisons.md): paired baseline and candidate
  collection, the ratio interval and the verdicts `faster`, `slower`, `equivalent` and
  `inconclusive`;
- [VER07c](VER07c-rank-statistics.md): the sample median and exact median interval;
- [VER07x](VER07x-guest-microbenchmark-integration.md): the strict guest envelope and overhead
  probes;
- the `microbenchmark`, `twig-guest-microbenchmark` and `sir-bench` crates under
  `code/packages/rust/`.

The rule IDs PE01 to PE30 here are not the slice labels PE-0 to PE-4 of #22890.

### 16.1 Outside the contract

| ID | Rule |
|---|---|
| PE01 | Performance is outside the observable contract (§8.2, HL05). No program, driver or front end may rely on any result in this section. |
| PE02 | Each engine is measured by a composition root that names it (HL03). Engine evidence is read only through the diagnostics interface (HL05b). Nothing is added to `IirEngine` for benchmarking. |
| PE03 | Benchmarks are not part of the swap drill (§8.4) and add nothing to the ledger's pass or fail. |
| PE04 | No elapsed time, ratio, verdict or break-even point is a correctness threshold or a merge gate (VER07 §1). No test asserts on measured time. Tests of collection and report logic inject a fake clock and fake diagnostics. |

### 16.2 Pairs

Every comparison is a VER07b paired experiment: the same verified module, arguments and `Limits` on
both sides, with VER07b's collection and analysis rules unchanged. Both sides are timed at the same
boundary, and the report describes it. Engines use production default options, with no
perturbation (§8.3), and the options are recorded.

One **iteration** is one complete run of a workload's entry. Program state is fresh each run
(§8.1). Compiled code is engine-private and MAY be kept by one engine instance.

| ID | Pair | Baseline | Candidate | Timed |
|---|---|---|---|---|
| PE05 | JIT, steady state | interpreter | JIT | execution only; compile and warm-up happen before the timer |
| PE06 | JIT, cold | interpreter | JIT | N iterations on a fresh engine instance, warm-up and compile included |
| PE07 | optimizer | pipeline off | pipeline on (§7) | execution on one fixed engine; pipeline time is reported separately |
| PE08 | AOT or native | interpreter | compiled artifact | run; emit and compile times are reported separately, as in `sir-bench` |

As in `sir-bench`, a missing toolchain or a typed refusal is a reported skip, never a zero.

### 16.3 Proof that the JIT ran

A JIT that silently falls back measures the interpreter twice (#21482). So a speedup needs evidence.

| ID | Rule |
|---|---|
| PE09 | For every JIT sample, the composition root records the diagnostics below for each IIR function the sample entered. Counts cover the timed region only, as differences of cumulative counters. |
| PE10 | A steady-state sample is proven when every entered function had compiled code at the start of the region, `compiled_entries > 0`, `interpreted_entries = 0`, `deopts = 0` and `invalidated = false`. |
| PE11 | A cold sample is proven when every entered function has `compiled_entries > 0`, `deopts = 0`, `invalidated = false` and no interpreted entry after it was compiled. Interpreted entries before compilation are part of the cost. |
| PE12 | If any JIT sample of a pair is not proven, the pair's verdict is `not-jitted`. It is never published as a speedup, whatever the ratio says. |
| PE13 | An engine that returns no diagnostics (HL05b permits this) gives `not-jitted`. Missing evidence is never proof. |

**Per tier.** The native JIT tier (LANG109) gives an engine three tiers: interpreter (T0), bytecode
(T1) and native (T2). Then "compiled" is not enough, and proof is read for each tier. The pairs of
LANG109 §12 (T1 against T0, T2 against T1, T2 against T0) are each a PE05 or PE06 pair.

| ID | Rule |
|---|---|
| PE29 | A steady-state sample is proven for T1 when every entered function has `bytecode_entries > 0` and no interpreted and no native entry. It is proven for T2 when every entered function has `native_entries > 0` and no interpreted and no bytecode entry. The other conditions of PE10 still apply. A cold sample MAY have lower-tier entries from before compilation (PE11). |
| PE30 | An unproven T1 side gives the pair the verdict `not-bytecode`; an unproven T2 side gives `not-native`. The verdict is reported with the refusal reasons and is never published as a speedup. Both count as `not-jitted` wherever this section names it (PE12, PE22, PE26). |

The minimum fields are these. They are engine-private diagnostics, versioned on their own (§8.2),
and no program can read them.

| Field | Per | Meaning |
|---|---|---|
| `function` | function | the IIR function name |
| `compiled_at_start` | function | compiled code existed when the region began |
| `compiled_entries` | function | calls that ran as compiled code |
| `interpreted_entries` | function | calls that ran in the interpreter |
| `interpreted_after_compile` | function | interpreted calls made once compiled code existed |
| `deopts` | function | fallbacks from compiled code to the interpreter |
| `invalidated` | function | the compiled code was discarded |
| `compile_time_ns` | function | time spent compiling it |

A tiered engine (LANG109 §12) also reports these. A run whose native tier was off is `not-native`,
with `run_refusal` as the reason.

| Field | Per | Meaning |
|---|---|---|
| `tier` | function | the highest tier that holds the function |
| `bytecode_entries` | function | calls that ran as bytecode |
| `native_entries` | function | calls that ran as native code |
| `compile_time_ns` | function and tier | time spent compiling; for T2, generation, seal and install |
| `code_bytes` | function | size of the native code |
| `refusal` | function | why a higher tier refused the function |
| `run_refusal` | run | why the native tier was off for the run |

`jit-core` already has `is_compiled`, `take_deopt_events` and `cache_stats` (`exec_count`,
`deopt_count`, `compilation_time_ns`) (`jit-core/src/core.rs:310-345`). That list has no
interpreted-entry count. A function being compiled after a run is also no proof: `execute_with_jit`
promotes hot functions after the interpreted phase (`jit-core/src/core.rs:193-231`). PE-0 records
what is missing.

### 16.4 Correctness, outside the timer

| ID | Rule |
|---|---|
| PE14 | Each batch's checksum and each run's observable outcome (§8.2: output bytes, outcome kind, trap kind and code, returned values) MUST equal the oracle's. The check runs outside the timer. |
| PE15 | A wrong answer voids the sample. VER07b keeps every pair and fails the experiment when a variant fails, so the pair is reported as `void`, with no ratio. It is a correctness finding, handled as one. |
| PE16 | Until the oracle (#22814) covers a workload, the expected values committed with the corpus program are used, and the report says so. |

Negative controls prove PE12 and PE15: an engine that never compiles gives `not-jitted`, and an
engine that answers wrongly gives `void`. They are tests of the benchmark crate, and
`code/scripts/iir-perf.sh` runs them too (CK04).

### 16.5 Break-even and workloads

| ID | Rule |
|---|---|
| PE17 | For each workload, cold pairs (PE06) are run at a ladder of iteration counts N chosen before collection. |
| PE18 | The **break-even point** is the smallest measured N at which the whole ratio interval is below 1, for that N and every larger one, with each of those points proven (PE11). Otherwise it is reported as not reached up to the largest N. No value is extrapolated. |
| PE19 | Workloads are verified portable IIR in the conformance corpus, written once. They take the same front end, builder and verify path as every other program. Until the builder exists (slice 5), they take whatever path other corpus programs take. |
| PE20 | No front end, pass, lowering or engine may recognise a benchmark or shape IIR for one (FI12 to FI14, OP03 to OP05). A benchmark harness does not hand-build or edit IIR. |

The initial set is that of #22890 PE-2:

- a hot integer loop (sum 1 to N);
- recursive `fib`;
- nested loops with array or byte-tape access;
- dynamic-typed (`Dyn`) arithmetic;
- call-heavy small functions;
- string building;
- a Brainfuck interpreter running a known program;
- one Tetrad and one Twig program through their front ends.

### 16.6 Reporting

| ID | Rule |
|---|---|
| PE21 | Each pair keeps its raw VER07b report, unchanged and replayable, and a VER07x guest envelope. The main-only job stores both as artifacts. As in VER07x, overhead probes are recorded and never subtracted. |
| PE22 | JIT evidence, the oracle check and break-even points go in a versioned record bound to the report's digest. Neither the core report nor the strict envelope gains unknown fields. Where this record says `not-jitted` or `void`, it overrides the report's verdict in every summary. |
| PE23 | A summary (table and chart) is generated from the main-only job's artifacts, never edited by hand. For each workload and pair it shows the ratio interval, verdict, break-even point and whether the JIT ran. Slower and unproven results are shown with the rest. |
| PE24 | The summary is published as a page that meets [PF02](PF02-every-page-responsive-acceptance.md), and the README links it. |
| PE25 | Every result is advisory and applies to one workload in one environment. It names the machine, OS, architecture, revision, build profile and compiler. |

Collection runs locally through `code/scripts/iir-perf.sh`, and in the main-only reconciliation job
(#22957) on Linux x86_64 and macOS arm64 runners. Nothing runs it per PR or nightly. A failed job
keeps its complete log, not a filtered tail, following the contract of
[VER07z](VER07z-microbenchmark-ci-evidence.md) (which is written for one repeated test step).

### 16.7 Regression watch

| ID | Rule |
|---|---|
| PE26 | A workload's verdict class drops when it leaves `faster` (for example to `equivalent`, `inconclusive` or `not-jitted`), or becomes `slower`. Only runs of the same pair on the same runner class are compared. |
| PE27 | The main-only job compares its run with an earlier one. A drop that a fresh confirmation run repeats files a P2 issue with both reports. |
| PE28 | The watch never blocks a PR (PE04, CK03). |

## 17. Dumb engines: the engine contract and the shared lowering layer

The owner decided on 2026-12-26 that **back ends are dumb**: highly optimised for running a small,
precise IIR core, with no language feature and no builtin in them. Rich behaviour is compiled away
above them, in one shared, language-blind layer. It is not done separately in each front end, which
would make every language write the same things again and drift.

The evidence is this week's. Almost every cross-engine divergence was in a builtin or a special-case
op, not in core arithmetic or control flow:

| Finding | Issue |
|---|---|
| `call_builtin "+"` lowered as fixed-width arithmetic (300 became 44) | |
| `getchar`, `input_i64`, `input_str` and `input_more` differ on end of input, parsing, overflow, line limits and peek | #23334 |
| the CLR decoded input as UTF-8 and printed numbers by locale | #23323 |
| `BrainfuckVM` overrode the memory ops, and the JIT ignored language-registered opcodes | #22864 |
| the `py_*` builtins are known to some engines only | |

Each builtin is written again for the VM, the JIT, Wasm, JVM, CLR, BEAM, LLVM, native and the
simulators, and every copy drifts.

The registry side of this section, with the exact semantics of the host calls and of every `rich`
form, is [LANG83](LANG83-iir-standard-operation-registry.md) Amendment A3. No code has landed.
It is an owner decision, so the LANG107 §9 pause does not block it (§11.5).

### 17.1 The engine contract

| ID | Rule |
|---|---|
| DE01 | An engine or back end consumes **core ops** and **host calls**, and calls between the module's own functions. Nothing else. There is no `call_builtin` in the engine contract. |
| DE02 | A core op is a registry row of tier `core` (LANG83 A3). Each has one bit-exact meaning, including its traps. The control-flow, call, memory and record ops are core. The named exceptions are `f64_sin`, `f64_cos`, `f64_ln`, `f64_exp`, `f64_atan`, `f64_tan` and `f64_pow`: they stay `core` but are **not bit-exact** across host math libraries. No other op may join the list without an amendment. Until they move to the prelude, the swap drill leaves a program that holds one out of its bit comparison and reports it as `inexact`, never as passing; and no pass constant-folds them. |
| DE03 | The host calls are a closed, minimal set of rows of tier `host`: `host_read_byte` (`0..=255`; at end of input `-1`, or the value its operand gives, LANG83 A3), `host_write_byte`, the A2 port ops, and `host_call` for an embedding application's own functions (HF rules). A host MUST open its byte streams in binary mode. Clock and file calls come later, each by amendment and behind a capability (Spec 13; CLAUDE.md rules 16 to 19). |
| DE04 | An engine MUST NOT give a builtin, an opcode or a function name a meaning of its own: no builtin table, no registration by name, no override of a core op, no behaviour chosen by language. An embedder cannot register a builtin: the APIs for it (`register_builtin`, `builtins_mut().register`) do not exist. An embedding application reaches its own code only through `host_call` (HF rules). The one exception to the rule on names is a proven intrinsic, matched by name **and** digest (IN07). |
| DE05 | An engine MUST implement each core op and host call exactly, or refuse with a typed error before the first effect (§4.3). |
| DE06 | The language runtimes (GC, dynamic dispatch, closures, the `dyn_*` family) stay as **core ops whose implementation lives in shared runtime crates** behind narrow interfaces (§17.6, decision 5). They are never inside one engine, and no engine holds code specific to a language. |
| DE07 | IIR MAY grow richer forms, at the front-end-facing level only. A rich form is a registry row of tier `rich`, and it lands together with its lowering to the core. So the engine contract stays small. |

Two things do not change. A column MAY lower core IIR into its own column IIR, with calls into its
private runtime (§2.2); that stays invisible outside the column. A column MAY also refuse core ops
it has not implemented, as its tables say (§4.2).

**Host services are injected one by one, and only as granted.** The signature is in §8.1 and the
traits are in LANG107 §3.2.

| ID | Rule |
|---|---|
| DE11 | Input, output and ports are separate narrow interfaces: `ByteInput`, `ByteOutput` (write and `flush`; `stdout` and `stderr` are two injections of it), `Ports` and `HostFunctions`. No single `Host` object carries them (LANG107 PI05). An engine constructs none of them and has no default. `None` means not granted. |
| DE12 | The verifier derives a **capability manifest** from the `Core` module: the union, over every instruction of every function, of the capability **set** each host op declares (read input, write stdout, write stderr, port read, port write), plus one entry for each declared host function (HC03). The driver checks the manifest against its grants and refuses a missing or denied capability **before the first effect** (DE05). The engine checks it too: a needed interface that is `None` ends the run with `EngineError::Host` (`Denied`) before the first instruction. A runtime `Denied` from an interface, such as a port outside its scope, stays as defence in depth. |
| DE13 | **Flush.** A **read** is a call of `ByteInput` or `Ports::io_in`. Before a read, the engine calls `flush` on every output stream, `stdout` **and** `stderr`, that holds an unflushed write, since it cannot know that the read will not block. It does the same before `run` returns any ending: returned, trapped, out of fuel, call depth or heap limit exceeded, or a run-time refusal. A failed flush there turns the ending into `EngineError::Host` (`WriteFailed`). A `host_call` is treated as a read for flushing. On a read, port or host-call `HostError` the engine flushes, then reports that first error even if the flush fails too. After a `WriteFailed` it makes no further write or flush call. A compiled artifact obeys the same rules. |

Reading input is Spec 13's `stdin:read:*`. Writing `stdout` **or** `stderr` is `stdout:write:*`:
Spec 13's `stdout` category covers both streams. The manifest and the two injections still keep them
apart, which is finer than a `required_capabilities.json` can say. Spec 13 has no pair
for ports; that is a recorded gap, and a spec amendment there closes it before a port capability can
appear in a `required_capabilities.json`.

**Embedder host functions.** An application that embeds an engine (a Flash player, a game bridge)
has functions of its own that the program calls: read a variable of the movie, stop the timeline,
read a game global. These are host bindings, not language builtins, so no compiler can absorb them.
They have one generic op, `host_call` (LANG83 A3), and nothing else.

| ID | Rule |
|---|---|
| HC01 | `dest <- host_call f, a1, …, an` calls the embedder's function `f`. The engine does nothing but forward `f` and the argument values to an injected `HostFunctions` interface (LANG107 §3.2) and store the result. It holds no table of names and gives no name a meaning. |
| HC02 | **Declared ahead.** The module carries a list of host-function declarations: name, parameter types and result type. A name is `[A-Za-z_][A-Za-z0-9_.]*`. A type is a `HostType` (LANG107 §3.2): an integer type, `f64`, `bool`, `str` or `dyn`, spelled as the existing type hint (LANG107 §2.9); a result may also be `void`. Only values cross: a `dyn` holds an integer, float, boolean, string or nil. No reference, array, closure, symbol or pair crosses, and there is no callback into the engine. Arity is fixed: a variadic function becomes several calls. The verifier checks every `host_call` against its declaration (LANG107 V29, V30). The list is part of the serialised module (§4.1). |
| HC03 | **Capability scoped.** Each declaration adds its own entry, `host:<name>`, to the capability manifest (DE12). The driver grants names one by one and injects a `HostFunctions` that binds only the granted ones (CLAUDE.md rules 16 to 19). Before the first effect, the driver and the engine refuse a missing interface or a denied grant (`Denied`), a declared name with no binding (`Unbound`) and a binding whose signature differs (`SignatureMismatch`). This holds for every declaration, called or not. Spec 13 has no category for an embedder's functions: that is a recorded gap, closed by a spec amendment before such an entry appears in a `required_capabilities.json`. |
| HC04 | **Typed errors.** A wrong argument at run time traps as a checked value does: `Trap.Type` for the wrong kind, `Trap.Overflow` for a value outside the parameter's type. A function that fails returns `HostError` (`CallFailed` or `Denied`); a result that does not match the declaration is `BadResult`, and so is a value returned for a `void` signature, or none for a non-`void` one. Each ends the run with `EngineError::Host`; none is a trap, and a program cannot catch it. |
| HC05 | **Swap-unobservable.** The engine adds no semantics. It calls exactly once for each executed `host_call`, in program order, and no pass removes, repeats, reorders, speculates or constant-folds one. It flushes output before the call, as before a read (DE13). So the same binding, giving the same answers, gives the same result on every engine. The oracle and the conformance harness use a scripted fake. |
| HC06 | **Who implements it.** `vm-core`, `jit-core` and the oracle do. A compiled column does only if its embedding model has a host callback, through an import or ABI symbol that its ABI document defines; until then it refuses the module, typed, before the first effect (DE05, §4.3). Before an AOT column may lower `host_call`, its ABI document MUST hold the symbol naming, the `str` and `dyn` marshalling, the error channel and a start-up binding check. Until then the column refuses. The `HostFunctions` feature tag carries this, and it is a published limit for HL16. |
| HC07 | **Never for language builtins.** Language-neutral behaviour belongs in the core prelude, and a language's behaviour in its front end or language prelude. `host_call` is only for what the embedding application itself owns. The core prelude holds none. A front end emits it only for the declared interface of an embedding. The verifier refuses a name in the `__prelude_` namespace and a name that is a registry op or builtin (V29). HC08 says which names may be bound at all. |
| HC08 | A host function reads or writes state the embedding application owns and IIR cannot reach. One whose result depends only on its arguments is language behaviour and is forbidden. V29 also refuses every name in `REMOVED_BUILTINS`, the frozen list written at the cutover. Each embedder commits a table of its host functions, naming the state each touches; a test in that crate fails on an unlisted binding. |
| HC09 | **Linking.** When `iir-linker` joins modules, it merges their host-function lists by name. Two declarations of one name merge only if their parameter and result types are identical; any difference is a typed link error that names the function and both modules. The merged list is the result module's declaration list, so HC02 and HC03 apply to it unchanged. |

### 17.2 Three stages

The contract is enforced by a third `VerifiedModule` stage, **`Core`** (the stage is not the
`Core` feature tag of §4.1).

```mermaid
flowchart TB
  FE["front end + language prelude"] --> P["verify: Portable<br/>core, host and rich forms"]
  P --> O["portable passes (§7)"]
  O --> CL["shared core lowering<br/>+ core prelude"]
  CL --> C["verify: Core<br/>core ops and host calls"]
  C --> CP["core passes (inlining)"]
  CP --> C2["verify: Core again"]
  C2 --> E["engines: oracle, vm-core, jit-core"]
  C2 --> LW["column lowering"]
  LW --> L["verify: Lowered(column)"]
  L --> B["native / LLVM / Wasm /<br/>JVM / CLR / BEAM / simulators"]
```

| ID | Rule |
|---|---|
| DE08 | `VerifiedModule<Core>` (LANG107 §2.11 typestate) is the `Portable` rules, except that shipped prelude code may use reserved names, plus: no row of tier `rich`; **no `call_builtin`** (if PR 2 is split, from the last split, §17.5); no extension op; and every function named `__prelude_*` is byte for byte the shipped definition in canonical form (§5.4), and every global so named is one the shipped prelude declares. |
| DE09 | Every engine and every column lowering takes `&VerifiedModule<Core>`. That includes the oracle: it runs the same prelude as everyone else, so no rich form has a second definition. |
| DE10 | A `Lowered(column)` module MUST NOT hold a `rich` row. A column lowering cannot bring one back. |

**The `__prelude_` namespace is reserved for functions and globals.** At `Portable`, a module that
defines, imports, exports, calls, loads or stores a `__prelude_` name is rejected, so user code
cannot read or `global_store` prelude state. The lowering layer is what adds those names. Its output
is checked so that no function other than a `__prelude_` one touches a `__prelude_` global
(`verify_core`). Only a core pass that inlines prelude code may move such an access into a user
function.

**Inlined access versus forged access.** User code cannot forge one: it is rejected at `Portable`,
and `verify_core` rejects it on the lowering layer's output. The one other way to a `Core` module is
`verify_core_pass(input, output)`, and it judges `output` against its verified `input`, so it needs
no tag in the IIR that a module could claim for itself. A non-`__prelude_` function `f` of `output`
may hold a `global_load` or `global_store` of prelude global `g` only if `f` is in `input` and that
same access, load or store, of `g` is in `f` or in a function `f` reaches through direct `call`s in
`input`. So a function that never reached the prelude gains no access, and a pass cannot add one in
a new function. An extra access inside a function that already reaches `g` is a miscompile, which
translation validation (OP09) is there to catch.

### 17.3 The shared lowering layer

| ID | Rule |
|---|---|
| CL01 | The layer is one pass plus one **core prelude**: portable IIR functions that define each rich form using core ops and host calls only. The pass grows `iir-builtin-lowering`, which depends only on `interpreter-ir` and already rewrites builtins and adds helper functions. The prelude definitions live beside the registry in `interpreter-ir`, so the verifier can compare them (DE08). Its column-specific passes remain column lowering. |
| CL02 | It takes `VerifiedModule<Portable>` and returns `VerifiedModule<Core>`, or a typed error that names the form it cannot lower. It rewrites every `rich` row into a `call` of its prelude function. |
| CL03 | It is **language-blind and column-blind**. It MUST NOT read `module.language`, take a column or target, or recognise a front end's names or shapes (FI12, OP03 to OP05). Where a rich form needs several definitions, it chooses by operand type only. |
| CL04 | It is deterministic. It links only the prelude functions the module reaches. The same module gives the same canonical output. |
| CL05 | The core prelude is ordinary IIR. Every engine runs the identical definition, and the prelude is versioned with the registry (§11.1). |
| CL06 | What is language-neutral goes in the core prelude, once. What is a language's rule stays in that language's prelude (§5.3) or compiler output, which reaches the core through the same forms. |
| CL07 | A trap raised inside a prelude function is the program's trap, with the same kind. Its `Location` is a diagnostic (HL05a) and SHOULD name the caller's instruction. Prelude frames and fuel count against `Limits`; where a budget runs out is already unspecified (§8.1). |

The prelude does not make a small target accept more. A prelude function that needs `i64` is refused
by a column that has only `u8`, from its type table, like any other function. A front end whose
values are already bytes emits the host calls directly, links no prelude function, and runs there:
`host_write_byte` of a `u8`, and `host_read_byte` with an end-of-input operand (LANG83 A3).

**Optimising after linking.** The portable passes of §7 run before the prelude is linked, so they
cannot inline it. A second, core-preserving optimisation stage runs after linking.

| ID | Rule |
|---|---|
| CL08 | A **core pass** takes `VerifiedModule<Core>` and returns `VerifiedModule<Core>`, verified again. It is language-blind and column-blind and obeys every OP rule (§7). It MAY inline prelude functions into their callers and drop functions that nothing references. |
| CL09 | A core pass MUST NOT change, add or rename a `__prelude_` function that remains (DE08), so a remaining function still has the digest an intrinsic matches. An inlined call no longer has an intrinsic: that costs speed, never meaning. The registry MAY mark a prelude function `out_of_line`, and a pass then keeps its calls. |

### 17.4 Intrinsics

Speed comes back through intrinsics. **An intrinsic is an optimisation that must prove itself. It is
never a second definition.** §5.3 says a pass or column lowering does not recognise or substitute a
prelude function; an intrinsic is the one exception, for the core prelude only, under these rules.

| ID | Rule |
|---|---|
| IN01 | A back end or JIT MAY replace a core prelude function with a native fast path. It MUST NOT add behaviour that no prelude function or core op defines. |
| IN02 | The IIR definition is the meaning. Where the two differ, the intrinsic is wrong. |
| IN03 | An intrinsic MUST be equivalent to the definition over every **sequence** of calls, not only single calls: the same observable output, the same ending (§8.2; trap kind and code, or host error code) and the same returned values, and after every call that returns the same **post-state**: the input position (the bytes the program has taken under the definition, and the prelude's peek global), every other global, and the heap reachable from globals, arguments and results, up to object identity. An engine's read-ahead from the underlying stream is unspecified and is not the input position. So an intrinsic reads through the same injected `ByteInput` and buffer as the IIR, and keeps prelude state in the same globals, so a following IIR call sees exactly what it would have. |
| IN04 | It is proven by **differential tests** against the IIR definition: an equivalence corpus of boundary cases (for numbers: `0`, `-1`, `MIN`, `MAX`; for input: end of input, a line with no newline, an overlong line, all 256 byte values; for hosts: injected read and write faults) plus fuzzed **call sequences**, with `input_more` interleaved among the other input forms and the intrinsic switched on for some calls and off for others within one run. Output, ending and post-state are compared. Both sides run on the same engine, and both against the oracle. |
| IN05 | An **unproven intrinsic is refused**. Each one is declared with the digest of what it was proven against: the canonical form of the function, of the **transitive closure of the prelude functions it calls** and of the prelude globals they use, together with `REGISTRY_VERSION` (LANG83 A3). The committed proof artifact embeds that digest. A test fails a declaration with no passing proof, and any change in the closure makes the digest stale, so the back end runs the IIR until the intrinsic is proven again. Because `REGISTRY_VERSION` is in the digest, **any** registry bump invalidates **every** proof, on purpose: the digest covers the prelude's IIR, not what its ops mean, the registry is where that meaning lives, and tracking which op changes touch which function would be one more thing to get wrong. The change that bumps the version re-runs the proofs or removes the declarations, which costs speed only. |
| IN06 | Every engine can run with all intrinsics off. On and off are a perturbation dimension (§8.3), and the swap drill (§8.4) covers both. |
| IN07 | A back end matches a prelude function by name **and** digest, never by the shape of user code (PE20). |
| IN08 | Negative controls: a planted intrinsic that is wrong on one boundary case, and one that returns the right value but consumes one byte too many, MUST each turn the proof red. |
| IN09 | An engine MAY offer a **shadow mode**, an injected option that is off by default, as defence in depth. It runs the IIR definition for real, runs the intrinsic against a copy of the state with the same input and a captured output, compares output, ending and post-state, and ends the run with an engine-neutral internal error on a difference. It does not replace the proof. |

### 17.5 Cutover

The owner decided on 2026-12-26, replacing the gradual migration drafted earlier the same day:
"Take a sledgehammer to it and remove the existing built ins and move them to the compiler and
other places." And: "None of this code is released. So, I am fine with taking the risk. It might
break. But that is okay."

So there is **no gradual migration and no backward compatibility**. Builtins are removed from every
engine in one cutover. Behaviour that is language-neutral moves into the shared lowering layer (the
core prelude in `interpreter-ir` and the pass in `iir-builtin-lowering`). Behaviour that belongs to
a language moves into that language's `*-to-IIR` front end.

After the cutover an engine implements core ops and host calls, and nothing else (DE01). The host
calls are `host_read_byte`, `host_write_byte`, `io_in`/`io_out` through `Ports`, and `host_call` for
an embedding application's own functions (HF rules).

**`call_builtin` leaves the engine contract entirely.** The alternative was to keep it at `Core` for
the functions that have intrinsics. That is not needed: an intrinsic replaces a `call` of a prelude
function, matched by name and digest (IN07), so it needs no second call form. Keeping it would keep
an open string namespace and a name table in every engine, which is where the drift came from. What
is left of the spelling:

- at `Portable`, `call_builtin "<name>"` is how a front end writes a `rich` row of kind Builtin. It
  names a prelude function, and no engine sees it;
- at `Core` there is none (DE08). The `dyn_*` rows, spelled as builtins until now, are re-spelled as
  ops, which is the mechanical change of decision 5, made at the cutover;
- inside one column's `Lowered` IIR, a call into that column's private runtime MAY keep the
  spelling, subject to CO06. It is invisible outside the column (§2.2), and no module or embedder
  can add to the set.

| ID | Rule |
|---|---|
| CO01 | No engine, column, harness host or runtime serves a builtin after the cutover. There is no compatibility tier, path or deprecated signature. |
| CO02 | Each PR is self-contained and leaves CI green. A test that relied on a removed builtin is converted in the same PR, or its expectation is changed to the new typed refusal. |
| CO03 | The PR that replaces a builtin **deletes** every implementation of it in the same PR, in engines, column runtimes, harness hosts and embedders. The two never coexist. Native code for it may return only as a proven intrinsic (§17.4). |
| CO04 | **What may break is accepted.** A front end or program that uses a removed builtin and is not converted in the same PR is **recorded as broken** in the ledgers, with an issue. It is refused, typed, before the first effect. It is not protected. |
| CO05 | Every engine and column implements the core and host rows the core prelude uses, or refuses them with a typed error (DE05). |
| CO06 | Below `Core`, a `call_builtin` arm MAY match only a closed, listed set of that column's private runtime names. Any other name is a typed refusal before the first effect: no catch-all, no no-op, no placeholder. PR 2 deletes the catch-alls in `ge225-backend` and `cir-to-compiler-ir`. A negative control, `call_builtin "nope"`, MUST be refused on every column and CIR back end. |

The plan has at most four PRs.

| PR | Scope | Deletes | Waits for |
|---|---|---|---|
| 1. Host ops | `tier` and `capabilities` on the registry; `host_read_byte`, `host_write_byte`, `host_call` and the port ops as `host` rows; `ByteInput`, `ByteOutput`, `Ports`, `HostFunctions`, `HostSignature`, `HostType`, `HostError`, `IIRModule::host_functions` (§4.1), the capability manifest (below) and the flush rules; the ops lowered on every engine and column (or refused, HC06), and in the oracle. No front end emits the two byte calls or `host_call` yet. V29 and V30 land with #22812; they MAY land in PR 2. | nothing | registry slice 3 |
| 2. The sledgehammer | the `Core` stage; `str_from_bytes`; the core prelude and the lowering pass; `dyn_*` re-spelled as ops; every front end switched to emit core ops, host calls or `rich` rows for what is language-neutral; the embedders converted to `host_call` (below); tests rewritten | every engine's builtin implementations and builtin tables, the registration APIs, the three Brainfuck opcode overrides (#22864), and the builtin code in harness hosts and column runtimes; the catch-alls in `ge225-backend` (`src/lib.rs:271`, any name becomes `LDA 0`) and `cir-to-compiler-ir` (`src/lowering.rs:694`, a bare `Syscall`) (CO06) | PR 1; #22812, #22813 |
| 3. Language builtins | the `py_*` builtins and every other language's own builtins become code in that language's front end or language prelude (§5.3); programs that PR 2 recorded as broken are restored and their tests converted, except those that need a paused feature | what is left of them outside their front ends | PR 2 |
| 4. Intrinsics (optional) | native fast paths for hot prelude functions, each only with its proof (IN rules) | nothing | PR 2 |

**PR 1's form of the manifest and the check.** `VerifiedModule<Core>` arrives in PR 2, so in PR 1
the capability manifest is a function over the module,
`required_capabilities(module: &IIRModule) -> CapabilitySet`. Engines check each `host_call`
against its declaration at load (V30's conditions) and refuse with a typed error before the first
effect. That check stays as defence in depth after PR 2.

If PR 2 is too big for one review, it MAY be split by builtin family: first input and output
together (`putchar`, `write_i64`, `print_i64`, `print_str`, `i64_to_str`, `getchar`, `input_more`,
`input_i64`, `input_str`, with the `Core` stage, the prelude, the lowering pass and
`str_from_bytes`), then strings and everything else. Input and output MUST land in one PR. DE13
flushes the injected `ByteOutput`s before a `ByteInput` read, and an old builtin uses neither: with
output moved first, an old input builtin reads without that flush; with input moved first, the flush
cannot reach what an old output builtin buffered. The four input forms also share one input
position. Each split still deletes its family's engine code in the PR that adds the replacement
(CO03). `call_builtin`, the registration APIs and the catch-alls go with the last split, and DE08's
"no `call_builtin`" and CO06 apply from it.

The cutover is **done** when PRs 1 to 3 have merged. A program that needs a paused feature (LANG107
§9; for example the G15 `Dyn` kinds) stays recorded as broken, and does not hold PR 3 or the
pause-lift. PR 2 is not finished until the Brainfuck
conformance corpus of #23329 and a corpus for #23334 give identical results on every engine, with
the negative controls red.

**The embedders are converted, not left broken.** PR 2 deletes the registration APIs, so the same
PR (or the split that deletes them) converts `flash-player-host` and `actionscript-compiler` (the
`flash_*` names), `avm-bytecode-lifter` and `bsp3d-quake-c-bridge` (the `qc_*` names). Each name is
split by what it is. State the application owns (trace output, movie variables and objects, timeline
control, Quake-C globals) becomes a `HostFunctions` binding called by `host_call`. A language's own
rule (ActionScript add and comparison, Quake-C vector and truth tests) becomes IIR from its front
end or language prelude (HC07). Where that needs a `Dyn` float or string kind (G15) that has not
landed, only that part is recorded as broken (CO04), with an issue.

Brainfuck keeps its own rule that end of input stores `0`. Its front end says so in the call,
`host_read_byte 0`, so the rule is in the front end (CL06) and its `u8` cells need no `-1`.

Two consequences are accepted with the decision. Some columns are slower after PR 2, since a byte
per host call is expensive on BEAM and on a managed host; a host runtime MAY buffer, within DE13,
and PR 4 restores fast paths. And an embedder's own function is served by `host_call` only if it
fits HC02: one that takes or returns a reference, an array or a closure, or that calls back into the
engine, has no replacement until an amendment adds one.

### 17.6 Decisions

Each was an open question with a recommended default. **The owner approved all six defaults on
2026-12-26.**

| # | Question | Decision (approved by the owner, 2026-12-26) |
|---|---|---|
| 1 | `input_i64` on a bad line or at end of input | `Trap.ConvRange` (LANG83 A3). Today every engine gives `0` or a prefix. This conflates end of input with a malformed line, so a program guards with `input_more`; a language that needs more reads a string and parses it. It is a behaviour change, and the cutover updates the tests that expect the old result. |
| 2 | CR in an input line | CR is data in `input_str`, and `input_i64` accepts one trailing CR. Some hosts strip it today. Hosts open stdin in binary mode (DE03), so the program sees the bytes as sent. |
| 3 | Float digits and transcendental math | `f64_digits` and `f64_sin` to `f64_pow` stay `core`. The transcendentals are the named DE02 exception. A later amendment moves them to the core prelude, with host math as intrinsics only if it passes IN04. |
| 4 | Port ops | Keep `io_in` and `io_out` as host calls for hardware targets. |
| 5 | `dyn_*` | They stay `core` rows, and become ops at the cutover (PR 2), a mechanical change. |
| 6 | Intrinsics for language preludes | None. Only the core prelude may be replaced. |
