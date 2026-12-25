# LANG109 — A native JIT tier for the IIR pipeline

**Status:** Draft, 2026-12-25. Spec only. No code has landed for it.
**Tracks:** #22951 (native JIT; this spec is its slice NJ-0), #22954 (unsafe isolation), #22890
(performance evidence), #22957 (the main-only reconciliation job), parent #22579.
**Depends on:** [LANG83](LANG83-iir-standard-operation-registry.md) (amendment A1),
[LANG107](LANG107-iir-pipeline-validation.md) (verify stages, typed errors, platform interfaces,
unsafe isolation, fault model), [LANG108](LANG108-iir-universal-target.md) (`IirEngine`, the HL, OP,
CK and PE rules).

Code citations name a file under `code/packages/rust/`. They come from reading the source. Nothing
was run, so every "today" claim is a claim about the code, not a test result.

The words MUST, MUST NOT and MAY are requirements. Rule IDs here are NJ00 onward. "Default" marks a
decision made here that the owner may override (§13).

## 1. Context

### 1.1 Why

The owner asked to "showcase that adding a JIT compiler actually helps" (#22951, #22890).

PE-0 found that today's JIT is a bytecode tier: `GenericCirJit` compiles CIR to a private bytecode
that a Rust loop runs. `aarch64-backend` and `x86_64-backend` emit machine code for AOT only (their
`Backend::run` returns `Null`). `jit-loader-macos::CodePage` runs code only in its own tests.

This spec adds a third tier that runs hot functions as machine code. It changes nothing a program
can observe.

### 1.2 Owner requirements (2026-12-25)

Both are binding. Sections 9 and 10 turn them into rules.

**Verification on our own simulators.** Owner: "make use of the simulators we have built for many of
these instruction architectures (including some ones we might not have built yet and we should build
those) and we should be able to see what the JIT compiler is actually trying to do… and verify that
as well. There is no YOLO."

**Simulated operating systems.** Owner: "You can even build fake versions of Windows, Mac or Linux
if you want and see what the JIT compiler is attempting to do for example and check that."

### 1.3 Where checks run

The owner's standing CI rule (LANG107 G01 to G05, LANG108 CK01 to CK06) applies to all of this spec.

| ID | Rule |
|---|---|
| NJ00 | This spec adds **no** per-PR check. Heavy and repo-wide checks (the simulator matrix, simulated-OS runs, the fuzzer, fault cells, ratchets, Miri, benchmarks) run locally through documented `code/scripts/iir-*.sh` scripts, and in the one main-only reconciliation job (#22957). A check's negative controls run in the same script. A crate's own `BUILD` tests are unaffected. |

| ID | Rule |
|---|---|
| NJ01 | The native tier is private to the `jit-core` engine. It adds nothing to `IirEngine`, `Outcome`, `Host` or the observable contract (LANG108 HL04). Which tier ran a function is unspecified (HL05). |
| NJ02 | The tier consumes only what the engine already holds: a `VerifiedModule<Lowered>` for the JIT column. It never reads `module.language`, front-end names or register-name schemes. |
| NJ03 | Every failure of the tier is a typed refusal or a typed error. A refusal keeps the function in a lower tier with the reason recorded (LANG107 §7.1 "reported fallback"). Never a panic or undefined behaviour. |

## 2. The tier model

| Tier | Runs | Exists |
|---|---|---|
| T0 interpreter | `vm-core` dispatch | yes |
| T1 bytecode | `GenericCirJit` | yes |
| T2 native | backend bytes in `CodeMemory` | new |

**Promotion.** Each function has two engine-private counters: entries, and loop back-edges taken in
T0 and T1. Thresholds are a policy struct with production defaults (a policy may default; a
platform seam may not, PI03), and are perturbed by seed (§11). A function moves to the highest tier
that accepts it. A refused function records its `Refusal` once and is not retried.

**Functions with loops compile before their first run** (default). Eligibility is decided from the
module text, so a hot loop in `main` runs native from its first instruction. The cost is compile
time, which the cold pair measures (§12).

**On-stack replacement: not in v1** (default). OSR rescues a long-running activation that started in
a lower tier. Compile-before-first-run removes that case for every function v1 accepts. OSR is a
later slice (NJ-11), kept cheap by NJ04.

**Deopt: none in v1.** v1 compiles only statically typed code, so it emits no speculative guard. A
native activation ends in one of four ways, and none needs an interpreter frame:

| Exit | What happens |
|---|---|
| return | value in the return register |
| trap | terminal: a typed outcome (§4) |
| budget (fuel, depth) | terminal: a typed budget outcome |
| call to a lower tier | a call-out; the native frame stays live (§3) |

LANG107 §7.1 forbids re-running a function that has had an effect. Nothing in v1 is ever re-run.

| ID | Rule |
|---|---|
| NJ04 | **Home-slot invariant.** At every call, safepoint and (later) guard, each live IIR register is in its frame slot, and a per-function table maps slot to register. Both backends already spill every value. A later allocator must keep the invariant at these points. Deopt and OSR are then a copy between a slot table and an interpreter frame. |
| NJ05 | Counters, thresholds and tier state are readable only through diagnostics (HL05b). |

## 3. Calling convention and frames

Native code uses the platform C ABI the backends already emit (AAPCS64; System V or Microsoft x64),
plus a **JIT ABI** on top.

| Item | Convention |
|---|---|
| context | a pointer to `NativeCtx` in a pinned callee-saved register (x19; r14). Compiled code never writes it. |
| fuel | a pinned callee-saved register (x20; r13), written back to the context at every exit and call-out |
| arguments | integers and bools as 64-bit words in the ABI argument registers; narrow values in canonical form (the A2 range invariant) |
| limits | more parameters than the ABI has argument registers is `Refusal::Limit(Params)` |
| return | x0 / rax |

`NativeCtx` is ordinary data memory: status word, fuel, remaining depth, stack limit, exit stack
pointer, the **function table** and the stub table. Its address fields are opaque `CodeAddr` and
data handles, not Rust pointers. Each `NativeEntry` implementation lays the context out in the
address space its code runs in (host memory, or a simulator's).

**Calls go through the function table** (default). A `call` loads the callee's slot and branches
indirectly. A slot holds the callee's native entry or the call-out stub. Promotion and invalidation
are a data write to one slot. So installed code is never patched, no cross-function relocation
exists, and no branch-range limit applies. A self-recursive call stays a direct `bl` to a local
label, as the backends emit today.

**Entering.** One hand-assembled trampoline per architecture saves callee-saved registers, pins the
context and fuel, records its exit stack pointer, loads arguments and calls. The #22950 fix makes
T0 dispatch reach it for the entry function as well as for `call`.

**Native calling a lower tier.** The call-out stub calls one runtime helper with the context, callee
id and argument array. The helper runs the callee in T0 or T1. If the callee trapped or ran out of
budget, the helper stores that in the status word; the stub tests the word (one branch) and takes
the exit path.

**Leaving on a trap or budget.** The exit stub stores the outcome in the status word, restores the
stack pointer saved by the *innermost* trampoline and returns through it.

| ID | Rule |
|---|---|
| NJ06 | The exit path discards native frames only. No Rust frame is ever skipped: every Rust helper returns normally. No `longjmp`, no unwinding across Rust, no signal handler. |
| NJ07 | **Depth.** One depth counter is shared by all tiers. A native prologue decrements it and exits with `CallDepthExceeded` at zero; the epilogue restores it. |
| NJ08 | **Machine stack.** The prologue also compares the stack pointer with the context's limit. Crossing it is a run-time typed refusal (`Limit(NativeStack)`, LANG108 §4.3), never a crash. The composition root supplies the bound (`StackBounds`, #22852). |
| NJ09 | **Fuel.** Compiled code charges at the end of each basic block: one subtract and one untaken branch. The charge is the block's portable-instruction count where lowering knows it, else 1. |
| NJ10 | Native code never charges **more** than the oracle, and at least 1 on every back-edge and call. So a program that finishes within its fuel in the oracle finishes natively, and one that never finishes always ends `OutOfFuel`. Charging at block end keeps this true on a path that traps mid-block. |

## 4. Integer semantics in native code

The tier implements LANG83 A1 from its first version. It never emits the legacy wrapping `add`.

| Op | Lowering |
|---|---|
| `add sub neg` at `i64` | flag-setting instruction, then branch-on-overflow to a cold trap stub |
| `mul` at `i64` | arm64: `mul` + `smulh`, compare with the sign; x86-64: `imul` + `jo` |
| checked ops at N < 64 | compute in 64 bits; trap on 64-bit overflow **or** a result outside `T` |
| `div` | explicit zero test → `Trap.DivZero`; explicit `MIN / -1` and range test → `Trap.Overflow`. The hardware divide never sees a faulting input, so no `SIGFPE` can occur. |
| `mod` | zero test → `Trap.DivZero`; divisor −1 yields 0 without dividing |
| `shl shr int_shl_wrap` | one unsigned compare `amt >u N-1` → `Trap.Overflow`; `shl` also checks the result |
| `int_*_wrap` | the plain instruction, then mask (unsigned) or sign-extend (signed) to N |
| `i64_*_overflows` | the same detection, stored as a `bool` |

Both backends already have the `i64_*_ovf` and `i64_div_floor` shapes. They call `__twig_trap`
through an external relocation; the JIT form branches to a stub instead.

**How a trap becomes an `Outcome`.** Each function has one cold stub per trap kind it can raise.
The stub loads the kind and jumps to the shared exit stub (§3), which records the kind and return
address in the context. `NativeEntry::enter` (§6) returns `NativeExit::Trapped(kind)`; the engine
builds its layer error; the `IirEngine` adapter maps it to `Ending::Trapped(kind)`. Output written
before the trap already went through `Host` in a call-out, so the prefix rule (I05) holds. A site
table maps the return address to an IIR `Location`, for diagnostics only (E8).

## 5. GC: a staged path

| Stage | Native code may | Rule |
|---|---|---|
| G0 (v1) | hold integers, bools and (NJ-9) `f64` only | heap ops and `ref<…>`, `any`, `str`, `symbol`, `closure` types are `Refusal::UnsupportedOp` / `UnsupportedType`; the function stays in T0 or T1 |
| G1 | use the byte tape and linear memory | base and length in the context, reloaded after every call-out, bounds-checked → `Trap.Bounds` |
| G2 | hold references | precise stack maps, moving-collector safe |

| ID | Rule |
|---|---|
| NJ11 | **G0 frames are root-free.** A native frame holds no heap reference, so a collection run by an interpreted callee is correct without scanning native frames, moving collector included. |
| NJ12 | G2 reuses `compile_function_with_globals_and_stackmap`, `StackMapRecord`, `frame_root_slots` and the `safepoint` op. A collection can start only inside a call-out; by NJ04 every reference is then in its home slot and is reloaded afterwards. G2 lands only with the `GcSchedule` perturbation "collect at every safepoint" in the ledger. |

## 6. Unsafe code: isolated, behind interfaces, faultable (owner rule)

Owner (#22954): "unsafe code is kept away from safe code in their own crates. I assume JIT
compilation requires unsafe code. But even the unsafe code should remain behind interfaces and we
should be able to inject faults and other things into that interface so that the code that relies on
the unsafe code is designed to handle all the faults from the beginning."

LANG107 §6.4 (UI01 to UI12) is the general rule. This section applies it to the native tier.

| ID | Rule |
|---|---|
| NJ13 | **Isolated crates.** `unsafe` appears only in the crates of the table below. `jit-core`, the tier, its policy, the code generators, encoders and the engine adapter are `#![forbid(unsafe_code)]`. A manifest test lists the crates allowed to contain `unsafe`; the list is shrink-only. |
| NJ14 | **One narrow interface per unsafe crate.** Consumers call safe methods. A trait is an `unsafe trait` only where the obligation sits with the implementor, and its safety contract is written in the trait's documentation. |
| NJ15 | **Injected, no default.** The composition root constructs the implementations and passes them in (PI03, PI04). With none passed, the engine has no T2 and records `Refusal::NoNativeSupport`. |
| NJ16 | **Fault fake from day one.** The tier is developed and tested against the fault fakes before any real implementation is wired. Every fault ends in a typed fallback to a lower tier, with the reason recorded, or a typed error. |

| Crate | Contains | Interface |
|---|---|---|
| `code-memory` | the traits and typed errors; no `unsafe` block | `unsafe trait CodeMemory`, `unsafe trait NativeEntry` |
| `code-memory-linux`, `jit-loader-macos` (Windows later) | map, W^X toggle, icache flush, unmap | implement `CodeMemory` |
| `native-entry-aarch64`, `native-entry-x86_64` | the call from Rust into generated code; the `extern "C"` helpers generated code calls back | implement `NativeEntry` |
| `native-code-seal` | the single assertion that backend output obeys the JIT ABI | `seal(BackendOutput) -> Result<SealedCode, SealError>` |
| `code-memory-testkit` (dev-dependency only, PI08) | `unsafe impl` that only fails or delegates (PI12) | `FailNth<M>`, `ScriptedEntry<E>` |
| `sim-os-testkit` (dev-dependency only) | `unsafe impl` of the traits over a simulator; no `unsafe` block; never touches host executable memory | the OS profiles of §10 |

```rust
/// An address in whatever space the implementation runs code in: a host pointer value for a
/// real OS, a simulated address for a simulated one. Callers never dereference it.
pub struct CodeAddr(u64);
// `CodeRegion` and `Reservation` hold a `CodeAddr` and a length, never a `*const u8`,
// so a simulator can implement the traits.

pub unsafe trait CodeMemory {
    /// Address space for `len` bytes, not executable. The base address is final.
    fn reserve(&mut self, len: usize) -> Result<Reservation, CodeMemoryError>;
    /// Write, make read+execute, flush the icache over exactly the written range.
    fn commit(&mut self, r: Reservation, code: &SealedCode) -> Result<CodeRegion, CodeMemoryError>;
    /// Unmap. Refused with `InUse` while an activation is inside the region.
    fn release(&mut self, region: CodeRegion) -> Result<(), CodeMemoryError>;
}
pub unsafe trait NativeEntry {
    fn enter(&mut self, region: &CodeRegion, entry: EntryId, ctx: &mut NativeCtx,
             args: &[u64], callouts: &mut dyn CallOut) -> Result<NativeExit, EntryError>;
}
pub enum NativeExit { Returned(u64), Trapped(TrapKind), OutOfFuel, CallDepthExceeded, StackLimit }
```

**Safety contracts.**

- `CodeMemory` implementor: no thread ever sees a region both writable and executable (W^X);
  `commit` is the only write and always flushes, on every architecture, even where the flush is a
  no-op (#22843); a `CodeRegion` stays mapped and unchanged until `release` succeeds; a failed call
  leaves nothing mapped that the caller does not own.
- `NativeEntry` implementor: preserves the Rust caller's registers and stack; skips no Rust frame
  (NJ06); runs `CallOut` only as an ordinary call; counts activations per region.
- `native-code-seal` is the trust root. `SealedCode` has a private constructor. `seal` accepts only
  a `BackendOutput` (private constructor in the backend crates, built from a
  `VerifiedModule<Lowered>`), and checks it before asserting: no unresolved relocation
  (`SealError::UnresolvedReloc { symbol }`, the #22944 failure), every branch target inside the
  region, frame size within the published limit. What it cannot check, and therefore assumes, is
  that the in-repo backends emit code obeying the JIT ABI. §9 to §11 are the evidence for that
  assumption.
- Committed code is immutable; v1 has no patch operation. All late binding is data (§3).

**Typed errors** (closed enums, no strings, no panics, PI07): `CodeMemoryError` =
`Exhausted { requested, quota }`, `MapFailed { os_code }`, `ProtectFailed { os_code }`,
`FlushFailed`, `ReleaseFailed { os_code }`, `InUse`, `TooLarge { len, max }`. `EntryError` =
`UnknownEntry`, `RegionReleased`, `HostArchMismatch`.

**Capability.** "Executable memory" is its own category in `required_capabilities.json`. The grant
is a byte quota of anonymous memory: no file mapping, no path, no other `ffi` authority (CLAUDE.md
rules 17 to 19). The hand-written traits are recorded as a generation gap.

**Fault fakes.** `FailNth<M: CodeMemory>` fails the Nth `reserve` (map), the Nth `commit` with
`ProtectFailed` or `FlushFailed`, the Nth `release`, or reports `Exhausted` once a byte budget is
spent; otherwise it delegates, and it keeps the accounting I04 reads. `ScriptedEntry<E>` returns a
scripted `NativeExit` (for example entry into a trapping stub) or `EntryError` on the Nth `enter`
without running code, else delegates. With `ScriptedEntry` over no real entry, the whole tier runs
on any host, and under Miri.

Inside each OS crate, the state machine (reserve → write → protect → flush → unmap, with rollback) is
written against a narrow raw-call trait (an `unsafe trait`, one per OS, over `CodeAddr`). The state
machine compiles on every host; only the real system-call implementation is `cfg`-gated (PI02). So
the same state machine runs on the real OS, under Miri, and on the simulated OS of §10.

The three UI ratchets (LANG107 UI10 to UI12) cover every crate in the table, and run through
`code/scripts/iir-ratchets.sh` and the main-only job.

## 7. Code generation route

**Decision: reuse `aarch64-backend` and `x86_64-backend`.** `codegen-core` is a pipeline and
registry wrapper over the same `Backend` trait. It emits nothing, so it is not an alternative.

The backends' `OP_SUPPORT` tables are identical. They cover constants, moves, integer arithmetic,
`div`/`mod`, logic, shifts, compares, branches, returns, `call`, `i64_*_ovf`, floor division,
`trap`, f64 ops, globals, arrays, fields, byte loads and stores, builtins through runtime symbols,
and GC stack maps. That is wider than T1, which refuses `call`, `mod`, logic and shifts.

| Gap | Work |
|---|---|
| calls are relocations (`bl_external`, `call_rel32`) left for a system linker; #22944 returns them unpatched | a `CallMode` parameter: `Reloc` (AOT, unchanged) or `Table` (JIT, §3). Runtime symbols resolve through the stub table. Nothing is left to patch, and `seal` refuses any remainder. |
| plain ops wrap and mask (legacy) | A1 checked lowering in both backends (§4); AOT gains it too |
| AArch64 and x86-64 output cannot all be run on the simulators | the simulator slices of §14 land first (§9) |
| no context, fuel or depth | pinned registers, prologue checks, block-end charges, cold stubs |
| errors are `String` | a typed `BackendError` that maps to `Refusal` |
| no site or slot tables | return address → `Location`; slot → register (NJ04) |
| stack-spill allocation | kept in v1; a register allocator is a later slice |

Estimate: about 900 changed lines across backends and encoders; about 2,000 new safe lines for the
tier; about 900 for the unsafe crates and fakes; plus tests.

## 8. v1 coverage

Integer and bool constants, moves, the three integer families, compares, logic, shifts, branches,
`call`, returns and `trap`, in functions whose signatures are concrete integer or bool types.
Everything else is a typed refusal.

## 9. Verification on our own simulators (owner rule)

Native code is not trusted because it compiled. It is run, instruction by instruction, on the
repository's own ISA simulators, watched, and compared with the oracle.

### 9.1 Rules

| ID | Rule |
|---|---|
| NJ17 | **Executed on our simulators.** Native code from the JIT, and from AOT, is executed on an in-repo ISA simulator. For each program the outcome, trap kind, output bytes and returned values MUST equal the oracle's (LANG107 §3). Running on a real CPU is added evidence, never a substitute. |
| NJ18 | **Traced.** Every simulated run can produce a deterministic trace: per instruction, the address, mnemonic, registers changed and memory accessed; a disassembly of each committed region; the site map back to IIR `Location`; and the tier's decisions (promotion, refusal and its reason). A documented local command prints it for a given program. A failing check saves it. |
| NJ19 | **No simulator, no codegen.** No code generation ships for a machine target (CPU and ABI) that has no in-repo simulator able to run its output. A new target, or a new instruction emitted for an existing one, lands with simulator support and an execution test. If no simulator exists, one is built first. The native tier refuses (`Refusal::NoNativeSupport`) on a target that does not meet this. |
| NJ20 | **Fail closed.** An instruction, host call or memory access the simulator does not model stops the run with a typed error. It is never skipped, and the cell is `not-reached`, never passed. A missing step limit is a defect: every run has one. |
| NJ21 | **The simulator is checked too.** A simulator that disagrees with the architecture can hide a matching code-generator bug. Where a runner has the real CPU, the main-only job runs the same bytes both ways and compares. Elsewhere it compares with an independent in-repo model where one exists (`cpu-lockstep` is the pattern). Such results are labelled "simulated", never "native pass". |
| NJ22 | A committed table maps each machine target to its simulator and execution test. Targets that do not yet meet NJ19 are listed with their gap; that list only shrinks. It is checked by `code/scripts/iir-sim-verify.sh`, locally and in the main-only job. |

NJ19 covers machine-code targets. Bytecode and IR columns (WASM, JVM, CIL, BEAM, LLVM) keep their
LANG107 ledger evidence (default, §13).

### 9.2 Where the simulators stand

From a read of the sources on 2026-12-25. Nothing was run.

| Target (back end) | Simulator | Today | Gap | Slice |
|---|---|---|---|---|
| x86-64 (`x86_64-backend`) | `x86-simulator` | runs back-end output, System V only | no indirect `call`/`jmp` (`FF /2`, `/4`), which the function table (§3) needs; many host calls missing; no Windows x64 ABI; code is held outside data memory, so W^X and icache effects are invisible | S3 |
| AArch64 (`aarch64-backend`) | `aarch64-simulator` | **cannot run back-end output** | no `stp`/`ldp`, which small-frame prologues use; SP is treated as zero in `add`/`sub` immediate; memory and fetch are big-endian while the encoder emits little-endian; `adr`/`adrp` appear absent; no host-call hook; no permissions; no FP | S2 |
| Intel 8008, ARMv7, IBM 704 | `intel8008-simulator`, `arm7tdmi-simulator`, `ibm704-simulator` | likely to run | no execution test | S5 |
| GE-225 (`ge225-backend`) | `ge225-simulator` | **cannot run it** | the encoder emits pseudo-opcodes the simulator does not execute | S6 |
| RV32, Z80, 8086, 8080, 4004, 8051, 6502, 68000, MIPS, SPARC V8, ARM1 | matching crates | execution tests exist, some very small | recorded in the NJ22 table | S5 |

Until S2 lands, arm64 native code is verified only on real arm64 hardware, and does not meet NJ19.
Until S3 covers the Microsoft x64 ABI, there is no native tier on Windows x64.

The simulator fixes are bug fixes and validation work. A bug such as the SP case MUST also be checked
in any reference model that shares it, because a differential test between them would hide it.

## 10. Simulated operating systems (owner rule)

A simulated OS sits on top of the ISA simulators. It shows what the JIT asks of a platform, holds it
to that platform's rules, and lets any request fail.

### 10.1 Structure

| Layer | Content |
|---|---|
| `sim-address-space` (`#![forbid(unsafe_code)]`) | pages with read, write and execute permissions, a byte quota, every access checked. The simulators fetch, load and store through a small bus trait over it, so permissions are enforced, not only recorded. |
| `sim-os-testkit` (dev-dependency only) | one profile per OS; the raw-call traits of §6 and the platform interfaces over that address space; `NativeEntry` that runs a region on an ISA simulator and dispatches host stubs to the injected `CallOut`; the event log and checks |

| ID | Rule |
|---|---|
| NJ23 | **Same interfaces as the real OS.** A simulated OS implements the narrow platform interfaces: `CodeMemory` (map, protect or W^X toggle, icache flush, unmap), `StackBounds`, the clock and program output. One trait per facility; no `Platform` object (PI05). The real OS crates' state machines run unchanged on its raw-call layer. |
| NJ24 | **Real rules.** Each profile enforces its OS's rules (§10.2). Breaking one is a fault in the simulated run, not a log line. |
| NJ25 | **Everything is recorded.** Every platform call the JIT makes goes into an ordered log (`sequence, seam, arguments, result`), with the seam a closed enum. The log is deterministic bytes, so it can be golden-tested. |
| NJ26 | **Fault-injectable.** Every call can be failed (`FailNth`, and LANG107 §7.3 fault plans). |

### 10.2 Profiles

| Profile | Map | Make executable | Flush | Unmap | Rules enforced |
|---|---|---|---|---|---|
| Linux x86-64 | `mmap` RW | `mprotect` RX | required by the `CodeMemory` contract, though the CPU is coherent | `munmap` | W^X; System V |
| Linux arm64 | `mmap` RW | `mprotect` RX | clean data cache, invalidate icache | `munmap` | W^X; stale icache until flushed; AAPCS64 |
| macOS arm64 | `mmap` with `MAP_JIT` | per-thread `pthread_jit_write_protect_np` | `sys_icache_invalidate` | `munmap` | `MAP_JIT` required for JIT pages; each thread sees a page as writable or executable, never both; stale icache until flushed; Apple ABI variations |
| Windows x64 (later) | `VirtualAlloc` RW | `VirtualProtect` RX | `FlushInstructionCache` | `VirtualFree` | W^X; Microsoft x64 shadow space; stack probes through guard pages |

"Stale icache" is modelled: an arm64 profile fetches from the bytes as they were at the last flush,
and records a violation when a page written since then is executed. A missing flush therefore fails.

### 10.3 Checks on every simulated JIT run

| ID | The run MUST show |
|---|---|
| NJ27 | **No W+X page, ever**: no page is writable and executable at once for any thread. |
| NJ28 | **A flush before every execute after a write**, covering the written range, on every profile. |
| NJ29 | **Every map paired with an unmap.** No region is left at drop (I04). |
| NJ30 | **No call outside the declared capability** (§6): only anonymous memory within its byte quota, no file mapping, no path, no other host call than the registered stubs. Generated code contains no `syscall` or `svc` and does not branch outside committed regions and registered stubs. |
| NJ31 | No access outside mapped pages; the stack pointer stays within `StackBounds` above a guard page and is aligned at calls; callee-saved registers are restored; the context register is not written. |

A simulated OS proves behaviour against **our model** of the ISA and the OS. It does not cover real
icache timing, weak memory ordering, signals or Apple entitlement rules. Those cells are reported as
not covered. `capability-runtime-conformance`, which traces real Linux system calls, is an
independent check that the real Linux implementation makes only the declared calls.

## 11. Correctness evidence

The native tier is one more configuration of the `jit-core` engine behind `IirEngine`.

| Evidence | Content |
|---|---|
| swap drill (HL10) | add `jit-core` with "native for every function that compiles" |
| perturbation (HL07) | the "JIT" row becomes "tier": T0 only; T1 eager; T2 eager; default thresholds; thresholds and a per-function tier cap drawn from the seed |
| translation validation | the oracle's outcome equals the native configuration's on the corpus and on generated programs (#22816). A cell counts only if diagnostics show native code ran; otherwise it is `not-reached`. |
| fuel | limits drawn from the seed; NJ10 is checked as "the oracle returned, so native returned" |

**Verifying the unsafe crates, and what replaces Miri for generated code.**

1. **Miri, where it can run:** each OS crate's map/protect state machine over its mock or simulated
   OS layer; `code-memory-testkit`; `sim-os-testkit`; and the whole safe tier over `ScriptedEntry`.
2. **A differential fuzzer, tier against oracle.** The #22816 generator restricted to §8's ops, with
   operands biased to edges (`MIN`, `MAX`, −1, 0, each width's bounds, shift amounts N−1 and N).
   Each program runs under T0, T1, T2 and the oracle; outcomes must be equal.
3. **Simulated execution (§9, §10).** The same bytes run on the in-repo simulators on any host, so,
   once S2 and S3 land, arm64 output is checked on an x86-64 machine and the reverse.
4. **A security review of each unsafe crate on its own**, repeated when it changes, against its
   written contract (UI09).
5. **Negative controls** that MUST turn the ledger red. They are injected as lowering or platform
   policies by the test harness, never by patching (LANG107 §7.5):

| Sabotage | Caught by |
|---|---|
| a lowering drops an overflow check | outcome differs from the oracle |
| a lowering drops the fuel charge | `hang`, at the step limit |
| a lowering skips the depth check | outcome differs, or the guard page is hit (NJ31) |
| the flush is skipped | NJ28 |
| a page is left writable while executable | NJ27 |
| `release` is skipped | NJ29 |
| a function-table slot is published before `commit` | I03 |

**Fault cells** (F05, plus F04 inside native code):

| Fault | Graceful outcome | Invariant |
|---|---|---|
| Nth `reserve` fails; byte budget exhausted | reported fallback, `Refusal::CodeMemory(code)`; result equals the oracle's | I03 |
| Nth `commit` fails in protect or flush | the same; the reservation is released | I03, I04 |
| `release` fails or is `InUse` | typed error in diagnostics; the engine stays usable | I04, I06 |
| `seal` or the backend refuses part-way | reported fallback | I03 |
| `enter` fails before running | reported fallback: nothing has run, so the lower tier runs the call | I05 |
| scripted trap exit; fuel expiry, alone or nested native → interpreter → native | the typed outcome; no frame left | I02 |

For I03, a function-table slot is written only after `commit` succeeds. Further controls: drop the
refusal reason; retry a call after `enter` reported an effect. The fault plans run through
`code/scripts/iir-faults.sh` and the main-only job.

## 12. Performance evidence

LANG108 §16 applies unchanged. This spec adds only the tier split. A simulated run is never
performance evidence.

- **Diagnostics** (engine-private, versioned): per function, `tier`, `native_entries`,
  `bytecode_entries`, `interpreted_entries`, `compile_time_ns` per tier (generation, seal and
  install), `code_bytes`, `refusal`. A native prologue always increments its counter, so measured
  code is production code and no benchmark mode exists (PE20).
- **Proof that native code ran.** PE10 and PE11 are read per tier: a native sample is proven when
  every entered function has `native_entries > 0` and no bytecode or interpreted entry in the
  region. Otherwise the verdict is `not-jitted` (PE12), reported with the refusal reasons.
- **Pairs.** Interpreter against native (PE05, PE06), and a new pair, bytecode against native.
  Summaries label columns "bytecode JIT" and "native JIT (arch)", never a bare "JIT".
- **Break-even.** The cold ladder (PE17, PE18) includes compile and install time. Because loops
  compile before first run, a short program can be *slower* natively; that is shown, not hidden.
- **Expectation, not a gate:** proven on the integer loop, `fib` and call-heavy workloads. Dynamic,
  string and byte-tape workloads stay `not-jitted` until later slices.

## 13. Decisions

Rules marked "owner" come from the owner. Each row below is a **default; the owner may override** it.

| ID | Question | Decision |
|---|---|---|
| D1 | Should any shipped program enable the native tier? | **Default, owner may override:** no. The native tier is enabled only for benchmark and test composition roots. |
| D2 | Compile functions with loops before their first run? | Yes (§2). |
| D3 | On-stack replacement in v1? | No (§2). |
| D4 | How are calls bound? | Through a function table (§3). |
| D5 | Ship v1 with stack-spill code, even if the gain over T1 is modest? | Yes; publish what the pair shows, then decide on NJ-13. |
| D6 | Judge for integer overflow while `vm-core` still wraps (#22826)? | The oracle. VM-against-native divergences link to #22826. |
| D7 | Deep mixed-tier recursion can hit the machine stack before `max_call_depth`. | A typed run-time refusal (NJ08). The alternative is a dedicated native stack. |
| D8 | Does NJ19 cover bytecode and IR columns? | No. It covers machine-code targets; the others keep their LANG107 ledger evidence. |
| D9 | GE-225: retarget the encoder, or relabel its output as a pseudo-ISA? | Retarget to the real opcodes the simulator executes. |

## 14. Slices

In order. All sit under #22951; "to be filed" marks a slice with no issue of its own. This table
replaces the slice list in #22951.

| Order | Slice | Content | Issue | Blocked by |
|---|---|---|---|---|
| 0 | NJ-0 | this spec | #22951 | none |
| 1 | S1 | `code-memory` traits, `CodeAddr` and typed errors; `code-memory-testkit` (`FailNth`, `ScriptedEntry`) | #22850 | #22842 |
| 2 | S2 | `sim-address-space`; `aarch64-simulator`: SP fix, `stp`/`ldp`, `adr`/`adrp`, little-endian mode, host-call hook; a harness for back-end output; a language matrix on it | to be filed | none |
| 3 | S3 | `x86-simulator`: `FF /2` and `/4`, injected host calls, permissioned code memory, ABI parameter (System V, Microsoft x64) | to be filed | S2 (address space) |
| 4 | S4 | simulated OS profiles (Linux, macOS; Windows with NJ-14): `sim-os-testkit`, event log, NJ27 to NJ31 and their controls | to be filed | S1, S2, S3 |
| 5 | S5 | missing execution tests (8008, ARMv7, IBM 704); the NJ22 table and `iir-sim-verify.sh` | to be filed | none |
| 6 | S6 | GE-225: the back end emits opcodes the simulator executes; execution test | to be filed | S5 |
| 7 | NJ-1a | `jit-loader-macos` behind the trait; the unsafe-crate manifest test | #22850 | S1, #22843 |
| 8 | NJ-1b | `code-memory-linux` (x86-64, arm64), run on the simulated OS and under Miri | to be filed | NJ-1a, S4 |
| 9 | NJ-2 | back ends: typed `BackendError`; A1 checked lowering; `native-code-seal` and its refusal of unresolved relocations | to be filed (uses #22944) | #22812 |
| 10 | NJ-3 | back ends: JIT ABI (`CallMode::Table`, pinned registers, depth, fuel, stubs, tables), verified on the simulators | to be filed | NJ-2, S2, S3 |
| 11 | NJ-4 | the safe tier in `jit-core`, built and tested against `ScriptedEntry`, `FailNth` and the simulated OS only | to be filed | NJ-3, S4, #22950, #22839 |
| 12 | NJ-5 | `native-entry-*` crates; first real native execution; security review of every unsafe crate | to be filed | NJ-1b, NJ-4 |
| 13 | NJ-6 | tier policy, counters, tier diagnostics | to be filed | NJ-5 |
| 14 | NJ-7 | fault-plan cells for `CodeReserve`, `CodeCommit`, `CodeRelease`, `CodeSeal`, `NativeEnter`, with negative controls | #22819, #22820, #22821 | NJ-4 |
| 15 | NJ-8 | swap drill, tier perturbation, differential fuzzer | to be filed | NJ-6, #22859, #22814, #22816 |
| 16 | NJ-9 | benchmarks gain the native column; `f64` (simulator FP first, NJ19) | #22890 | NJ-6 |
| later | NJ-10 to NJ-14 | byte tape and linear memory (G1); guards, deopt, OSR; references (G2); register allocator; Windows | to be filed | NJ-8 |

**Pause (LANG107 §9).** S1 to S6 are platform-interface and validation work, NJ-1a is migration, and
NJ-2's A1 work is an owner-decided amendment; none is paused. The rest is a new feature and starts
after the pause lifts.

## 15. Risks

1. **The win over T1 may be modest.** Stack-spill code does a load, an operation and a store per
   IIR op (D5).
2. **The trust root is an assumption.** `seal` cannot prove the back ends correct. The evidence is
   §9 to §11; a back-end bug in generated code is still memory-unsafe. This is in tension with LANG107
   UI03 (a safe function "never relies on who produced a value"): `native-code-seal` is the one place
   that does, and it is recorded on the allowlist as such.
3. **Simulators share our assumptions.** A wrong reading of a manual can be in both the code
   generator and the simulator. NJ21 limits this; it does not remove it.
4. **Runners and threads.** Linux arm64 is covered only by simulation unless a runner exists; such
   cells are labelled. v1 is single-threaded.
