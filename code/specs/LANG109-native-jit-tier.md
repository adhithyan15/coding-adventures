# LANG109 — A native JIT tier for the IIR pipeline

**Status:** Draft, 2026-12-25. Spec only. No code has landed for it.
**Tracks:** #22951 (native JIT; this spec is its slice NJ-0), #22954 (unsafe isolation), #22890
(performance evidence), #22957 (the main-only reconciliation job), parent #22579.
**Depends on:** [LANG83](LANG83-iir-standard-operation-registry.md) (amendments A1 and A2),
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
| NJ00 | This spec adds **no** per-PR check. Heavy and repo-wide checks (the simulator matrix, including S2's language matrix; the NJ13 manifest test; simulated-OS runs; the fuzzer; fault cells; ratchets; Miri; benchmarks) run locally through documented `code/scripts/iir-*.sh` scripts, and in the one main-only reconciliation job (#22957). None of them is wired into a `BUILD` file (LANG107 G03). A check's negative controls run in the same script. A crate's own unit tests in its `BUILD` are unaffected. |

| ID | Rule |
|---|---|
| NJ01 | The native tier is private to the `jit-core` engine. It adds nothing to `IirEngine`, `Outcome`, `Host` or the observable contract (LANG108 HL04). Which tier ran a function is unspecified (HL05). |
| NJ02 | The tier consumes only what the engine already holds: a `VerifiedModule<Lowered>` for the JIT column. It never reads `module.language`, front-end names or register-name schemes. |
| NJ03 | Every failure of the tier is a typed `TierRefusal` or a typed error. A refusal keeps the function in a lower tier with the reason recorded (LANG107 §7.1 "reported fallback"). Never a panic or undefined behaviour. `TierRefusal` is private to the engine: it is not LANG108's `RefusalReason`, it never crosses `IirEngine` and it never becomes `Ending::Refused`. |
| NJ42 | **Front ends and IIR passes cannot name the tier.** No front end and no pass names `CallMode`, a lowering policy or the tier policy. A no-growth ratchet with a baseline of zero counts such names; it runs in `code/scripts/iir-ratchets.sh`, with one planted name as its negative control. |

## 2. The tier model

| Tier | Runs | Exists |
|---|---|---|
| T0 interpreter | `vm-core` dispatch | yes |
| T1 bytecode | `GenericCirJit` | yes |
| T2 native | backend bytes in `CodeMemory` | new |

**Promotion.** Each function has two engine-private counters: entries, and loop back-edges taken in
T0 and T1. Thresholds are a policy struct with production defaults (a policy may default; a
platform seam may not, PI03), and are perturbed by seed (§11). A function moves to the highest tier
that accepts it. A refused function records its `TierRefusal` once and is not retried.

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
| budget (fuel, depth, heap) | terminal: a typed budget outcome. Heap is reached only inside a call-out |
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
| context | a pointer to `NativeCtx` in a reserved register (x19; r14) |
| fuel | a reserved register (x20; r13), written back to the context at every exit and call-out, and **reloaded from it after every call-out**, because the callee spends fuel too |
| reserved registers | x19 and x20, or r14 and r13, are global across all JIT-compiled functions. No compiled function saves, restores or reuses them. Only the trampoline saves and restores them, for its Rust caller. Function bodies never write the context register |
| arguments | integers and bools as 64-bit words in the ABI argument registers; a narrow value is zero- or sign-extended to 64 bits. The callee does not assume it is in range: it checks it unless that is proved (§4, A2 NR2) |
| limits | more parameters than the ABI has argument registers is `TierRefusal::Limit(Params)`; a frame above the published frame limit is `TierRefusal::Limit(Frame)` |
| return | x0 / rax |

`NativeCtx` is **opaque and owned by the entry crate**. It holds a status word, fuel, remaining
depth, the stack limit, the exit stack pointer, the **function table** and the stub table. Each
`NativeEntry` implementation lays it out in the address space its code runs in (host memory, or a
simulator's). Safe code never reads or writes it as memory: it sets budgets and publishes functions
through the methods of §6.

**Calls go through the function table** (default). A `call` loads the callee's slot and branches
indirectly. A slot holds the callee's native entry or the call-out stub. Promotion and invalidation
are a data write to one slot. So installed code is never patched, no cross-function relocation
exists, and no branch-range limit applies. A self-recursive call stays a direct `bl` to a local
label, as the backends emit today.

**Entering.** One trampoline per architecture and ABI saves callee-saved registers, loads the
context and fuel registers, saves the previous exit and native stack pointers, records its own exit
stack pointer (on the Rust stack), moves to the context's native stack pointer (below any suspended
native frames), loads arguments and calls. The #22950 fix makes
T0 dispatch reach it for the entry function as well as for `call`.

**Native calling a lower tier.** The call-out stub saves the native stack pointer in the context,
**switches back to the saved Rust stack**, calls one runtime helper with the context, callee id and
argument array, and returns to the native stack afterwards. So everything the helper reaches (the
interpreter, the injected `Host`, collection, promotion) runs on the Rust stack. The helper runs the callee in T0 or T1. If the callee trapped, ran out of a
budget or failed with a host error, the helper keeps that typed result and sets the status word; the
stub tests the word (one branch) and takes the exit path.

**Leaving on a trap or budget.** The exit stub stores the outcome in the status word, restores the
stack pointer saved by the *innermost* trampoline and returns through it.

| ID | Rule |
|---|---|
| NJ37 | **Trampolines and stubs are generated code.** The trampolines, the call-out stub (with its two stack switches) and the exit stub are emitted as bytes by the safe encoders, sealed like any function, and run and verified on the simulators in NJ-3 (NJ17). No crate hand-assembles them with inline or global assembly. The entry crate keeps only the call into the sealed trampoline and the Rust helper it calls back. |
| NJ36 | **The saved stack pointers nest.** Native code can call the interpreter, which can enter native code again. Each trampoline saves the previous exit stack pointer and native stack pointer and restores both on **every** return path: return, trap and budget. |
| NJ06 | The exit path discards native frames only. No Rust frame is ever skipped: every Rust helper returns normally. No `longjmp`, no unwinding across Rust, no signal handler. |
| NJ07 | **Depth.** One depth counter is shared by all tiers. A native prologue decrements it and exits with `CallDepthExceeded` at zero; the epilogue restores it. |
| NJ08 | **Dedicated native stack.** Native code runs on its own stack with a guard page. Only generated frames are ever on it: the call-out stub leaves it before it calls Rust. The stack is mapped through `NativeStackMemory` (its bounds are reported as `StackBounds`, #22852), with room for `F × max_call_depth + K × R` bytes: `F` is the published frame limit, which `seal` enforces and which is smaller than the guard page; `R` is a fixed constant covering the stub frames of one transition, checked on the simulator (NJ31); `K` bounds the transitions (NJ38). So the depth limit is always hit first, and the observable ending is the oracle's `CallDepthExceeded`. The prologue still checks that the new frame stays above the guard page plus `R`. A failed check is unreachable by construction; if it happens, it is an internal fault (a defect), never a `Refused` and never a crash. **The engine instance owns the stack.** It is mapped before a run starts, reused by later runs that fit, and unmapped when the engine is dropped; a run that needs more gets a new stack and context first. So PE05's steady-state timer never includes a map or unmap. If the size overflows, exceeds the capability quota or cannot be mapped, the tier is off for that run and `TierRefusal::NativeStack { need, quota }` is recorded in diagnostics, never silently. |
| NJ38 | **Bounded nesting.** At most `K` entries from Rust into native code are live at once (default 8), which bounds the nesting on the Rust stack. Past that, an interpreted caller runs the callee in T0 or T1. T0 and T1 MUST use no machine stack per guest call. T0 keeps an explicit frame vector (`vm-core/src/dispatch.rs:2076`); NJ-4 MUST show the same for T1, or fix it. |
| NJ09 | **Fuel.** Compiled code charges at the end of each basic block: one subtract and one untaken branch. The charge is the block's portable-instruction count where lowering knows it, else 1. |
| NJ10 | Native code never charges **more** than the oracle, and at least 1 on every back-edge and call. So a program that finishes within its fuel in the oracle finishes natively, and one that never finishes always ends `OutOfFuel`. Charging at block end keeps this true on a path that traps mid-block. Because native code may charge less, it may also finish where the oracle runs out; §11 defines that comparison. |

## 4. Integer semantics in native code

The tier implements LANG83 A1, and A2's narrow-range invariant, from its first version. It never
emits the legacy wrapping `add`.

| Op | Lowering |
|---|---|
| `add sub neg` at `i64` | flag-setting instruction, then branch-on-overflow to a cold trap stub |
| `mul` at `i64` | arm64: `mul` + `smulh`, compare with the sign; x86-64: `imul` + `jo` |
| checked ops at N < 64 | compute in 64 bits; trap on 64-bit overflow **or** a result outside `T` |
| `div` | explicit zero test → `Trap.DivZero`; explicit `MIN / -1` and range test → `Trap.Overflow`. The hardware divide never sees a faulting input, so no `SIGFPE` can occur. |
| `mod` | zero test → `Trap.DivZero`; divisor −1 yields 0 without dividing; at N < 64, a result outside `T` → `Trap.Overflow` (A2 NR3) |
| `shl shr int_shl_wrap` | one unsigned compare `amt >u N-1` → `Trap.Overflow`; `shl` also checks the result; at N < 64, a `shr` result outside `T` → `Trap.Overflow` (A2 NR3) |
| `int_*_wrap` | the plain instruction, then mask (unsigned) or sign-extend (signed) to N |
| `and or xor not` at N < 64 | the plain instruction, then mask or sign-extend to N (A2 NR2) |
| `mov`, a parameter (entry arguments included) or a `call` result under a narrow type; `ret` in a function with a narrow return type (A2 NR2) | check the value: a non-integer → `Trap.Type`, an integer outside `T` → `Trap.Overflow`. The check is omitted only when the value is proved in range, such as a `mov` from a register type within `T`, or a `call` result whose callee return type equals `T` (checked at `ret`) |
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

The stages G0 to G2 below are this spec's GC stages. They are unrelated to LANG107's rules G01 to
G05 and to LANG108's G1 to G15.

| Stage | Native code may | Rule |
|---|---|---|
| G0 (v1) | hold integers, bools and (NJ-15) `f64` only | heap ops and `ref<…>`, `any`, `str`, `symbol`, `closure` types are `TierRefusal::UnsupportedOp` / `UnsupportedType`; the function stays in T0 or T1 |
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

LANG107 §6.4 (UI01 to UI12) is the general rule, and it applies unchanged. This section applies it
to the native tier.

| ID | Rule |
|---|---|
| NJ13 | **Isolated crates.** `unsafe` appears only in the crates of the table below. `jit-core`, the tier, its policy, the code generators, encoders and the engine adapter are `#![forbid(unsafe_code)]`. The list of crates that may contain `unsafe` is LANG107's UI10 allowlist, not a second list; these crates are entries on it. A manifest test reads it, from a script (NJ00). |
| NJ14 | **One narrow interface per unsafe crate.** Consumers call safe methods, or an `unsafe fn` whose obligation they then carry. A trait is an `unsafe trait` only where the obligation sits with the implementor, and its safety contract is written in the trait's documentation. |
| NJ15 | **Injected, no default.** The composition root constructs the implementations and passes them in (PI03, PI04). With none passed, the engine has no T2 and records `TierRefusal::NoNativeSupport`. |
| NJ16 | **Fault fake from day one.** The tier is developed and tested against the fault fakes before any real implementation is wired. Every fault ends in a typed fallback to a lower tier, with the reason recorded, or a typed error. |
| NJ32 | **Trust is asserted by an `unsafe fn`.** `native-code-seal` exposes `unsafe fn assert_trusted_backend_output`. Only crates on the UI10 allowlist can call it, or the `unsafe fn SealedCode::assume_valid` beneath it. No safe function turns caller-supplied bytes into runnable code. |
| NJ33 | **Sabotaged code cannot run on a host.** A `LoweringPolicy` implementation that drops a check exists only in `sim-os-testkit`, and it produces `SabotagedCode`, a type of `sim-os-testkit`. Only that testkit's simulated entry accepts it. It never converts to `SealedCode`, so no host `CodeMemory` or `NativeEntry` can take it. Negative controls never run on a host. A lexical check in `code/scripts/iir-ratchets.sh` fails if anything but `native-code-seal` calls `SealedCode::assume_valid` outside the test targets of `code-memory` and `code-memory-testkit`, which build fixtures that never run on a host; a planted call is its negative control. |
| NJ45 | **The trusted base includes safe code.** `native-compile` trusts the back ends and encoders it links. UI09's security review and 95% line-coverage floor apply to `native-compile`, to those back ends and to those encoders, although the back ends and encoders are `#![forbid(unsafe_code)]`. |
| NJ34 | **The context is opaque.** A function-table slot is written only by `publish(ctx, &CodeRegion, EntryId)`. A `CodeRegion` comes only from a successful `commit`, so a slot cannot be published before the code is committed: the types do not allow it, and a `compile_fail` doctest records that. |
| NJ35 | **Release is quiescent.** v1 releases a region only when no native activation is live in the engine. `release` first clears every slot that points at the region. A native-to-native call through the table never passes `enter`, so no per-region activation count is relied on. |
| NJ39 | **One thread.** Every tier type that holds a region, a context, a stack or an entry is `!Send` and `!Sync`. The macOS write-protect toggle is per thread. |
| NJ40 | **`EntryError` means nothing ran.** `enter` returns `EntryError` only before any generated instruction runs. After that, every ending is a `NativeExit`. So a lower tier can safely run a call that returned `EntryError`. |

| Crate | Contains | Interface |
|---|---|---|
| `code-memory` | types, traits, typed errors, the per-OS raw-call traits and the `cfg`-free map state machines; no `unsafe` block | `unsafe trait CodeMemory`, `NativeEntry`, `SlotTable`, `NativeStackMemory`; `unsafe fn SealedCode::assume_valid` |
| `code-memory-linux`, `jit-loader-macos` (Windows later) | the real system calls | implement their OS's raw-call trait |
| `native-code-seal` | the single assertion that backend output obeys the JIT ABI, with its mechanical checks; the only production caller of `assume_valid` | `unsafe fn assert_trusted_backend_output(BackendOutput, table_len) -> Result<SealedCode, SealError>` |
| `native-compile` | runs the concrete back ends and encoders on a `VerifiedModule<Lowered>` with the back end's sound `LoweringPolicy` implementation; the only production caller of the assertion | safe `compile(module, function, target)` and `compile_runtime(target)` |
| `native-entry-aarch64`, `native-entry-x86_64` | the call from Rust into the sealed trampoline; the `extern "C"` helper generated code calls back | implement `NativeEntry` |
| `code-memory-testkit` (dev-dependency only, PI08) | `FailNth`, a fault fake that only fails or delegates (PI12); `ScriptedEntry`, a scripted implementation | `FailNth<M>`, `FailNth<E>`, `ScriptedEntry` |
| `sim-os-testkit` (dev-dependency only) | an implementation of the traits over a simulator, not a fault fake; no `unsafe` block; never touches host executable memory | the OS profiles of §10; sabotaged `LoweringPolicy` implementations; `SabotagedCode` |

`ScriptedEntry` and `sim-os-testkit` return results of their own, so they are not fail-or-delegate
fakes in the sense of PI12 and UI06. `FailNth` is that fake, over both `CodeMemory` and
`NativeEntry`. §13 records the LANG107 wording this needs.

```rust
/// An address in whatever space the implementation runs code in: a host pointer value for a
/// real OS, a simulated address for a simulated one. Callers never dereference it.
pub struct CodeAddr(u64);
// `CodeRegion`, `Reservation` and `StackRegion` hold a `CodeAddr` and a length, never a
// `*const u8`, so a simulator can implement the traits.

pub unsafe trait CodeMemory {
    /// Address space for `len` bytes, not executable. The base address is final.
    fn reserve(&mut self, len: usize) -> Result<Reservation, CodeMemoryError>;
    /// Write, make read+execute, flush the icache over exactly the written range.
    /// The region may be published only in the context named by `table`.
    fn commit(&mut self, r: Reservation, code: &SealedCode, table: TableId)
        -> Result<CodeRegion, CodeMemoryError>;
    /// Clear the region's slots (NJ35), then unmap. A refusal hands the region back.
    fn release(&mut self, region: CodeRegion, table: &dyn SlotTable)
        -> Result<(), (CodeRegion, CodeMemoryError)>;
}
/// Implemented by each entry crate's opaque `NativeCtx`.
pub unsafe trait SlotTable {
    fn id(&self) -> TableId;
    /// Clears every slot that points into `region`. Refused while any activation is live.
    fn retire(&self, region: &CodeRegion) -> Result<(), InUse>;
}
pub struct Budget { pub fuel: u64, pub depth: u32 }
pub unsafe trait NativeEntry {
    type Ctx: SlotTable;
    fn new_context(&mut self, stack: StackRegion, slots: u32) -> Result<Self::Ctx, EntryError>;
    fn install_runtime(&self, ctx: &Self::Ctx, region: &CodeRegion) -> Result<(), EntryError>;
    fn publish(&self, ctx: &Self::Ctx, region: &CodeRegion, entry: EntryId)
        -> Result<(), EntryError>;
    /// Fuel and remaining depth, set before `enter` and read after it or in a call-out.
    fn set_budget(&self, ctx: &Self::Ctx, budget: Budget);
    fn budget(&self, ctx: &Self::Ctx) -> Budget;
    /// Shared references: a call-out may publish, or enter again (NJ36).
    fn enter(&self, ctx: &Self::Ctx, region: &CodeRegion, entry: EntryId, args: &[u64],
             callouts: &mut dyn CallOut) -> Result<NativeExit, EntryError>;
}
pub enum NativeExit {
    Returned(u64), Trapped(TrapKind), OutOfFuel, CallDepthExceeded,
    /// The call-out ended without a value; the helper holds the typed result.
    CallOutEnded,
    /// An invariant of the tier broke (NJ08). The engine maps it to a neutral internal error.
    InternalFault(InvariantId),
}
```

**Safety contracts.**

- `CodeMemory` implementor: no thread ever sees a region both writable and executable (W^X);
  `commit` is the only write and always flushes, on every architecture, even where the flush is a
  no-op (#22843); a `CodeRegion` stays mapped and unchanged until `release` succeeds; `release`
  calls `retire` before it unmaps; a failed call leaves nothing mapped that the caller does not own.
- `NativeEntry` implementor: preserves the Rust caller's registers and stack; skips no Rust frame
  (NJ06); runs `CallOut` only as an ordinary call; counts live activations per context; gives each
  context a unique `TableId`; jumps only to addresses it got from a committed region.
- `native-code-seal`: the caller of `assert_trusted_backend_output` states that the bytes came from
  an in-repo back end under its sound `LoweringPolicy`. **Safety argument:** back-end correctness is
  established by the evidence of §9 to §11. The function still checks what can be checked: no
  unresolved relocation (`SealError::UnresolvedReloc { symbol }`, the #22944 failure), every branch
  target inside the region, every call-site table index below the table length, and every frame
  within the published limit.
- Committed code is immutable; v1 has no patch operation. All late binding is data (§3).

LANG107 UI03 stands as written: a safe function never relies on who produced a value.
`native-compile::compile` takes a verified module and uses only back ends it links itself. A test or
tool that wants to run other bytes must write `unsafe`, in an allowlisted crate.

**Typed errors** (closed enums, no strings, no panics, PI07):

| Enum | Variants |
|---|---|
| `CodeMemoryError` | `Exhausted { requested, quota }`, `MapFailed { os_code }`, `ProtectFailed { os_code }`, `FlushFailed`, `ReleaseFailed { os_code }`, `InUse`, `ForeignTable`, `TooLarge { len, max }` |
| `EntryError` | `UnknownEntry`, `ArityMismatch { want, got }`, `ForeignRegion`, `TableTooSmall { need, have }`, `NotReady`, `HostArchMismatch` |
| `SealError` | `UnresolvedReloc { symbol }`, `BranchOutOfRegion`, `TableIndexOutOfRange { index, len }`, `FrameTooLarge { got, max }` |

`release` consumes the region, so there is no "released region" error. Each variant of these enums,
of `TierRefusal` and of the back ends' `LowerError` has an E4 code from the one table in
`interpreter-ir` (LANG107 §2.13).

**Capability.** "Executable memory" is its own category in `required_capabilities.json`. The grant
is a byte quota of anonymous memory, covering code and native stacks: no file mapping, no path, no
other `ffi` authority (CLAUDE.md rules 17 to 19). The hand-written traits are recorded as a
generation gap.

**Fault fakes.** `FailNth<M: CodeMemory>` fails the Nth `reserve` (map), the Nth `commit` with
`ProtectFailed` or `FlushFailed`, the Nth `release`, or reports `Exhausted` once a byte budget is
spent; otherwise it delegates, and it keeps the accounting I04 reads. `FailNth<E: NativeEntry>`
fails the Nth `publish` or `enter`. `ScriptedEntry` returns a scripted `NativeExit` (for example a
trap) or `EntryError` on the Nth `enter` without running code. With `ScriptedEntry`, the whole tier
runs on any host, and under Miri.

**Raw calls.** Each OS has one narrow raw-call trait (an `unsafe trait`, over `CodeAddr`), and the
state machine (reserve → write → protect → flush → unmap, with rollback) is written against it. Both
live in `code-memory` from S1 and compile on every host; only the real system-call implementation is
`cfg`-gated (PI02). The raw calls **mirror the system calls one to one, with typed flags**: `mmap`
takes protection and map flags, `MAP_JIT` among them, and the write-protect toggle, `mprotect`,
icache flush and unmap are separate calls. So a simulated profile can check what was asked, and the
same state machine runs on the real OS, under Miri and on the simulated OS of §10.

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
| calls are relocations (`bl_external`, `call_rel32`) left for a system linker; #22944 returns them unpatched | a `CallMode` parameter: `Reloc` (AOT, unchanged) or `Table` (JIT, §3). Runtime symbols resolve through the stub table. Nothing is left to patch, and `native-code-seal` refuses any remainder. |
| plain ops wrap and mask (legacy) | A1 checked lowering and A2's narrow-range checks in both backends (§4); AOT gains them too |
| AArch64 and x86-64 output cannot all be run on the simulators | the simulator slices of §14 land first (§9) |
| no context, fuel or depth | reserved registers, prologue checks, block-end charges, cold stubs, trampolines (NJ37) |
| no lowering policy | a `LoweringPolicy` trait. The one sound implementation lives in the back end, and `native-compile` uses only it. Sabotaged implementations live only in `sim-os-testkit` (NJ33, LANG107 §7.5) |
| errors are `String` | the typed `LowerError` of LANG107 E1, with E4 codes, which the tier maps to `TierRefusal` |
| no site or slot tables | return address → `Location`; slot → register (NJ04) |
| stack-spill allocation | kept in v1; a register allocator is a later slice |

Estimate: about 900 changed lines across backends and encoders; about 2,000 new safe lines for the
tier; about 900 for the unsafe crates and fakes; plus tests.

## 8. v1 coverage

Integer and bool constants, moves, the three integer families, compares, logic, shifts, branches,
`call`, returns and `trap`, in functions whose signatures are concrete integer or bool types.
Everything else is a `TierRefusal`. A function is **T2-eligible** when it meets this section. A call
from a T2-eligible function to one that is not goes through the call-out stub.

## 9. Verification on our own simulators (owner rule)

Native code is not trusted because it compiled. It is run, instruction by instruction, on the
repository's own ISA simulators, watched, and compared with the oracle.

### 9.1 Rules

| ID | Rule |
|---|---|
| NJ17 | **Executed on our simulators.** Native code from the JIT, and from AOT within the scope below, is executed on an in-repo ISA simulator. For each program the outcome, trap kind, output bytes and returned values MUST equal the oracle's (LANG107 §3, with §11's fuel rule). Running on a real CPU is added evidence, never a substitute. |
| NJ18 | **Traced.** Every simulated run can produce a deterministic trace: per instruction, the address, mnemonic, registers changed and memory accessed; a disassembly of each committed region; the site map back to IIR `Location`; and the tier's decisions (promotion, refusal and its reason). A documented local command prints it for a given program. A failing check saves it. |
| NJ19 | **No simulator, no codegen.** No code generation ships for a machine target (CPU and ABI) that has no in-repo simulator able to run its output. A new target, or a new instruction emitted for an existing one, lands with simulator support and an execution test. If no simulator exists, one is built first. The native tier refuses (`TierRefusal::NoNativeSupport`) on a target that does not meet this. |
| NJ41 | **NJ19 is mechanical.** Each encoder lists its instruction forms as a closed enum. The simulator tests record the forms they execute. `iir-sim-verify.sh` fails unless the forms the encoder can emit are a subset of the forms executed. |
| NJ20 | **Fail closed.** An instruction, host call or memory access the simulator does not model stops the run with a typed error. It is never skipped, and the cell is `not-reached`, never passed. A missing step limit is a defect: every run has one. |
| NJ21 | **The simulator is checked too.** A simulator that disagrees with the architecture can hide a matching code-generator bug. An **independent check** is a real CPU, or an in-repo model that shares no decode or execution code with the simulator (`cpu-lockstep` is the pattern). A model that delegates to the simulator, as `apple-m1-simulator` does to `aarch64-simulator`, is not one. Where a runner has the real CPU, the main-only job runs the same bytes both ways and compares. A target with no independent check is labelled `sim-unchecked`. |
| NJ22 | A committed table maps each machine target to its simulator, execution test and independent check (`none` allowed, and then `sim-unchecked`). Targets that do not yet meet NJ19 are listed with their gap; that list only shrinks. It is checked by `code/scripts/iir-sim-verify.sh`, locally and in the main-only job. |
| NJ44 | **Ledger cells.** Simulated native results are columns of `iir-conformance-results.json` (LANG107 §4.2), named `native-jit/<target>` and `native-aot/<target>`, where `<target>` is `x86_64-sysv`, `x86_64-ms`, `aarch64-linux` or `aarch64-macos`. A cell has LANG107's `class`, `detail` and `issues`, plus `evidence`: `sim-checked` or `sim-unchecked`, taken from the NJ22 table so that the ledger bytes do not depend on the host. A run the simulator could not model is class `not-reached`. Hardware results go in the main-only job's report, not in the committed ledger. |

**AOT scope.** The AOT cells cover the objects `aarch64-backend` and `x86_64-backend` emit for
programs within §8, with their runtime symbols bound to simulator host hooks. An AOT cell reads a
trap or a budget ending from the artifact's final report line, as LANG107 E7 and E7a say. The system linker and
the linked C runtime are not simulated, and programs that need them are `not-run`. Other machine
back ends are covered by their execution tests in the NJ22 table.

NJ19 covers machine-code targets. Bytecode and IR columns (WASM, JVM, CIL, BEAM, LLVM) keep their
LANG107 ledger evidence (default, §13).

### 9.2 Where the simulators stand

From a read of the sources on 2026-12-25. Nothing was run. The last column is the independent check
of NJ21.

| Target (back end) | Simulator | Today | Gap | Slice | Independent check |
|---|---|---|---|---|---|
| x86-64 (`x86_64-backend`) | `x86-simulator` | runs back-end output, System V only | no indirect `call`/`jmp` (`FF /2`, `/4`), which the function table (§3) needs; many host calls missing; no Windows x64 ABI; code is held outside data memory, so W^X and icache effects are invisible | S3 | System V: real CPU on the Linux x86-64 runner. Microsoft x64: none → `sim-unchecked` |
| AArch64 (`aarch64-backend`) | `aarch64-simulator` | **cannot run back-end output** | no `stp`/`ldp`, which small-frame prologues use; SP is treated as zero in `add`/`sub` immediate; memory and fetch are big-endian while the encoder emits little-endian; `adr`/`adrp` appear absent; no host-call hook; no permissions; no FP | S2 | macOS: real CPU on the macOS arm64 runner. Linux: none → `sim-unchecked` |
| Intel 8008, ARMv7, IBM 704 | `intel8008-simulator`, `arm7tdmi-simulator`, `ibm704-simulator` | likely to run | no execution test | S5 | none → `sim-unchecked` |
| GE-225 (`ge225-backend`) | `ge225-simulator` | **cannot run it** | the encoder emits pseudo-opcodes the simulator does not execute | S6 | none → `sim-unchecked` |
| RV32, Z80, 8086, 8080, 4004, 8051, 6502, 68000, MIPS, SPARC V8, ARM1 | matching crates | execution tests exist, some very small | recorded in the NJ22 table | S5 | none until recorded in the NJ22 table → `sim-unchecked` |

The gate-level crates that depend on their simulator for decode types are not counted as independent
until someone shows that they share none of its decode or execution.

Linux arm64 is accepted as simulated only while no runner exists (default, §13). The macOS arm64
hardware leg runs the shared AArch64 instruction core on a real CPU, so it is the real-CPU
comparison for that core (NJ21). It does not check the Linux ABI profile, its system calls or its
icache behaviour, so Linux arm64 cells stay `sim-unchecked`.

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
| `sim-os-testkit` (dev-dependency only) | from S4: one profile per OS, implementations of the raw-call traits of §6 and the platform interfaces over that address space, the event log and the platform checks. From NJ-3, because it needs the JIT ABI: the simulated `NativeEntry`, which runs a region on an ISA simulator and dispatches the helper call to the injected `CallOut`, and the only entry for `SabotagedCode` (NJ33) |

| ID | Rule |
|---|---|
| NJ23 | **Same interfaces as the real OS.** A simulated OS implements the narrow platform interfaces: `CodeMemory` (map, protect or W^X toggle, icache flush, unmap), `NativeStackMemory`, `StackBounds`, the clock and program output. One trait per facility; no `Platform` object (PI05). The state machines the real OS uses (§6) run unchanged on its raw-call layer. |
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
| NJ29 | **Every map paired with an unmap**, code regions and native stacks alike. No region is left at drop (I04). |
| NJ30 | **No call outside the declared capability** (§6): only anonymous memory within its byte quota, no file mapping, no path, no other host call than the registered stubs. Generated code contains no `syscall` or `svc` and does not branch outside committed regions and registered stubs. |
| NJ31 | No access outside mapped pages. In generated code the stack pointer stays within the native stack, above its guard page, or on the Rust stack at the saved exit point; it is aligned at calls. Every call to the helper is made on the Rust stack, and no transition uses more than `R` bytes of the native stack. At the return from `enter`, every callee-saved register of the platform ABI holds its old value. Function bodies never write the context register. |

A simulated OS proves behaviour against **our model** of the ISA and the OS. It does not cover real
icache timing, weak memory ordering, signals or Apple entitlement rules. Those cells are reported as
not covered. `capability-runtime-conformance`, which traces real Linux system calls, is an
independent check that the real Linux implementation makes only the declared calls.

## 11. Correctness evidence

The native tier is one more configuration of the `jit-core` engine behind `IirEngine`.

| Evidence | Content |
|---|---|
| swap drill (HL10) | add `jit-core` with "native for every function that compiles". It compares observables only |
| perturbation (HL07) | the "JIT" row becomes "tier": T0 only; T1 eager; T2 eager; default thresholds; thresholds and a per-function tier cap drawn from the seed |
| translation validation | the oracle's outcome equals the native configuration's on the corpus and on generated programs (#22816) |
| fuel | limits drawn from the seed, compared as below |

| ID | Rule |
|---|---|
| NJ43 | **Reach is checked outside the swap drill.** No test under the swap drill asserts on diagnostics (HL05b). "Native code ran" is a separate per-engine check in `code/scripts/iir-sim-verify.sh`: a native cell counts only if diagnostics show native code ran; otherwise it is `not-reached`. Its negative control is a tier that never compiles. |

**Comparing under a fuel limit.** `B` is the limit. The **reference run** is the oracle with limit
`B × (1 + L)`, where `L` is the largest portable instruction count of any function in the module.

| Oracle at `B` | Native MUST |
|---|---|
| finishes | have the same ending and streams |
| `OutOfFuel`, reference run finishes | either end `OutOfFuel` with a prefix of each reference stream, or equal the reference run |
| `OutOfFuel`, reference run `OutOfFuel` | end `OutOfFuel` with each stream a prefix of the reference's, or the reference's a prefix of it |

**Verifying the unsafe crates, and what replaces Miri for generated code.**

1. **Miri, where it can run:** each map/protect state machine over its mock or simulated raw-call
   layer; `code-memory-testkit`; `sim-os-testkit`; and the whole safe tier over `ScriptedEntry`.
2. **A differential fuzzer, tier against oracle.** The #22816 generator restricted to §8's ops, with
   operands biased to edges (`MIN`, `MAX`, −1, 0, each width's bounds, shift amounts N−1 and N).
   Each program runs under T0, T1, T2 and the oracle, compared by the fuel-limit table above.
3. **Simulated execution (§9, §10).** The same bytes run on the in-repo simulators on any host, so,
   once S2 and S3 land, arm64 output is checked on an x86-64 machine and the reverse.
4. **A security review of each unsafe crate on its own**, repeated when it changes, against its
   written contract (UI09).
5. **Negative controls** that MUST turn their check red. They are injected as lowering, platform or
   simulator policies by the test harness, never by patching (LANG107 §7.5). Every control that runs
   generated code runs it on a simulator (NJ33).

| Sabotage | Caught by |
|---|---|
| a lowering drops an overflow check | outcome differs from the oracle |
| a lowering drops the fuel charge | `hang`, at the step limit |
| a lowering skips the depth check | outcome differs, or the guard page is hit (NJ31) |
| a trampoline does not restore the previous exit or native stack pointer | a nested native → interpreter → native run that then traps gives a wrong outcome or faults (NJ36) |
| a trampoline does not restore one callee-saved register | NJ31 |
| the call-out stub calls the helper without leaving the native stack | NJ31 |
| a lowering emits `svc` or `syscall` | NJ30 |
| the simulator is configured to skip one opcode | the cell must be `not-reached`, not a pass (NJ20) |
| a target is added to the NJ22 table with no execution test | `iir-sim-verify.sh` fails (NJ22) |
| an encoder form that no test executes | `iir-sim-verify.sh` fails (NJ41) |
| the flush is skipped | NJ28 |
| a page is left writable while executable | NJ27 |
| `release` is skipped | NJ29 |
| `release` leaves a stale slot | the next call through the slot faults on an unmapped page in the simulator (NJ35) |

Publishing a slot before `commit` needs no control: it does not type-check (NJ34).

**Fault cells** (F05, plus F04 inside native code):

| Fault | Graceful outcome | Invariant |
|---|---|---|
| Nth `reserve` fails; byte budget exhausted | reported fallback, `TierRefusal::CodeMemory(code)`; result equals the oracle's | I03 |
| the native stack cannot be mapped | reported fallback, `TierRefusal::NativeStack`; the run stays in T0 and T1 | I03 |
| Nth `commit` fails in protect or flush | the same as `reserve`; the reservation is released | I03, I04 |
| `release` fails or is `InUse` | typed error in diagnostics; the engine stays usable | I04, I06 |
| `seal` or the backend refuses part-way | reported fallback | I03 |
| `publish` or `enter` returns `EntryError` | reported fallback: nothing has run (NJ40), so the lower tier runs the call | I05 |
| scripted trap exit; fuel expiry, alone or nested native → interpreter → native | the typed outcome; no frame left | I02 |

For I03, a function-table slot is written only after `commit` succeeds (NJ34). Further controls: drop
the refusal reason; retry a call that had already run native code. The fault plans run through
`code/scripts/iir-faults.sh` and the main-only job.

## 12. Performance evidence

LANG108 §16 applies. This spec adds only the tier split. A simulated run is never performance
evidence.

- **Diagnostics** (engine-private, versioned): per function, `tier`, `native_entries`,
  `bytecode_entries`, `interpreted_entries`, `compile_time_ns` per tier (generation, seal and
  install), `code_bytes`, `refusal`. A native prologue always increments its counter, so measured
  code is production code and no benchmark mode exists (PE20). Per run, `run_refusal` records why
  the tier was off, such as `TierRefusal::NativeStack` when `F × max_call_depth` exceeds the quota
  (NJ08). A sample from such a run is `not-native`, with that reason.

**Configurations.** One engine, one build. A tier is selected by a tier-cap option, never by a
second engine.

| Label | Settings | Use |
|---|---|---|
| `default` | production defaults in the benchmark root: native tier enabled there (D1), default thresholds | **the headline** |
| `eager` | T2 compiles on first call | a second, labelled result |
| T1 baseline | the same configuration, capped at T1 | pairs |
| T0 baseline | the same configuration, capped at T0 | pairs |

**Pairs.** Every workload reports all three pairs, T1 against T0, T2 against T1 and T2 against T0,
collected in the **same run** under the same configuration. Summaries label columns "bytecode JIT"
and "native JIT (arch)", never a bare "JIT". PE05 and PE06 govern steady-state and cold collection.

**Proof that the tier ran.** PE10 and PE11 are read per tier. A steady-state sample is proven for a
tier when every entered function ran only in that tier in the timed region.

| Tier | Proven when every entered function has | Otherwise |
|---|---|---|
| T1 | `bytecode_entries > 0`, no interpreted and no native entry | `not-bytecode` |
| T2 | `native_entries > 0`, no interpreted and no bytecode entry | `not-native` |

A cold sample may have lower-tier entries from before compilation (PE11). An unproven side gives the
pair that verdict, reported with the refusal reasons, and never a speedup (PE12).

**Which workloads can be proven.** By rule, not by shaping the workload (PE20):

- A workload can meet the native proof only if **every function it enters** is T2-eligible (§8). One
  call-out in the timed region gives `not-native`. With v1 that admits integer and bool code, such
  as the integer loop, `fib` and integer call-heavy workloads. It excludes any workload that enters
  a function using builtins, the heap, strings, `Dyn` values or byte tapes.
- A workload can meet the bytecode proof only if every function it enters is accepted by T1's op
  table. T1 refuses `call`, `mod`, logic and shifts today, so `fib` and call-heavy workloads report
  `not-bytecode`, and their T2 against T0 pair carries the result.

- **Break-even.** The cold ladder (PE17, PE18) includes compile and install time. Because loops
  compile before first run, a short program can be *slower* natively; that is shown, not hidden.
- **Expectation, not a gate:** a proven native result on the integer loop, `fib` and call-heavy
  workloads.

## 13. Decisions

Rules marked "owner" come from the owner. Each row below is a **default chosen by the backlog
manager; the owner may override** it.

| ID | Question | Decision |
|---|---|---|
| D1 | Should any shipped program enable the native tier? | No. The native tier is enabled only for benchmark and test composition roots. |
| D2 | Compile functions with loops before their first run? | Yes (§2). |
| D3 | On-stack replacement in v1? | No (§2). |
| D4 | How are calls bound? | Through a function table (§3). |
| D5 | Ship v1 with stack-spill code, even if the gain over T1 is modest? | Yes; publish what the pair shows, then decide on NJ-13. |
| D6 | Judge for integer overflow while `vm-core` still wraps (#22826)? | The oracle. VM-against-native divergences link to #22826. |
| D7 | Deep mixed-tier recursion and the machine stack? | A dedicated native stack sized from the depth limit, so depth is always hit first and the ending is the oracle's `CallDepthExceeded` (NJ08, NJ38). |
| D8 | Does NJ19 cover bytecode and IR columns? | No. It covers machine-code targets; the others keep their LANG107 ledger evidence. |
| D9 | GE-225: retarget the encoder, or relabel its output as a pseudo-ISA? | Retarget to the real opcodes the simulator executes. |
| D10 | Where does trust in back-end output sit, given LANG107 UI03? | No exception to UI03. An `unsafe fn` that only allowlisted crates can call (NJ32). Its safety argument is the evidence of §9 to §11. |
| D11 | What does the pause cover? | S1 to S6 are validation and simulator work, including S3's Microsoft x64 ABI work in the simulator, and S4. They are not paused. `native-code-seal` is a new feature, in NJ-3. |
| D12 | What do the benchmarks report? | §12: production defaults as the headline, a labelled eager configuration, tier-capped baselines, three pairs from one run, a proof per tier. |
| D13 | Is simulated-only Linux arm64 acceptable? | Yes, while no runner exists. It is labelled `sim-unchecked`; the macOS arm64 leg checks the shared AArch64 instruction core on real hardware (§9.2). |

**Amendments made in other specs.** This file does not contain them. LANG107 holds the owner CI
rule (§1.4, G01 to G05), unsafe isolation (§6.4, UI01 to UI12), E7a and the LANG109 amendments
below. LANG108 holds CK01 to CK06, and the per-tier proof below as rules PE29 and PE30. The LANG107
layer letters chosen for E4 are `L` (`LowerError`), `Z` (`SealError`), `C` (`CodeMemoryError`), `N`
(`EntryError`) and `R` (`TierRefusal`).

| Spec and section | Amendment |
|---|---|
| LANG107 §2.13 E1, E4 | JIT lowering errors are the back ends' `LowerError`; add codes and layer letters for `LowerError` variants, `SealError`, `CodeMemoryError`, `EntryError` and `TierRefusal` |
| LANG107 §4.2, §4.4 | the `native-jit/<target>` and `native-aot/<target>` columns, the `evidence` field and the `not-reached` class (NJ44) |
| LANG107 §6.1 PI12 | add `NativeEntry`, `SlotTable`, `NativeStackMemory` and the raw-call traits to the `unsafe trait` list; say that scripted and simulated implementations are not fail-or-delegate fault fakes |
| LANG107 §6.2 | the executable-memory facility also covers native stacks |
| LANG107 §6.4 | unsafe-facility table: add native entry and native stack with their seams; UI06 says the fault fake is the fail-or-delegate one, and other test implementations may sit beside it |
| LANG107 §7.2, §7.3 | replace `SeamId::CodeInstall` with `CodeReserve`, `CodeCommit`, `CodeRelease`, `CodeSeal`, `NativeStackMap`, `NativePublish` and `NativeEnter` |
| LANG108 §16.3 | per-tier proof and the `not-bytecode` and `not-native` verdicts (§12) |

## 14. Slices

The slice IDs NJ-0 to NJ-15 (with a hyphen) are not the rule IDs NJ00 to NJ45.

In order. All sit under #22951; "to be filed" marks a slice with no issue of its own. This table
replaces the slice list in #22951.

| Order | Slice | Content | Issue | Blocked by |
|---|---|---|---|---|
| 0 | NJ-0 | this spec | #22951 | none |
| 1 | S1 | `code-memory`: traits, `CodeAddr`, `SealedCode`, typed errors, the per-OS raw-call traits and map state machines; `code-memory-testkit` (`FailNth`, `ScriptedEntry`) | #22850 | #22842 |
| 2 | S2 | `sim-address-space`; `aarch64-simulator`: SP fix, `stp`/`ldp`, `adr`/`adrp`, little-endian mode, host-call hook; a harness for back-end output; a language matrix on it, run from a script | #22980 | none |
| 3 | S3 | `x86-simulator`: `FF /2` and `/4`, injected host calls, permissioned code memory, ABI parameter (System V, Microsoft x64) | #22981 | S2 (address space) |
| 4 | S4 | simulated OS profiles (Linux, macOS; Windows with NJ-14): `sim-os-testkit` implementing S1's raw-call traits, event log, NJ23 to NJ30 and their platform controls, over plain back-end output; no `NativeEntry` | #22982 | S1, S2, S3 |
| 5 | S5 | missing execution tests (8008, ARMv7, IBM 704); the NJ22 table and `iir-sim-verify.sh` | #22983 | none |
| 6 | S6 | GE-225: the back end emits opcodes the simulator executes; execution test | #22984 | S5 |
| 7 | NJ-1a | `jit-loader-macos`: the real system calls behind S1's macOS raw-call trait; the manifest test, run from a script | #22850 | S1, #22843 |
| 8 | NJ-1b | `code-memory-linux` (x86-64, arm64): the real system calls behind the Linux raw-call trait | to be filed | NJ-1a, S4 |
| 9 | NJ-2 | back ends: typed `LowerError`; A1 checked lowering with A2's narrow-range checks | to be filed (uses #22944) | #22812 |
| 10 | NJ-3 | back ends: JIT ABI (`CallMode::Table`, reserved registers, depth, fuel, stubs, tables, `LoweringPolicy`); trampolines and stubs as encoder bytes; `native-code-seal` and `native-compile`; the simulated `NativeEntry` in `sim-os-testkit`, NJ31 and the JIT-ABI controls; verified on the simulators | to be filed | NJ-2, S2, S3, S4 |
| 11 | NJ-4 | the safe tier in `jit-core`, built and tested against `ScriptedEntry`, `FailNth` and the simulated OS only; nesting bound, and proof that T1 uses no machine stack per guest call (NJ38) | to be filed | NJ-3, #22950, #22839 |
| 12 | NJ-5 | `native-entry-*` crates; first real native execution; security review of every unsafe crate | to be filed | NJ-1b, NJ-4 |
| 13 | NJ-6 | tier policy, counters, tier diagnostics | to be filed | NJ-5 |
| 14 | NJ-7 | fault-plan cells for the §13 seams, with negative controls | #22819, #22820, #22821 | NJ-4 |
| 15 | NJ-8 | swap drill, tier perturbation, differential fuzzer, reach check | to be filed | NJ-6, #22859, #22814, #22816 |
| 16 | NJ-9 | benchmarks gain the native column | #22890 | NJ-8 |
| later | NJ-10 to NJ-14 | byte tape and linear memory (G1); guards, deopt, OSR; references (G2); register allocator; Windows | to be filed | NJ-8 |
| later | NJ-15 | `f64` in the native tier, simulator FP first (NJ19) | to be filed | NJ-8 |

**Pause (LANG107 §9).** S1 to S6 are platform-interface, validation and simulator work, NJ-1a is
migration, and NJ-2's A1 and A2 work (overflow traps and the narrow-range checks) are owner-decided amendments; none is paused. The rest, NJ-1b and
NJ-3 onwards, is a new feature and starts after the pause lifts.

## 15. Risks

1. **The win over T1 may be modest.** Stack-spill code does a load, an operation and a store per
   IIR op (D5).
2. **The trust root is an assumption.** No check can prove the back ends correct. The assumption is
   written as the safety contract of one `unsafe fn` (NJ32); the evidence is §9 to §11. A back-end
   bug in generated code is still memory-unsafe.
3. **Simulators share our assumptions.** A wrong reading of a manual can be in both the code
   generator and the simulator. NJ21 limits this; it does not remove it.
4. **Call-outs switch stacks.** The switch is generated code. NJ31 checks it on the simulator;
   backtraces and profilers on a real host may not follow it.
5. **Runners and threads.** Linux arm64 is covered only by simulation unless a runner exists; such
   cells are labelled. v1 is single-threaded.
