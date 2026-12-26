# LANG110 — Strict in-repo machines for every IIR engine

**Status:** Draft, 2026-12-26. Spec only. No code has landed for it.
**Tracks:** parent #22579 (validation).
**Depends on:** [LANG83](LANG83-iir-standard-operation-registry.md) (ops and traps),
[LANG107](LANG107-iir-pipeline-validation.md) (oracle, conformance ledger, fault model),
[LANG108](LANG108-iir-universal-target.md) (`IirEngine`, columns, the PE rules), and LANG109 (native
JIT, `LANG109-native-jit-tier.md`, open as PR #23355).

**Rules cited from work that is not merged yet**, as read on 2026-12-26:

| Cited | Lives on |
|---|---|
| NJ00 to NJ45 | PR #23355, branch `claude/iir-lang109-native-jit` |
| LANG107 G01 to G05, LANG108 CK01 to CK06 (where checks run), the `not-reached` class | branches `claude/iir-lang107-lang109-amendments`, `claude/iir-lang108-lang109-amendments` |
| LANG108 §17: DE04, DE11 (`ByteInput`, `ByteOutput`), HC01 to HC09 (`host_call`) | local branch `claude/iir-dumb-engines-spec` |

If any of these changes before it merges, this spec follows the merged text.

Code citations name a file under `code/packages/rust/` and come from reading the source. Nothing was
built or run, so every "today" claim is a claim about the code, not a test result.

The words MUST, MUST NOT and MAY are requirements. Rule IDs here are SM01 onward.

## 1. Purpose and scope

### 1.1 Why

Owner: "I would love for you to use the simulators to run all of these and prove out that the code is
what you expect and also things actually run. This includes for things like JIT core, VM and others.
Plus, all the other backends." And: "You can create a fake JVM, fake CLR and fake WASM and fake BEAM
machines if you want to and then have it check and unit test that the code is correct?"

Today:

- `lang_matrix` runs the JVM, CLR, BEAM and LLVM columns on real `java`, `dotnet`, `erl` and
  `clang`, and skips a cell, without failing, when the tool is missing.
- `op_conformance` compiles for CLR and BEAM but does not execute them.
- The in-repo CLR and JVM simulators run small subsets, accept ill-typed code and panic on what they
  do not know.

So for four bytecode targets, "it compiled" is often all a developer's machine can show.

### 1.2 What is in scope

| ID | Rule |
|---|---|
| SM01 | Every engine's output MUST be executed on an in-repo machine and compared with the oracle (`iir-semantics`, LANG107 §3): `vm-core`, `jit-core`, `twig-vm` while it lives, Wasm, JVM, CIL, BEAM, LLVM, and the native back ends (through LANG109). |
| SM02 | A real toolchain (`java`, `dotnet`, `erl`, `clang`, real hardware) is an **extra differential column**. It MUST NOT be the only execution evidence for any engine. |
| SM03 | A machine MUST consume the artifact that ships: the same bytes or text the real toolchain is given, produced by the same `lang-aot` entry point. A second emitter that exists only for simulation is not evidence for the first. |

SM03 matters for the CLR. The real column runs **textual** `.il` (`iir-to-cil-bytecode/src/il_text.rs`,
`compile_iir_to_cil_text`). `clr-simulator` runs the **encoded** method bodies of
`compile_iir_to_cil_artifact`, a different and narrower emitter that narrows `i64` to 32 bits.

**Non-goals.** A general-purpose JVM, CLR, BEAM or LLVM. Performance numbers (a machine run is never
performance evidence, as LANG109 §12). Proving a back end correct.

### 1.3 Words

| Word | Meaning |
|---|---|
| machine | an in-repo loader, checker and interpreter for one target format |
| loader | the part that reads an artifact and accepts or rejects it before anything runs |
| shim | a machine's model of a library function the artifact calls but does not contain |
| `sim/x` column | the ledger column run on in-repo machine `x` |
| `real/y` column | the ledger column run on external toolchain `y` |

### 1.4 What a machine proves

A machine proves behaviour against **our reading** of a target's specification and of its libraries.
A wrong reading can be in both the back end and the machine. Independence (SM20) and the real columns
(SM02) narrow that gap. They do not close it.

## 2. The strict machine contract

This section applies to the Wasm, JVM, CLR, BEAM and LLVM machines. Native ISA simulators follow
LANG109 §9 and §10, which this spec does not repeat.

### 2.1 Shape

```text
artifact bytes/text ──> load ──> Loaded ──> run(entry, args, host, limits) ──> Outcome
                         │                    │
                     LoadError          Unmodelled | Limit | Trap | Fault
```

| ID | Rule |
|---|---|
| SM04 | Loading and running are separate. Only a successful load yields a value that `run` accepts, so unchecked code cannot be run by construction. |
| SM05 | A machine is reusable core code: `#![forbid(unsafe_code)]`, no ambient filesystem, stdio, clock, entropy, environment, process or network (CLAUDE.md rules 17 to 19; LANG107 PI01, PI03). |
| SM06 | No machine panics on any input. Every failure is a typed value. The existing `panic!` and `assert!` paths in `clr-simulator` and `jvm-simulator` do not meet this; conformance MUST use an entry point that does. |

### 2.2 Load-time checker

| ID | Rule |
|---|---|
| SM07 | The loader checks the **whole** artifact before any instruction runs, including code that no test reaches. |
| SM08 | The loader is at least as strict as the real runtime, and stricter where the real runtime is lenient. Each check names its source (specification clause, or the real tool's behaviour) in a comment. |
| SM09 | A rejection is a typed `LoadError { code, method, offset, detail }` with a closed `code` enum. `offset` is a byte offset, or a line number for a text format. |
| SM10 | A rejection of an artifact the real tool accepts is a finding: either a back-end defect or an over-strict check. The check is relaxed only by citing the clause that permits the code, never to make a cell pass. |

| Machine | The loader MUST check |
|---|---|
| Wasm | full module validation (`wasm-validator`); imports only from the declared shim list, with exact signatures |
| JVM | class-file structure; constant-pool tags and indices; descriptors; branch targets on instruction boundaries; no falling off the end; `max_stack` and `max_locals`; type safety of every stack slot and local by dataflow; every member reference resolved to the module or a shim |
| CLR | every directive and instruction parsed; labels resolved; stack depth and type at every instruction, equal on all paths to a label; `.maxstack`; locals declared and typed; argument indices; every call signature equal to the method or shim signature |
| BEAM | IFF form and chunk set; atom, import, export, local and literal table indices; labels defined once; X registers written before read and within the declared live count; Y registers initialised before any instruction that can collect; `allocate`/`deallocate` matched; heap words reserved before use |
| LLVM | parse; every SSA value defined once and dominating its uses; operand types; `phi` edges equal to predecessors; every callee defined or declared with a matching signature |

**JVM and StackMapTable.** `iir-to-jvm-class-file` emits class version 49 with no `StackMapTable`, so
the JVM uses its older type-inferring verifier. The machine therefore **infers** types by dataflow
(JVMS §4.10.2).

| ID | Rule |
|---|---|
| SM11 | If the back end emits class version 50 or later, or a `StackMapTable`, the machine MUST check the table against the inferred types first. Until it can, such a class is `Unmodelled`. |

**BEAM.** The `erl` loader does not run the compiler's validator on a `.beam` file, so wrong live
counts and uninitialised registers can load and fail only at a collection. This repository has already
had register and GC-root bugs (the `BEAM-*-gc-*` specs). The register and liveness checks are the
main reason to have a BEAM machine.

### 2.3 Interpreter

| ID | Rule |
|---|---|
| SM12 | The interpreter covers exactly the subset our back ends emit. Each machine crate has a committed table of the instruction forms it models. |
| SM13 | Anything else (opcode, type, flag, chunk, directive, shim) is refused with a typed `Unmodelled { what, method, offset }`. It is never skipped, guessed or approximated. The loader reports it where it can see it, so it does not depend on reach. |
| SM14 | Where the target specification says a behaviour is undefined or poison (LLVM), or leaves it to the implementation in a way our output must not rely on, the machine stops with a typed fault. It does not pick a friendly answer. |
| SM15 | Numeric semantics are bit exact at the declared width: two's-complement wrap where the target wraps, IEEE 754 binary64 with NaN and `-0.0` preserved where the target preserves them. No wider host type stands in without masking. |

### 2.4 Host interface

| ID | Rule |
|---|---|
| SM16 | Input and output go through injected `ByteInput` and `ByteOutput` (LANG108 DE11; `stdout` and `stderr` are two injections). `host_call` reaches the injected `HostFunctions` (HC01) on machines that support it; the others refuse the module (HC06). |
| SM17 | The byte stream a machine writes is the program's stream. Encodings the real runtime applies (for example `Console` or Erlang `io` device encoding) are part of the shim's stated semantics. |

### 2.5 Limits and outcomes

| ID | Rule |
|---|---|
| SM18 | Every run has a step budget, a memory ceiling and a frame limit, passed in by the composition root. Exceeding one is a typed `Limit` outcome. There is no unbounded default. |
| SM19 | A trap is recognised only through the mechanism the back end emits (table below) and mapped to the LANG83 `Trap.*` kind. A platform fault that no explicit check raised (Java `ArithmeticException`, CLR `DivideByZeroException`, a Wasm divide trap) is **not** a trap kind: the cell is `untyped-error`, because a check is missing. |

| Machine | How a trap is emitted and recognised |
|---|---|
| Wasm | the `env.__trap` import with a kind id, then `unreachable` |
| JVM | `RuntimeException` constructed with the kind string |
| CLR | `System.Exception` constructed with the kind string |
| BEAM | `erlang:error('<kind>')` |
| LLVM | `@__iir_trap`, or the `trap: <kind>` line on `stderr` followed by `abort` or `llvm.trap` |

The table of kinds is read from the data the registry publishes. Machines do not invent names.

### 2.6 Unit tests

| ID | Rule |
|---|---|
| SM21 | Every modelled instruction form has its own unit test of its result, and at least one negative test (a load rejection, a fault, or a boundary value that a plausible wrong implementation gets wrong). Hand-written expectations come from the target specification, not from running a back end. |
| SM22 | A test fails if the committed form table (SM12) and the set of forms with tests differ. |
| SM23 | Every load check has a test with an artifact it rejects. |

Coverage follows the repository floor for libraries (95% or more).

### 2.7 Independence

| ID | Rule |
|---|---|
| SM20 | A machine shares **no decode, encode or execute code** with the back end that targets it (mirrors LANG109 NJ21). Neither depends on the other, directly or transitively, in any dependency section. A test in the machine crate reads the manifests and enforces an allowlist, as LANG107 §3.7 does for the oracle. |

Allowed shared crates are data and contract types only: `interpreter-ir` (host traits, trap kinds),
and constant tables such as `wasm-types` and `wasm-opcodes`. `wasm-leb128` is a codec used by both
sides; it is a recorded exception with its own tests.

Consequence for the JVM: `iir-to-jvm-class-file` depends on `jvm-class-file`, which holds both the
builder and `parse_class_file`. The JVM machine MUST NOT use that parser.

The machine's author SHOULD write from the target specification, not from the back end's source.

### 2.8 Trace

| ID | Rule |
|---|---|
| SM24 | Every machine can print, from its own decoder, a deterministic disassembly of an artifact and an execution trace: method, offset, instruction, stack or register effect, host calls. A failing cell saves them (as LANG109 NJ18). |

## 3. Library shims

The artifacts call code they do not contain. A shim is a claim about a real library, so it is small,
listed and stated.

| ID | Rule |
|---|---|
| SM25 | Each machine has a committed shim table: owner, name, exact signature, semantics in words (including its exceptions and edge cases). A call outside the table is `Unmodelled` at load. |
| SM26 | A shim has unit tests like an instruction (SM21). Where the real tool is present, a shim differential test runs edge inputs through both. |
| SM27 | No catch-all. A machine MUST NOT dispatch an unknown name to a default, a no-op or a zero (LANG108 DE04). |

The initial tables are what the back ends and harnesses reference today.

| Machine | Declared set | Semantics that must be written down |
|---|---|---|
| Wasm | `env.__print_i64`, `__write_i64`, `__print_str`, `putchar`, `getchar`, `__input_i64`, `__input_more`, `__input_str`, `__trap`, `__sin`, `__cos`, `__tan`, `__atan`, `__ln`, `__exp`, `__pow` | decimal form and newline; end of input; line splitting; memory bounds of `(ptr, len)` |
| JVM | `System.out`/`err`/`in`; `PrintStream.print`, `println`, `write`, `flush`; `String.length`, `charAt`, `substring`, `concat`, `equals`, `compareTo`, `getBytes`; `Integer.valueOf`, `intValue`, `signum`; `Math.floor`, `abs`, `pow`, `floorDiv`, `floorMod` and the math functions; `Double.doubleToRawLongBits`; `RuntimeException`; `BigInteger`, `BigDecimal`, `MathContext` (float digits); `env/BasicRuntime`, `env/BFRuntime` | UTF-16 indexing and the exceptions of `charAt` and `substring`; `floorDiv` at `MIN / -1`; big-number rounding |
| CLR | `System.Console` (`Write`, `WriteLine`, `Read`, `ReadLine`, `get_Out`, `get_In`, `get_Error`, `OpenStandardOutput`); `TextWriter`, `TextReader.Peek`, `Stream.Write`/`Flush`; `String` members; `Char.ToString`, `Double.ToString`; `Int32.Parse`, `Int64.Parse`; `Math`; `BitConverter.DoubleToInt64Bits`; `CultureInfo`, `Encoding.Latin1`; `Exception` | culture-invariant formatting; newline; parse failures; ordinal compare |
| BEAM | the `erlang:`, `io:`, `lists:`, `maps:`, `math:`, `ets:` and `string:` functions that `iir-to-beam` imports, each by module, name and arity | `badarg` and `badarith` cases; big integers (BEAM does not wrap); `ets` table semantics; device encoding |
| LLVM | the `__twig_*` and `__dyn_*` runtime functions, `printf`, `putchar`, `getchar`, `write`, `fflush`, `calloc`, `abort`, `_setmode`, `pow`, `atan`, `tan`, and the `llvm.*` intrinsics used (checked overflow, math, `trap`) | exact `printf` format subset; allocation and object layout; end of input |

Notes:

- The harness compiles `env/BasicRuntime` and `env/BFRuntime` with `javac`. The machine models them
  as shims; only `real/java` tests the Java source.
- Likewise the C runtimes (`twig_runtime.c`, `dynval_runtime.c`, `gc-core-capi`) are **not** tested
  by `sim/llvm`, only the calls into them. `real/clang` covers the C.
- IL helper methods inside the emitted `.il` (for example `__iir_write_bytes`) are ordinary methods:
  the CLR machine executes them.
- A float-formatting shim (`BigDecimal`, `Double.ToString`) that is not yet modelled exactly is
  `Unmodelled`. It is never implemented with Rust's `Display`.

## 4. LLVM

| | (a) interpreter for the LLVM IR subset we emit | (b) `llc` to RV32 or x86-64, run on our ISA simulator |
|---|---|---|
| External tool | none | `llc`, a linker and a cross-built C runtime; without them, `not-run` |
| What is tested | our IR, against the LLVM language reference | our IR **after** LLVM's codegen |
| Invalid or UB-carrying IR | rejected or faulted (SM07, SM14) | usually compiled into something that happens to work |
| `i64` and `f64` | direct | RV32 needs libcalls and soft float |
| Heap and runtime | shims | the C runtime and GC must run on the simulator |
| Cost | a parser and interpreter to write | little interpreter code, much build plumbing |

**Decision: (a).** The defects we own are in the IR we print: a missing overflow check, a wrong type,
an undefined value, an out-of-bounds pointer. An interpreter can see each one. `llc` cannot be
trusted to, and (b) still needs a real tool, which fails SM02 on a host without it. LLVM's codegen is
not our code.

| ID | Rule |
|---|---|
| SM28 | The LLVM machine interprets textual IR for exactly the constructs `iir-to-llvm` emits. |
| SM29 | Its memory is a set of allocations with bounds. `inttoptr` must land inside a live allocation. Out-of-bounds access, use of uninitialised memory, `poison` reaching a branch or output, and reaching `unreachable` are typed faults. |
| SM30 | The allocator shim does not collect. A program that reaches the memory ceiling for that reason is `unmodelled` (`detail` `no-gc`), never `pass` and never a back-end failure. |

**Evidence.** `sim/llvm` `pass` shows that the IR is well formed and, on the inputs run, computes the
oracle's answer without undefined behaviour our model detects. `real/clang` `pass` shows that LLVM's
codegen and the C runtime agree. Neither stands for the other.

Option (b) MAY be added later as a further, non-gating column.

## 5. `vm-core` and `jit-core`

These execute IIR, so there is no artifact format and no new machine.

| ID | Rule |
|---|---|
| SM31 | `vm-core`, `jit-core` and `twig-vm` evidence is differential execution against the oracle, through `IirEngine` (LANG108 HL02), under the perturbation of LANG107 §4.1. Traps, budgets and both streams are compared. |
| SM32 | `GenericCirJit` emits no machine code. Its column MUST record from diagnostics whether each reached function ran as compiled code: `pass` needs all of them; otherwise `partial-jit` or `interpreted` (LANG107 §4.4). No diagnostics means not proven (as LANG108 PE09 to PE13; PE10 to PE13 are about timing, which this spec does not use). |
| SM33 | Native JIT output follows LANG109: executed on the ISA simulators (NJ17), traced (NJ18), with NJ19 to NJ22, NJ41, NJ44 and the simulated OSes (NJ23 to NJ31). This spec adds no rule to it and counts its `native-jit/<target>` and `native-aot/<target>` columns as `sim/` evidence. |
| SM34 | Back ends outside LANG109's AOT scope (RV32, ARMv7, Intel 4004, 8008 and the rest of its NJ22 table) have execution tests there. Under this spec each also gets an oracle comparison over the programs it accepts; a back end without one is listed as a gap in §10.1. |

**Optional experiment, non-gating.** Compile `vm-core` to Wasm and run it on `wasm-runtime`, then
compare it with the native-host `vm-core`. It exercises our Wasm machine on a large program and checks
that `vm-core` does not depend on the host. It adds no ledger column, blocks nothing and no milestone
waits for it.

## 6. Code-shape checks

A right answer can come from wrong code: a catch-all that happens to work, a check that is absent but
never hit. So each case also asserts on the **decoded** output, using the machine's decoder (SM24),
never the back end's.

| ID | Rule |
|---|---|
| SM35 | **No catch-all builtin dispatch.** The artifact contains no call that resolves a builtin by name at run time. Every external call is in the shim table. |
| SM36 | **Expected host calls.** For each case with I/O or a trap, the ordered sequence of shim calls (name and arguments) equals the recorded one. Where host-call rules apply (HC05), one call per executed `host_call`, in program order. |
| SM37 | **Checks present.** For each checked op, the decoded method contains the overflow, divide-by-zero, range or bounds check before its effect. An absent check fails even if no input in the corpus would trigger it. Each such op also has a case that does trigger it. |
| SM38 | **No forbidden calls or instructions**: no reflection, process, file, network, clock or random access; no native or dynamic linkage (`ldftn`/`calli`, `invokedynamic`, `apply` on a runtime atom, indirect calls) unless the form table lists it for a stated op. |
| SM39 | **Golden output.** A small committed set of programs has a golden disassembly and host-call trace per machine (as NJ18 and NJ41). A change is reviewed in the diff and regenerated by a documented command; it is never regenerated by the test run itself. |
| SM40 | **Every emitted form is executed.** Each back end's committed list of the forms it can emit MUST be a subset of the forms the corpus executed on its machine (as NJ41). A form found in an artifact but missing from the list fails. A form not yet executed is a listed gap that only shrinks. |

Shape assertions are per op, written against the op's case. They are not a full expected listing of
every program.

## 7. Ledger

This extends LANG107 §4. Its schema, result classes, digest and determinism rules apply.

### 7.1 Columns

| Engine | In-repo column | Real column |
|---|---|---|
| `vm-core` | `vm` | none |
| `jit-core` (bytecode) | `jit` | none |
| `twig-vm` | `twig-vm` | none |
| Wasm | `sim/wasm` (today's `wasm`) | `real/wasm`, none configured |
| JVM | `sim/jvm` | `real/java` |
| CLR, textual IL | `sim/clr` | `real/dotnet` |
| CLR, encoded bodies | `sim/clr-encoded` | none |
| BEAM | `sim/beam` | `real/erl` |
| LLVM | `sim/llvm` | `real/clang` |
| native | `native-jit/<target>`, `native-aot/<target>` (NJ44) | hardware results in the main-only report (NJ44) |

### 7.2 Classes

LANG107's classes are reused. One is added.

| Class | Meaning |
|---|---|
| `unmodelled` | the machine refused a form, shim or behaviour it does not model. `detail` names it from a closed vocabulary. It is not a pass and not a back-end failure. It carries an issue. |

| Machine result | Cell class |
|---|---|
| `LoadError` | `compile-error`, `detail` = `load-rejected:<code>` |
| `Unmodelled` | `unmodelled` |
| trap through the emitted mechanism | compared with the oracle (`pass` or `wrong-trap-kind`) |
| platform fault or machine fault (SM14, SM19) | `untyped-error` |
| step budget, memory ceiling, frame limit, unless the oracle ends the same way | `crash`, `detail` = the limit (except SM30) |

A program whose expected ending a compiled column cannot produce (for example `out-of-fuel`) is
`refused-ok` from that column's limit table (LANG108), as today. Native columns keep NJ44's
`not-reached`.

| ID | Rule |
|---|---|
| SM41 | A skip never counts as a pass. A missing real toolchain is recorded as `not-run (tool missing: X)`; a harness MUST NOT return early and report success. A `sim/` column has no tool to be missing and MUST NOT be `not-run`. |
| SM42 | A full-width channel is required: a machine returns the entry value at its declared width. `pass-8bit` is not allowed for a `sim/` column. The JVM harness's injected launcher is not needed: the machine invokes the entry method. |
| SM43 | The ratchet works in both directions (LANG107 §4.5): worse fails, and better fails until recorded. |
| SM44 | If `sim/x` and `real/y` differ on a program, an issue is filed. It is fixed in the back end or in the machine; a machine fix adds a unit test. The sim cell is never edited to copy the real one. |

**Before the oracle lands.** `iir-semantics` does not exist yet. Until it does, a column is compared
with the program row's hand-written expectation, the row records `"oracle": "expectation"`, and the
result does not satisfy LANG107's pause-lift condition.

## 8. Negative controls

A check that has never failed is not known to work.

| ID | Rule |
|---|---|
| SM45 | Each back end accepts an injected lowering policy whose sound implementation is the default. Sabotaged policies live only in test crates (LANG107 §7.5, CLAUDE.md rule 20; as LANG109 NJ33). Each control MUST turn its `sim/` column red. |
| SM46 | Each machine's arithmetic, control-flow and shim semantics are replaceable by injection, with a sound default. A sabotaged one MUST fail that machine's unit tests, and MUST show as a difference from `real/y` where the tool is present. |

| Sabotage | Caught by |
|---|---|
| a back end drops an overflow or divide check | SM37; then outcome or `untyped-error` |
| a back end narrows `i64` to 32 bits | `wrong-result` on an edge case |
| a back end routes an op to a generic helper by name | SM35 |
| a back end mis-states `max_stack` or live X registers | `load-rejected` |
| a back end calls an undeclared library method | `unmodelled` |
| a back end reorders or drops a host call | SM36 |
| a machine instruction returns a wrong value (`lsub` swaps operands) | its unit test; `sim` differs from `real` |
| a machine skips a load check | that check's rejection test (SM23) |
| a machine treats an unknown opcode as a no-op | the unknown-opcode test; the cell must be `unmodelled` |
| a harness skips a `sim/` column | SM41 check |
| a machine crate gains a dependency on its back end | SM20 test |

## 9. Where checks run

| ID | Rule |
|---|---|
| SM47 | This spec adds **no** check that runs on every PR beyond the changed package's own `BUILD` tests (NJ00; LANG108 CK01 to CK06; LANG107 G01 to G05). No new CI job and no scheduled job. |
| SM48 | A machine's unit tests, load-check tests, shim tests and SM20 test run in its own package `BUILD`. A back end's golden and shape tests run in that back end's `BUILD`. |
| SM49 | Where an existing per-package harness already runs in the `lang-aot` `BUILD` (`op_conformance`, the `cil_*` tests), machine execution MAY replace its compile-only arms. No new cross-column test target is added to a `BUILD` (G03). |
| SM50 | The full matrix, the ledger ratchet, the form-coverage gate (SM40), negative controls and every `real/` differential run through `code/scripts/iir-sim-machines.sh`, locally and in the one main-only reconciliation job (#22957). `lang_matrix` moves there with them (G05). Native checks stay in LANG109's `iir-sim-verify.sh`. |

## 10. Rollout

LANG107 §9 pauses new features. This work is validation and simulator work, so it is not paused (as
LANG109 D11). A back-end defect it finds is a bug fix.

### 10.1 Targets

Gap lists only shrink (SM51); SM52 stops new gaps.

| Target | Machine today | Gap | Milestone |
|---|---|---|---|
| Wasm | `wasm-validator`, `wasm-execution`, `wasm-runtime`; already a conformance column | no step budget (there is a call-depth cap); errors reach the harness as strings; imports not restricted to a list; no shape checks | M1 |
| CLR | `clr-simulator`: encoded method bodies only, lenient types, panics | no textual IL loader; no type checker; few shims; no `float64`, `string` calls, fields or exceptions | M2 |
| JVM | `jvm-simulator`: about 19 opcodes, `int` only, panics | no class loading, verifier, `invoke*`, `long`, `double`, arrays, objects or host I/O | M3 |
| BEAM | none in Rust (the Python `beam-vm-simulator` is tiny) | a new crate: loader, register checker, interpreter, BIF shims | M4 |
| LLVM | none | a new crate: parser, checker, interpreter, runtime shims | M5 |
| native x86-64, AArch64 | `x86-simulator`, `aarch64-simulator` | LANG109 §9.2 | M6 |
| other machine back ends | per LANG109 NJ22 | execution tests; oracle comparison (SM34) | M6 |
| `vm`, `jit`, `twig-vm` | themselves | oracle; `IirEngine`; `twig-vm` column (LANG108 slice 13) | with #22814, #22815 |

| ID | Rule |
|---|---|
| SM51 | The table above is committed as data, read by `iir-sim-machines.sh`. A target's gap list may only shrink. A new target lands with its machine (as NJ19). |
| SM52 | From the milestone that completes a target, a back-end change that emits a new instruction form or library call MUST land with the machine support and tests in the same PR. |

### 10.2 Milestones

Each milestone is **done** when all of its row holds, and also: SM20 and SM22 pass; its negative
controls (§8) turn red; and every `op_conformance` case the back end accepts has a `sim/` cell that
is `pass` or carries an issue.

| Order | Milestone | Content | Done means |
|---|---|---|---|
| 1 | M1 Wasm, strict | step budget and memory ceiling; typed outcomes; declared imports; ledger columns, `unmodelled` and `not-run` (SM41); shape checks | `sim/wasm` runs every accepted case with the contract of §2; no harness path skips it |
| 2 | M2 CLR | textual IL loader and type checker in `clr-simulator` (D2); typed stack values; `int64`, `float64`, strings, arrays, static fields, `throw`; CLR shims | `sim/clr` executes every accepted case from the same `.il` that `ilasm` gets; `op_conformance` executes CLR; `real/dotnet` agrees or has issues |
| 3 | M3 JVM | own class-file reader; inferring verifier; `invokestatic`/`virtual`/`special`; `long`, `double`; arrays and objects; class loading of every emitted class; shims | `sim/jvm` executes every accepted case on the shipped class bytes; float-digit shims may remain listed gaps |
| 4 | M4 BEAM | new crate `beam-strict-machine`: chunk loader, register and liveness checker, interpreter with big integers, closures, `ets` shims | `sim/beam` executes every accepted case; a module with a bad live count is rejected by a test |
| 5 | M5 LLVM | new crate `llvm-ir-machine` (§4) | `sim/llvm` executes every accepted case on a host with no LLVM installed; no-GC cases are listed |
| 6 | M6 native and the rest | LANG109 slices S2, S3, S5, S6; SM34 comparisons | NJ22 table complete; each listed back end has an oracle comparison or a listed gap |

M6 does not wait for M1 to M5: LANG109's slices proceed on their own schedule.

M1 is first because its machine exists, so it fixes the ledger shape and the contract types at the
least cost. Machine crates share the contract through a small crate of types (`LoadError`,
`Unmodelled`, `Limits` of the machine, outcome mapping); it holds no decoding or execution.

## 11. Decisions

Each row is a **default chosen in this draft; the owner may override it**.

| ID | Question | Decision |
|---|---|---|
| D1 | LLVM: interpreter, or `llc` plus ISA simulator? | Interpreter (§4). |
| D2 | CLR: PE loader, method-table loader, or a loader for textual IL? | **Textual IL loader** for `sim/clr`, because `.il` is what ships (SM03). A PE loader would need `ilasm` to produce its input, so the column could be skipped (against SM02). The method-table loader `clr-simulator` already has (`load_program`) stays for the encoded path, as `sim/clr-encoded`, and is not evidence for `sim/clr`. What `ilasm` adds (metadata, tokens) is covered only by `real/dotnet`. |
| D3 | Extend the lenient simulators, or write strict ones beside them? | Extend the crates, with a new strict entry point. The panicking APIs stay for their current users until migrated; conformance never uses them. |
| D4 | JVM: check `StackMapTable`? | Not today: the back end emits version 49. Infer (§2.2, SM11). |
| D5 | Model real GC in the machines? | No. Ceilings are typed; LLVM records `no-gc` (SM30). |
| D6 | May a machine reuse a back end's parser or tables? | No codec or execution code (SM20). |
| D7 | Does this change LANG109 D8 (NJ19 excludes bytecode and IR columns)? | No. NJ19 stays a machine-code rule. This spec gives the bytecode and IR columns their own requirement (SM01, SM52). |
| D8 | `unmodelled` versus `not-reached`? | `unmodelled` for bytecode and IR machines, naming what is missing; native columns keep `not-reached`. |

## 12. Open questions

| ID | Question |
|---|---|
| Q1 | Should a `real/wasm` column exist (Node or `wasmtime`)? It is the only target with no outside check beyond the Wasm spec test suite (`wasm-conformance`). Recommended: yes, later. |
| Q2 | SM49 lets `op_conformance`, an existing cross-column test in the `lang-aot` `BUILD`, execute more. If the owner counts it as a cross-column campaign under G03/G05, it moves to the script. |
| Q3 | Should the encoded CIL path survive, or be retired in favour of the textual one? Retiring it removes `sim/clr-encoded`. |
| Q4 | How far to model big-number and float-formatting shims, against moving that work into IIR prelude code, which every machine then executes without a shim? The second is preferred. |
| Q5 | BEAM has no formal specification of its bytecode. Is "OTP's `beam_validator` and loader behaviour at a named release" an acceptable normative source? Recommended: yes, with the release recorded. |

## 13. Risks

1. **Shared misreading.** One author can put the same wrong idea in back end and machine (§1.4).
2. **Shim drift.** A shim can differ from the real library on an input no test uses.
3. **Size.** The JVM and BEAM machines are each a sizeable interpreter. M3 and M4 SHOULD be delivered
   in slices by instruction family, with cells `unmodelled` until a slice lands.
4. **Green by refusal.** Many `unmodelled` cells can look like progress. The summary MUST show their
   count beside `pass`, and the ratchet keeps each one tied to an issue.
