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
| LANG107 §6.4: UI01 to UI12 (`unsafe` isolation), UI10 the allowlist | branches `claude/iir-lang107-followups`, `claude/iir-lang107-lang109-amendments` |
| LANG108 §17: DE04, DE11 (`ByteInput`, `ByteOutput`), HC01 to HC09 (`host_call`) | branch `claude/iir-dumb-engines-spec` |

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
| SM03 | A machine MUST consume the artifact that ships: the same bytes or text the real toolchain is given, produced by the same `lang-aot` entry point. A second emitter that exists only for simulation is not evidence for the first. Each `sim/x` and `real/y` cell records `artifact_sha256`, the digest of the compiler's emitted files (not of anything a toolchain builds from them). When **one run** produces both cells of a program and target, the two digests MUST be equal; a difference fails the check. A digest that differs from a `real/` cell carried forward from an earlier run is stale, not a failure (SM44b). |
| SM03a | For LLVM, `sim/llvm` and `real/clang` always compile the text emitted for one **pinned triple**, `x86_64-unknown-linux-gnu` (the default of `compile_source_to_llvm`). The harness MUST NOT substitute the host triple. `real/clang` runs on a **compatible** host: one whose `clang -dumpmachine` has the same architecture, operating system and environment (`x86_64`, `linux`, `gnu`). The vendor is ignored, so `x86_64-pc-linux-gnu` is compatible. On any other host the cell is `not-run (tool missing: clang for x86_64-linux-gnu)`. |

SM03a is a **harness change**, due with M5. Today the LLVM runners pass the host's `clang -dumpmachine`
string to `lang-aot` (`lang-aot/tests/conformance.rs` `run_llvm`, `op_conformance.rs` `run_llvm`,
`nib_conformance/runners.rs`), so the text, and its digest, depend on the host. No `real/clang` cell
records a digest before that change. `iir-to-llvm` emits its Windows stdout path (`_setmode`,
`@llvm.global_ctors`) only for a Windows or MinGW triple, so the pinned text never contains it:
**neither `sim/llvm` nor `real/clang` covers that path.**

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
A wrong reading can be in both the back end and the machine. Independence (SM20, SM20a) and the real columns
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
| SM05a | `unsafe` that a machine needs for speed or layout lives in a separate crate behind a narrow safe interface, on LANG107's UI10 allowlist, under UI01 to UI12. The machine's own crates keep SM05. A dependency that already holds `unsafe` is on that allowlist or is not in the machine's closure. UI10's allowlist only shrinks and an addition needs review: the entries this rule needs (the crates M1 splits out, and `gc-core` if it stays in the closure) are **reviewed one-time additions**, each recorded in the allowlist with its reason, this rule's ID and #23612. The shrink-only ratchet applies from then on. |
| SM06 | No machine panics on any input. Every failure is a typed value. The existing `panic!` and `assert!` paths in `clr-simulator` and `jvm-simulator` do not meet this; conformance MUST use an entry point that does. |

### 2.2 Load-time checker

| ID | Rule |
|---|---|
| SM07 | The loader checks the **whole** artifact before any instruction runs, including code that no test reaches. |
| SM08 | The loader performs every check in the table below, including where the real runtime is lenient and would not. Each check names its source (specification clause, or the real tool's behaviour) in a comment, has an artifact it rejects (SM23), and is tested against the real tool's acceptance by SM10. |
| SM09 | A rejection is a typed `LoadError { code, method, offset, detail }` with a closed `code` enum. `offset` is a byte offset, or a line number for a text format. |
| SM10 | A rejection of an artifact the real tool accepts is a finding: either a back-end defect or an over-strict check. The check is relaxed only by citing the clause that permits the code, never to make a cell pass. |

| Machine | The loader MUST check |
|---|---|
| Wasm | full module validation (`wasm-validator`, including its instruction-level type check); imports only from the declared shim list, with exact signatures |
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
| SM11a | The JVM loader follows JVMS §4.9 (static and structural constraints) and §4.10.2.2 to §4.10.2.4 (the inferring verifier, two-word types, instance initialisation). The points below are required. |

SM11a points:

- **Merge.** Two reference types at a join merge to their first common superclass. An interface type is
  treated as `java/lang/Object`. Arrays of references merge element-wise by the same rule; other
  unequal array types merge to `Object`. Unequal primitive types in a local make it unusable, and on
  the operand stack are an error. Unequal stack depths are an error.
- **`long` and `double`** take two locals and two stack words. Reading, overwriting or splitting one
  half is an error.
- **Uninitialised objects.** `new` gives a type tied to that instruction's offset (`this` in `<init>`
  has its own). Only `invokespecial <init>` accepts it, which then initialises every copy of it. Any
  other use is an error.
- **Handler entry.** The operand stack holds exactly one value, of the catch class (`Throwable` for
  catch-all). Each local is the merge of its types at every instruction in the protected range.
- **`jsr`, `jsr_w`, `ret`** (§4.10.2.5) are `Unmodelled`.
- **Shim classes.** The loader cannot read the real library, so every shim class row declares its
  direct superclass, and every class on the chain to `java/lang/Object` has a row (for example
  `RuntimeException`, `Exception`, `Throwable`; `Integer`, `BigInteger`, `BigDecimal`, then
  `Number`). A merge that needs an undeclared class is `Unmodelled`.

| ID | Rule |
|---|---|
| SM11b | The CLR loader reads the textual grammar of ECMA-335 Partition II (IL assembler syntax) and checks by the verification rules of Partition III §1.8. It reproduces the `ilasm` behaviour below, and `Unmodelled` covers any directive it does not. |

SM11b behaviour:

- A method with no `.maxstack` has a maximum of 8. A method that needs more is rejected.
- **Branch form** is the mnemonic as written: `br` has a 4-byte offset, `br.s` a 1-byte offset. The
  loader never converts one to the other. A short branch whose target is more than a signed byte
  away, measured in encoded instruction sizes, is a load error.
- Locals are zeroed only under `.locals init`. A `.locals` without `init` is rejected, since the
  method is not verifiable. The emitter writes `init` today (`il_text.rs`).

**BEAM.** The `erl` loader does not run the compiler's validator on a `.beam` file, so wrong live
counts and uninitialised registers can load and fail only at a collection. This repository has already
had register and GC-root bugs (the `BEAM-*-gc-*` specs). The register and liveness checks are the
main reason to have a BEAM machine.

**BEAM loader rules taken from a named release (Q5).** Where the machine copies loader behaviour
that is not written down anywhere, it records the OTP release and holds the rule to real `erl` with
a differential test. The first such rule, measured on OTP 27: a function that ends in an odd
number of labels is refused at load, and an even number is accepted. The machine refuses the
same set, so it neither hides nor invents that load failure.

### 2.3 Interpreter

| ID | Rule |
|---|---|
| SM12 | The interpreter covers exactly the subset our back ends emit. Each machine crate has a committed table of the instruction forms it models. |
| SM13 | Anything else (opcode, type, flag, chunk, directive, shim) is refused with a typed `Unmodelled { what, method, offset }`. It is never skipped, guessed or approximated. The loader reports it where it can see it, so it does not depend on reach. This is the event LANG109 NJ20 classes `not-reached` on native columns; §7.2 gives the mapping. |
| SM14 | Where the target specification says a behaviour is undefined or poison (LLVM), or leaves it to the implementation in a way our output must not rely on, the machine stops with a typed fault. It does not pick a friendly answer. |
| SM15 | Numeric semantics are bit exact at the declared width: two's-complement wrap where the target wraps, IEEE 754 binary64 with NaN and `-0.0` preserved where the target preserves them. No wider host type stands in without masking. |

### 2.4 Host interface

| ID | Rule |
|---|---|
| SM16 | Input and output go through injected `ByteInput` and `ByteOutput` (LANG108 DE11; `stdout` and `stderr` are two injections). `host_call` reaches the injected `HostFunctions` (HC01) on machines that support it; the others refuse the module (HC06). |
| SM17 | Machines compare bytes, never decoded text. Every shim row that writes or reads states the exact mapping from the value to bytes (encoding, newline bytes, flush and end-of-input result), for example the `Console.Out` or Erlang `io` device encoding. Its test writes or reads bytes `0x00` to `0xFF` and one non-ASCII code point, or the subset the signature allows, and compares with a hand-written byte vector. The shim differential (SM26) runs the same vector on the real tool. |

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

### 2.6 Independence

A **machine** here means the machine's crates: for Wasm, `wasm-runtime`, `wasm-execution`,
`wasm-validator` and `wasm-module-parser`; for the others, the one machine crate.

| ID | Rule |
|---|---|
| SM20 | A machine shares **no decode, encode or execute code** with the back end that targets it (mirrors LANG109 NJ21). The machine's transitive path-dependency closure MUST be a subset of a committed exact allowlist. A back end MAY depend on its machine only in `[dev-dependencies]` (so its tests can use the machine's decoder, SM48), and a machine MUST NOT depend on a back end in any section. |
| SM20a | A **shared entry** is a constant, table row or function of a crate in both closures that either side uses to write or read the artifact or to decide an outcome. Every shared entry of an allowlisted crate has a test against a value hand-transcribed from the specification that defines it, citing the section. Where one is missing, the `sim/` cells of that pair are `sim-unchecked` (§7.3). The list of shared entries is committed; a `use` of an unlisted item from a shared crate fails the test. |

**What the closure is.** Start from every section of the machine crates' own manifests
(`[dependencies]`, `[dev-dependencies]`, `[build-dependencies]`, `[target.*]`). From each crate
reached, follow all of these except its `[dev-dependencies]`, which Cargo does not build for a
dependent. The SM20 test reads the manifests. It runs in the machine crate's `BUILD`, and in
`iir-sim-machines.sh` as well, because a change to a back end's manifest does not rebuild the machine.

**Allowlist**, read from the manifests on 2026-12-26. It names crates, not versions.

| Machine | Allowed path dependencies (besides the machine's own crates) |
|---|---|
| every machine | `interpreter-ir`, `lang-refined-types`, `constraint-core`, `iir-machine-contract` (new, §10.2) |
| Wasm, also | `wasm-types`, `wasm-leb128`, `wasm-opcodes`, `virtual-machine`, `gc-core`, `wasm-wast-parser` (dev only), and the `unsafe` crates SM05a creates, by name |
| JVM, CLR, BEAM, LLVM | nothing else (`jvm-simulator`, `clr-simulator` and `clr-il-machine` have no dependencies today) |

`jvm-class-file` is **not** allowed. The back end uses its class-file types and opcode constants, and
it also holds a parser, so the JVM machine has its own reader and its own opcode table.

**Shared crates today.**

| Crate | Shared by | Transcribed against |
|---|---|---|
| `wasm-types` (has `encode()`, `byte_tag()` and subtype logic, so it is code, not only data) | `iir-to-wasm` and the Wasm machine | WebAssembly Core Specification §5.3 (types), §5.5 (modules), §3 (type matching) |
| `wasm-leb128` | the same pair | §5.2.2 (integers) |
| `gc-core` | linked by both (`iir-to-wasm` reaches it through `codegen-core`, `jit-core`, `vm-core`); the machine uses its GC profile statistics | no shared entry: neither side uses it to write, read or decide |
| `interpreter-ir` | every pair, once machines take the contract | trap kind names and ids against the LANG83 table; host traits have no values |
| `lang-refined-types`, `constraint-core` | every pair, through `interpreter-ir` | no shared entry |

`wasm-opcodes` is not in `iir-to-wasm`'s closure (that back end has its own opcode constants in
`codegen.rs`), but other Wasm emitters and the machine both use it, so it gets the same
transcription test (WebAssembly §5.4).

The machine's author SHOULD write from the target specification, not from the back end's source.

### 2.7 Unit tests

| ID | Rule |
|---|---|
| SM21 | Every modelled instruction form has its own unit test of its result, and at least one negative test (a load rejection, a fault, or a boundary value that a plausible wrong implementation gets wrong). Hand-written expectations come from the target specification, not from running a back end. |
| SM22 | A test fails if the committed form table (SM12) and the set of forms with tests differ. |
| SM23 | Every load check has a test with an artifact it rejects. |

Coverage follows the repository floor for libraries (95% or more).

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
| SM26 | A shim has unit tests like an instruction (SM21). Where the real tool is present, a shim differential test runs edge inputs through both. In the main-only job every shim differential is mandatory (SM50a). The Wasm `env.*` imports have no other implementation than our own hosts, so their expectations are hand-written from LANG83. |
| SM26a | Each shim row names what it models: the repository source files of a helper runtime, or the toolchain release of a platform library. For source files the row pins their sha256. `iir-sim-machines.sh` fails when a file's digest differs from the pin, until the shim is re-reviewed and the pin updated. |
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

- **Helper source is not executed by any machine.** The harness compiles `env/BasicRuntime` and
  `env/BFRuntime` with `javac`; the machine models them as shims. Their source is string constants in
  `lang-aot/tests/lang_matrix.rs` and `op_conformance.rs`; M3 moves each to one file that both
  harnesses include, so that SM26a has one thing to pin.
- Likewise `twig-aot/runtime/twig_runtime.c`, `dynval_runtime.c` and the Rust `gc-core-capi` are
  **not** tested by `sim/llvm`, only the calls into them.
- So these are covered only by `real/java` and `real/clang`, which the main-only job must run
  (SM50a). They are a ratcheted gap in §10.1.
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
| SM29 | Its memory is a set of allocations with bounds, liveness and per-byte initialised and poison marks. The table of SM29a is committed as data in the machine crate. An instruction, flag, attribute or intrinsic not in it is `Unmodelled`. Every condition marked UB or poison in it is detected. |
| SM29a | In the table below, **UB** faults at once. **Poison** (and an uninitialised load, treated as poison) propagates, and faults when used as a pointer, a divisor, a call argument, a branch condition or a return value, or when stored and then observed by one of those or by output. This is stricter than LLVM, which permits some of these uses. |
| SM30 | The allocator shim does not collect. The machine reports reaching its memory ceiling as a typed `Limit`, never as `Unmodelled`, and the ending says whether the charge that failed was an allocator-shim call (heap) or anything else (a global, a frame, an `alloca`, the machine's own bookkeeping). Only the heap ending is judged here: a column classifies it as `unmodelled` (`detail` `no-gc`), never `pass` and never a back-end failure, unless the oracle also ends at a heap limit, in which case the two agree. Every other memory-ceiling ending is `crash` (§7.2). |

**Emitted by `iir-to-llvm`** (from the string literals of `lib.rs` and `lang83_f64.rs`, 2026-12-26).
Conditions are those of the LLVM LangRef entry for each instruction.

| Instruction or flag | UB (fault) or poison |
|---|---|
| `add`, `sub`, `mul` (no `nsw`/`nuw`) | none; they wrap |
| `udiv`, `urem` | divisor zero: UB; poison divisor: UB |
| `sdiv`, `srem` | divisor zero: UB; `MIN` by `-1`: UB; poison divisor: UB |
| `shl`, `lshr`, `ashr` | shift amount at or above the width: poison |
| `and`, `or`, `xor`, `trunc`, `zext`, `sext`, `bitcast`, `ptrtoint` | none; poison operands give poison |
| `fadd`, `fsub`, `fmul`, `fdiv`, `frem`, `fneg` (no fast-math flags) | none; IEEE results, including NaN and infinity |
| `icmp` `eq ne slt sle sgt sge ult ule ugt uge`; `fcmp` `oeq one olt ole ogt oge` | none; poison operands give poison. The machine gives `one` its LLVM meaning (ordered). The back end lowers float `ne` to `fcmp one`, so NaN `!=` NaN is false: a known back-end defect, #23613 |
| `sitofp` | none |
| `fptosi` | NaN, infinity or a value outside the result type: poison |
| `inttoptr` | the address is not inside a live allocation: fault when the pointer is used (see below) |
| `alloca` | contents uninitialised; exhausting the frame limit is a `Limit` |
| `load`, `store` (no `align` printed, so the type's ABI alignment) | null, out of bounds, dead or misaligned address: UB; store to a `constant`: UB |
| `getelementptr` | none; the address arithmetic wraps |
| `getelementptr inbounds` | base or result outside the allocation (one past the end is allowed), or signed offset overflow: poison |
| `select` | poison condition gives poison; only the chosen arm matters |
| `phi` | takes the value of the edge used |
| `extractvalue` | none |
| `br` | poison condition: UB |
| `ret` | poison value: fault (SM29a) |
| `call` | signature mismatch: load error; poison argument: fault (SM29a) |
| `unreachable` reached | UB |
| `noreturn` (on `abort`, `@__iir_trap`) | the function returns: UB |
| `llvm.s{add,sub,mul}.with.overflow.i64` | none |
| `llvm.{sqrt,sin,cos,log,exp,floor,trunc}.f64` | none; a domain error gives NaN or infinity |
| `llvm.trap` | ends the run as SM19 says |
| `linkonce_odr`, `internal`, `private`, `unnamed_addr`, `constant`, `global`, `appending` (`llvm.global_ctors`) | linkage and storage forms; the constructor runs before `main` (Windows and MinGW triples only, so never in the pinned text, SM03a) |
| `align 8` (only on the `private unnamed_addr constant` string-literal globals) | the object's address is a multiple of 8; no UB of its own. `align` anywhere else is `Unmodelled` |
| `define` and `declare` with no linkage word (external); `...` on `declare`d and called `printf` | external symbol; a variadic call whose arguments do not match the format is UB |
| `; ModuleID` comment, `target triple` | the comment has no meaning; any triple but the pinned one is a load error (SM03a) |
| types `i1`, `i8`, `i32`, `i64`, `double`, `ptr`, `void`, `[N x T]`, `{ T, U }`; constants: decimal, `0x` plus 16 hex digits (`double`), `0.000000e+00`, `c"…"`, `null`, aggregate initialisers | used for operands, `alloca` and globals; no UB of their own |

**Not emitted today**, so `Unmodelled` until the row moves up: `nsw`, `nuw` (poison on signed or
unsigned overflow); `exact` (poison when a non-zero remainder or a one bit is discarded); fast-math
flags (`nnan`, `ninf`: poison on NaN or infinity; `nsz`, `arcp`, `contract`, `afn`, `reassoc` permit
differing results); literal `undef` and `poison`; `uitofp`, `fptoui`, `fpext`, `fptrunc`, `switch`,
`freeze`. The words `exact` and `contract` occur only in comments today.

**`inttoptr` is weaker than LLVM.** LLVM tracks provenance: a pointer made from an integer may only
access an object whose address was exposed, and analyses may assume so. The machine checks only that
the address is inside a live allocation. It can pass IR that a real optimiser may miscompile.
`real/clang` is the check on that, and only for the inputs run.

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
| SM34 | Back ends outside LANG109's AOT scope are listed in its NJ22 table (§9.2). As LANG109 read the sources: RV32, Z80, 8086, **8080**, 4004, 8051, 6502, 68000, MIPS, SPARC V8 and ARM1 have execution tests, some very small; 8008, ARMv7 and IBM 704 have **none**; **GE-225** output cannot run on `ge225-simulator`, which does not execute the encoder's pseudo-opcodes. Under this spec each target with an execution test also gets an oracle comparison over the programs it accepts. The rest are gaps in §10.1 until LANG109 S5 and S6 land. |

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
| CLR, encoded bodies (non-shipping, §7.3) | `sim/clr-encoded` | none |
| BEAM | `sim/beam` | `real/erl` |
| LLVM | `sim/llvm` | `real/clang` |
| native | `native-jit/<target>`, `native-aot/<target>` (NJ44) | hardware results in the main-only report (NJ44) |

### 7.2 Classes

LANG107's classes are reused. One is added.

| Class | Meaning |
|---|---|
| `unmodelled` | the machine refused a form, shim or behaviour it does not model, or a column classifies a heap ending as `no-gc` (SM30). `detail` names it from a closed vocabulary. It is not a pass and not a back-end failure. It carries an issue. |

**One event, two class names.** A simulator or machine refusing what it does not model is
`not-reached` on `native-jit/` and `native-aot/` columns (NJ20, NJ44) and `unmodelled` on `sim/`
columns. `not-reached` also covers "diagnostics do not show native code ran", which on `sim/` columns
does not arise (`jit`'s case is `partial-jit` or `interpreted`).

| Machine result | Cell class |
|---|---|
| `LoadError` | `compile-error`, `detail` = `load-rejected:<code>` |
| `Unmodelled` | `unmodelled` |
| trap through the emitted mechanism | compared with the oracle (`pass` or `wrong-trap-kind`) |
| platform fault or machine fault (SM14, SM19) | `untyped-error` |
| step budget, memory ceiling, frame limit, unless the oracle ends the same way | `crash`, `detail` = the limit (except a heap ending, SM30) |

A program whose expected ending a compiled column cannot produce (for example `out-of-fuel`) is
`refused-ok` from that column's limit table (LANG108), as today. Native columns keep NJ44's
`not-reached`.

| ID | Rule |
|---|---|
| SM41 | A skip never counts as a pass. A ledger harness records a missing real toolchain as `not-run (tool missing: X)` and MUST NOT return early and report success. A `sim/` column has no tool to be missing and MUST NOT be `not-run`. |
| SM41a | Existing `BUILD` tests that skip when a tool is missing (`clr_real_*`, the `llvm_*` tests and others) return successfully, because libtest has no runtime skip. Each skip site MUST report `not-run (tool missing: X): <test>` through one helper that writes straight to standard error (`std::io::stderr().write_all`, not `eprintln!`, which test capture swallows on a passing test). **Test:** a parent test runs its own test binary as a child process, capture on (no `--nocapture`), filtered to a test that calls the helper for a tool that does not exist; the child MUST pass and its standard error MUST contain the line. **Negative control:** the same run with a sabotaged reporter that uses `eprintln!` MUST make the parent's assertion fail. A green `BUILD` run is **never** evidence for a real column: no ledger cell, milestone or claim cites it. Only the ledger run of SM50a is evidence. |
| SM42 | A full-width channel is required: a machine returns the entry value at its declared width. `pass-8bit` is not allowed for a `sim/` column. The JVM harness's injected launcher is not needed: the machine invokes the entry method. |
| SM43 | The ratchet works in both directions (LANG107 §4.5): worse fails, and better fails until recorded. |
| SM44 | If `sim/x` and `real/y` differ on a program, an issue is filed. It is fixed in the back end or in the machine; a machine fix adds a unit test. The sim cell is never edited to copy the real one. |

### 7.3 Evidence label

Every `sim/` cell carries `evidence`: `sim-checked`, `sim-checked:spec-suite` (`sim/wasm` only) or
`sim-unchecked`, after NJ21 and NJ44 for native cells. It is computed only from the digests of this
run and data in the committed ledger (a `real/` cell that is not run is carried forward, SM44b), not
from which tools the host has, with one exception: while a `real/` cell is stale or `not-run`, a host
that can run the column may compute different evidence from one that cannot, until the refresh is
recorded (SM44d).

| ID | Rule |
|---|---|
| SM44a | A `sim/` cell is `sim-checked` (on `sim/wasm`, `sim-checked:spec-suite`) only if SM20a holds for its back end and machine **and** the column's check below holds. Otherwise it is `sim-unchecked`. The summary shows `pass` counts split by this field. |
| SM44b | **Stale real cells.** A run that does not execute `real/y` keeps the committed `real/y` result byte for byte, old digest included. If that digest differs from this run's `sim/x` digest, the `real/y` cell is **stale**: the run derives `"stale": true` on it (never set by hand, absent otherwise) and `sim/x` is `sim-unchecked`. The summary splits each `real/` column's `pass` count into fresh and stale. A PR may commit this change: SM43's "worse" and "better" order result classes, and neither `stale` nor `evidence` is a class. It is recorded like any other change (LANG107 §4.5). |
| SM44c | **Staleness is bounded.** Each stale cell carries `refresh_issue`, the number of the open issue that will refresh it (one issue may cover many cells); a stale cell without one fails the check. The author of the change that made the cells stale files it. The main-only job fails if a cell has been stale on `main` for more than `STALE_LIMIT_DAYS`, default 7, set in one committed place, `code/scripts/iir-sim-machines.sh`. Age is the committer date of the tested `main` commit minus that of the first `main` commit in the unbroken run whose ledger marks the cell stale, so it needs `main`'s history and no clock. |
| SM44d | **Refresh.** A refresh is a stale or `not-run` `real/` cell now run, whose digest equals this run's `sim/x` digest (SM03) and whose class is unchanged, or was `not-run` and is now `pass`. It includes the removal of `stale` and `refresh_issue` and the `evidence` that follows. "Class" means the result class alone (§7.2): a changed `detail` or issue list under the same class is still a refresh, and LANG107 §4.5's issue rule still applies. A `not-run` cell that now runs and fails is **not** a refresh: SM43 and SM44 judge it as a regression. A difference from the committed ledger that consists only of refreshes does not fail a run, main-only or local, despite LANG107 §4.5's "equal exactly". A developer with the tools installed (on a host that satisfies SM03a) MAY record the refresh in their own PR, whoever made the cells stale; it counts as a refresh. Any other difference is judged by SM43 and SM44. In the main-only job every `real/` column runs (SM50a). The job never pushes: it publishes its `iir-conformance-results.json` as a report artifact and lists the refreshed cells, and a follow-up commit, in an ordinary PR, records that file. The author of the change that made the cells stale opens it; until then the job lists them on every run. |

| Column | What makes a cell `sim-checked` |
|---|---|
| `sim/jvm`, `sim/clr`, `sim/beam`, `sim/llvm` | the same program's `real/` cell (from this run, else the committed one) is not `not-run`, agrees, and has the same `artifact_sha256` as this run's `sim/` cell |
| `sim/wasm` | labelled `sim-checked:spec-suite`: there is no real column. Every instruction form in the artifact lists the official spec testsuite files that exercise it, and those files have no `fail` and no `not_yet_supported` in the committed baseline of `wasm-conformance` (testsuite pinned at `28864811cf03bdbf880733786148feaba339582d`). This checks instruction execution against expected values we did not write. The label covers instructions only: **the `env.*` shims are not covered by the spec testsuite** and rest on LANG83 expectations (SM26). |
| `sim/clr-encoded` | never. It runs `compile_iir_to_cil_artifact`, which no shipping path calls (only `lang-aot`'s library API and tests). It is always `sim-unchecked`, carries `"ships": false`, and is not evidence for the CLR target. |

**Before the oracle lands.** `iir-semantics` does not exist yet. Until it does, a column is compared
with the program row's hand-written expectation, the row records `"oracle": "expectation"`, and the
result does not satisfy LANG107's pause-lift condition.

## 8. Negative controls

A check that has never failed is not known to work.

| ID | Rule |
|---|---|
| SM45 | Each back end accepts an injected lowering policy whose sound implementation is the default. Sabotaged policies live only in test crates (LANG107 §7.5, CLAUDE.md rule 20; as LANG109 NJ33). Each control MUST turn its `sim/` column red. |
| SM46 | Each machine's arithmetic, control-flow and shim semantics are replaceable by injection, with a sound default. Each sabotaged one is listed in a committed table with the unit test that MUST fail and the corpus case that MUST stop being `pass`. The first rows are `op_conformance` cases: subtraction swaps its operands, case `sub`; a conditional branch is inverted, case `i64_div_floor by zero traps Trap.DivZero`; the integer print shim drops its newline, case `print_i64 writes the value and a newline`. The script fails if a listed case stays `pass`, and the same case then differs from `real/y`. |

| Sabotage | Caught by |
|---|---|
| a back end drops an overflow or divide check | SM37; then outcome or `untyped-error` |
| a back end narrows `i64` to 32 bits | `wrong-result` on an edge case |
| a back end routes an op to a generic helper by name | SM35 |
| a back end mis-states `max_stack` or live X registers | `load-rejected` |
| a back end calls an undeclared library method | `unmodelled` |
| a back end reorders or drops a host call | SM36 |
| a machine instruction returns a wrong value (`lsub` swaps operands) | its unit test; case `sub`; `sim` differs from `real` |
| a machine skips a load check | that check's rejection test (SM23) |
| a machine treats an unknown opcode as a no-op | the unknown-opcode test; the cell must be `unmodelled` |
| a harness skips a `sim/` column | SM41 check |
| a machine crate gains a dependency on its back end | SM20 test |
| a shared crate's table entry is changed | its SM20a transcription test |
| a helper runtime's source changes | the SM26a digest |
| a harness gives `sim/x` and `real/y` different artifacts in one run (for example, substitutes the host triple) | SM03 digest equality |
| a skip site reports with `eprintln!` | SM41a's child-process test |
| a stale cell has no `refresh_issue`, or is older than the limit | SM44c check |

## 9. Where checks run

| ID | Rule |
|---|---|
| SM47 | Where checks run is as NJ00, LANG107 G01 to G05 and LANG108 CK01 to CK06 say. This spec adds no per-PR check beyond the changed package's own `BUILD` tests. |
| SM48 | A machine's unit tests, load-check tests, shim tests and SM20 test run in its own package `BUILD`. A back end's golden and shape tests run in that back end's `BUILD`. |
| SM49 | The existing `op_conformance` and `cil_*` tests in the `lang-aot` `BUILD` MAY execute on the machines, replacing compile-only or lenient arms (D9). No new cross-column test target is added to a `BUILD` (G03). |
| SM50 | The full matrix, the ledger ratchet, the form-coverage gate (SM40), the negative-control sweep, the shim digests (SM26a) and the real-toolchain differentials run through `code/scripts/iir-sim-machines.sh`, locally and in the one main-only reconciliation job (#22957). `lang_matrix` moves there with them (G05). Native checks stay in LANG109's `iir-sim-verify.sh`. |
| SM50a | The main-only job names every configured `real/` column (`real/java`, `real/dotnet`, `real/erl`, `real/clang`, and `real/wasm` if one is added) as must-run (LANG107 §4.5). A `not-run` cell in such a column, or a skipped shim differential, fails that job. It refreshes stale `real/` cells as SM44d says and enforces SM44c's age limit. It MUST run on a host compatible with the pinned triple (SM03a). |

## 10. Rollout

LANG107 §9 pauses new features. This work is validation and simulator work, so it is not paused (as
LANG109 D11). A back-end defect it finds is a bug fix.

### 10.1 Targets

Gap lists only shrink (SM51); SM52 stops new gaps.

| Target | Machine today | Gap | Milestone | Issue |
|---|---|---|---|---|
| Wasm | `wasm-validator`, `wasm-execution`, `wasm-runtime`; already a conformance column | no step budget (there is a call-depth cap); errors reach the harness as strings; imports not restricted to a list; no shape checks; SM05 is not met (below) | M1 | #23612 |
| CLR | `clr-simulator`: encoded method bodies only, lenient types, panics. `clr-il-machine` (new, D2 amended): textual IL loader, verifier and interpreter | no textual IL loader; no type checker; few shims; no `float64`, `string` calls, fields or exceptions | M2 | #23608 |
| JVM | `jvm-simulator`: about 19 opcodes, `int` only, panics | no class loading, verifier, `invoke*`, `long`, `double`, arrays, objects or host I/O | M3 | #23609 |
| BEAM | none in Rust (the Python `beam-vm-simulator` is tiny) | a new crate: loader, register checker, interpreter, BIF shims | M4 | #23610 |
| LLVM | none | a new crate: parser, checker, interpreter, runtime shims | M5 | #23611 |
| native x86-64, AArch64 | `x86-simulator`, `aarch64-simulator` | LANG109 §9.2 | M6 | x86-64 #22981; AArch64 #22980; simulated OSes #22982 |
| other machine back ends | per LANG109 NJ22 | execution tests; oracle comparison (SM34) | M6 | GE-225 #22984; Brainfuck #23328 |
| `vm`, `jit`, `twig-vm` | themselves | oracle; `IirEngine`; `twig-vm` column (LANG108 slice 13) | with #22814, #22815 | none yet |
| helper runtimes: `env/BasicRuntime`, `env/BFRuntime`, `twig_runtime.c`, `dynval_runtime.c`, `gc-core-capi` | none: shims only | no machine executes their source; checked only by `real/java` and `real/clang` | none planned | none yet |

**Wasm and SM05**, counted in the source on 2026-12-26. `wasm-execution/src` has 28 `unsafe` sites on
27 lines (2 `unsafe fn`, 1 `unsafe impl`, the rest blocks) and depends on `gc-core`, which has many
more. No `wasm-*` crate has `forbid(unsafe_code)`. `wasm-runtime` defines a clock and a random source
over `std::time::{SystemTime, Instant}`, and `wasm-execution` spawns a thread. M1 meets SM05 and
SM05a: the `unsafe` moves to separate crates behind narrow interfaces; the clock, random source and
any thread are injected from the composition root; and `gc-core` is on the UI10 allowlist or the GC
statistics type moves to a safe crate. Miri for those crates runs as LANG107 UI08 says. Until then
M1 is not done.

| ID | Rule |
|---|---|
| SM51 | The table above is committed as data, read by `iir-sim-machines.sh`. A target's gap list may only shrink. A new target lands with its machine (as NJ19). |
| SM52 | From the milestone that completes a target, a back-end change that emits a new instruction form or library call MUST land with the machine support and tests in the same PR. |

**A known gap in SM30.** The `Limit` enum of `llvm-ir-machine` cannot yet tell a heap ending from the
other memory endings, so until `claude/iir-llvm-machine-s2-r3` splits it (for example with
`Limit::Heap`), the implementation records every memory ceiling as `no-gc`; this is a known gap, not a
pass.

### 10.2 Milestones

Each milestone is **done** when all of its row holds, and also: SM05, SM20, SM20a and SM22 pass; its negative
controls (§8) turn red; and every `op_conformance` case the back end accepts has a `sim/` cell that
is `pass` or carries an issue.

| Order | Milestone | Content | Done means |
|---|---|---|---|
| 1 | M1 Wasm, strict | SM05 and SM05a (§10.1); step budget and memory ceiling; typed outcomes; declared imports; ledger columns, `unmodelled`, `evidence` and `not-run` (SM41); shape checks | `sim/wasm` runs every accepted case with the contract of §2; no harness path skips it |
| 2 | M2 CLR | textual IL loader and type checker in a new crate, `clr-il-machine` (D2); typed stack values; `int64`, `float64`, strings, arrays, static fields, `throw`; CLR shims | `sim/clr` executes every accepted case from the same `.il` that `ilasm` gets; `op_conformance` executes CLR; `real/dotnet` agrees or has issues |
| 3 | M3 JVM | own class-file reader; inferring verifier; `invokestatic`/`virtual`/`special`; `long`, `double`; arrays and objects; class loading of every emitted class; shims; one source file per Java helper | `sim/jvm` executes every accepted case on the shipped class bytes; float-digit shims may remain listed gaps |
| 4 | M4 BEAM | new crate `beam-strict-machine`: chunk loader, register and liveness checker, interpreter with 128-bit integers (any wider result is `Unmodelled`, never wrapped; big integers are a later step), closures, `ets` shims | `sim/beam` executes every accepted case; a module with a bad live count is rejected by a test |
| 5 | M5 LLVM | new crate `llvm-ir-machine` (§4); harness change of SM03a (pinned triple, no host-triple substitution, compatibility check) | `sim/llvm` executes every accepted case on a host with no LLVM installed; no-GC cases are listed |
| 6 | M6 native and the rest | LANG109 slices S2, S3, S5, S6; SM34 comparisons | NJ22 table complete; each listed back end has an oracle comparison or a listed gap |

M6 does not wait for M1 to M5: LANG109's slices proceed on their own schedule.

M1 is first because its machine exists, so it fixes the ledger shape and the contract types at the
least cost. Machine crates share the contract through a small crate of types, `iir-machine-contract` (`LoadError`,
`Unmodelled`, `Limits` of the machine, outcome mapping); it holds no decoding or execution.

## 11. Decisions

Each row is a **default chosen in this draft; the owner may override it**. D9 to D11 were settled in
review on 2026-12-26.

| ID | Question | Decision |
|---|---|---|
| D1 | LLVM: interpreter, or `llc` plus ISA simulator? | Interpreter (§4). |
| D2 | CLR: PE loader, method-table loader, or a loader for textual IL? | **Textual IL loader** for `sim/clr`, because `.il` is what ships (SM03). A PE loader would need `ilasm` to produce its input, so the column could be skipped (against SM02). The machine is a new crate, `clr-il-machine`, not an extension of `clr-simulator`: that crate reads encoded bodies from the narrower emitter, holds 32-bit values and panics, so nothing in it meets SM06 or SM20 (amended after the first M2 slice, #23608). The method-table loader `clr-simulator` already has (`load_program`) stays for the encoded path, as `sim/clr-encoded`, and is not evidence for `sim/clr`; it is retired with that path (#23608). What `ilasm` adds (metadata, tokens) is covered only by `real/dotnet`. |
| D3 | Extend the lenient simulators, or write strict ones beside them? | Extend the crates, with a new strict entry point. The panicking APIs stay for their current users until migrated; conformance never uses them. |
| D4 | JVM: check `StackMapTable`? | Not today: the back end emits version 49. Infer (§2.2, SM11). |
| D5 | Model real GC in the machines? | No. Ceilings are typed; LLVM records `no-gc` (SM30). |
| D6 | May a machine reuse a back end's parser or tables? | No codec or execution code (SM20). |
| D7 | Does this change LANG109 D8 (NJ19 excludes bytecode and IR columns)? | No. NJ19 stays a machine-code rule. This spec gives the bytecode and IR columns their own requirement (SM01, SM52). |
| D8 | `unmodelled` versus `not-reached`? | `unmodelled` for bytecode and IR machines, naming what is missing; native columns keep `not-reached`. |
| D9 | May existing `lang-aot` `BUILD` tests execute on the machines? | Yes: `op_conformance` and `cil_*` (SM49). The full matrix, ratchet, negative-control sweep and real-toolchain differentials go to the main-only job and `iir-sim-machines.sh` (SM50). |
| D10 | Is `sim/clr-encoded` evidence? | Only about a non-shipping emitter. It stays, labelled `sim-unchecked` and `"ships": false` (§7.3). |
| D11 | Wasm `unsafe`: move it, or narrow SM05? | Move it behind narrow interfaces (SM05a, §10.1). SM05 is not weakened. |

## 12. Open questions

| ID | Question |
|---|---|
| Q1 | Should a `real/wasm` column exist (Node or `wasmtime`)? It is the only target with no outside check beyond the Wasm spec test suite (`wasm-conformance`). Recommended: yes, later. |
| Q4 | How far to model big-number and float-formatting shims, against moving that work into IIR prelude code, which every machine then executes without a shim? The second is preferred. |
| Q5 | BEAM has no formal specification of its bytecode. Is "OTP's `beam_validator` and loader behaviour at a named release" an acceptable normative source? Recommended: yes, with the release recorded. |

## 13. Risks

1. **Shared misreading.** One author can put the same wrong idea in back end and machine (§1.4).
2. **Shim drift.** A shim can differ from the real library on an input no test uses.
3. **Size.** The JVM and BEAM machines are each a sizeable interpreter. M3 and M4 SHOULD be delivered
   in slices by instruction family, with cells `unmodelled` until a slice lands.
4. **Green by refusal.** Many `unmodelled` cells can look like progress. The summary MUST show their
   count beside `pass`, and the ratchet keeps each one tied to an issue.

## 14. Amendments to other specs

This file does not edit them. They are made when this spec is accepted.

| Spec and section | Amendment |
|---|---|
| LANG107 §4.2 | the `sim/<target>` and `real/<tool>` column names; cell fields `artifact_sha256`, `evidence`, `ships`, `stale` and `refresh_issue` (SM03, §7.3) |
| LANG107 §4.4 | the `unmodelled` class; `compile-error` detail `load-rejected:<code>` (§7.2) |
| LANG107 §4.5 | `unmodelled` cells carry an issue like other failing cells; the must-run `real/` columns (SM50a); a `not-run` result keeps the committed cell; stale `real/` cells, their age limit, and refreshes, main-only or local, as an exception to "equal exactly" (SM44b to SM44d) |
| LANG107 §7.6 | `unmodelled` is a fault-cell outcome for `sim/` columns: a bad outcome that needs an issue, the counterpart of `not-reached` |
| LANG107 §6.4 (UI10) | reviewed one-time allowlist entries, with reasons, for the crates SM05a creates (and `gc-core` if needed) |
