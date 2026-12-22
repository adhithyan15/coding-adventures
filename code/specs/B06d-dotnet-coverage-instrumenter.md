# B06d — An In-House .NET Coverage Instrumenter

**Status:** specification only. Nothing here is implemented. Code follows in
the slices of section 11, and each slice ships with its own tests.

**Parent:** [B06](B06-zero-dependency-migration.md). This is the .NET twin of
[B06c](B06c-jvm-coverage-agent.md), which replaces JaCoCo. It replaces
`coverlet.msbuild` and `coverlet.collector` for the repository's C# and F#
packages with a tool of our own.

**Evidence:** the learning track
`code/learning/language-tooling/dotnet-assemblies/` (PR #22519), chapters 1–7,
and the inventory in section 2. A claim called "measured" cites one of them.
The track gives the evidence; this spec makes the decisions.

**Related:** #22497 (main's full build is red; `fsharp/csharp-parser` and
`fsharp/resistor` are on its list, both attributed to coverlet in its triage
table), #22521 (the stopgap), #11859 (`fsharp/conduit`'s gate was quarantined
for the same symptom), #22510 and #22512 (bugs in the Python CLR decoders,
which become our second reader).

---

## 1. Why this exists

Coverlet's MSBuild driver delivers coverage data **when the process dies**.
The instrumented library counts hits in a static array. A `ProcessExit`
handler writes the array to a "hits file", and a later MSBuild task reads that
file and checks the threshold. vstest decides when the test host dies. After
the session ends, it waits `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT` milliseconds (100
by default) and then sends SIGKILL (chapter 6, section 6.2:
`ProxyOperationManager.Close`, then `DotnetTestHostManager.CleanTestHostAsync`).
SIGKILL runs no managed code. If the kill arrives before the handler has
finished, no hits file exists. Coverlet logs that only at verbose level and
counts every line as unhit. The gate then prints "0%" for a package whose
tests all passed.

Measured in the lab (chapter 6, section 6.5):

| Configuration | Runs | Result |
| --- | --- | --- |
| coverlet.msbuild, default 100 ms, busy machine | 25 | 24 × 93.75%, **1 × 0%** |
| coverlet.msbuild, timeout `0` | 5 | **5 × 0%** |
| coverlet.collector, timeout `0` | 3 | 3 × 93.75% |

The stopgap in #22521 (open at the time of writing) raises the timeout to
30 s and makes the build tool say "COVERAGE NOT COLLECTED" when this happens.
That makes the race rarer and visible, but it does not remove it, because the
kill after the wait is unconditional.

The owner has decided, and this spec takes as given: **we build our own
tool**; **project files change once**, from coverlet straight to it, with no
intermediate switch to `coverlet.collector`; and **no gate is lowered and no
test is skipped** on the way. The fix is not a longer grace period. It is to
hand over the data **before** telling vstest we are done.

---

## 2. What coverlet does for us today (measured)

Measured on `origin/main` at `c6ac4484d17`, over every tracked `BUILD*`,
`*.csproj` and `*.fsproj` under `code/`:

| Fact | Count |
| --- | --- |
| Package directories whose BUILD files run `dotnet test` | 332 |
| BUILD files that run `dotnet test` (329 `BUILD` + 327 `BUILD_windows`) | 656 |
| …of which pass `/p:CollectCoverage=true` | 642, in 321 directories |
| `ThresholdType` values | `line` only |
| `Threshold=` 80 / 95 / 90 / 60 / 30 | 570 / 36 / 32 / 2 / 2 files |
| Project files naming a `coverlet.*` package | 255 of 871, in 252 directories |
| …`coverlet.msbuild` / `coverlet.collector` (6.0.2, a few 6.0.4) | 243 / 246 |
| xunit 2.9 test projects on vstest (`Microsoft.NET.Test.Sdk` 17.12.0) | 333 |
| Test projects under a `CollectCoverage` BUILD **without** `coverlet.msbuild` | **90** |
| BUILD files selecting modules with `/p:Include=` / `/p:Exclude=` | 156 / 12 |
| Projects on Microsoft.Testing.Platform / strong-named / setting `DebugType` | 0 / 0 / 0 |
| Projects with `ContinuousIntegrationBuild` (path-mapped PDB documents) | 12 |
| Target frameworks `net9.0` / `net10.0` / `net9.0-windows…` | 865 / 3 / 3 |
| Packages that gate coverage on a Release build | 1 (`fsharp/logic-gates`, 95%) |

Three findings shape the design:

- **There are 90 phantom gates.** `/p:CollectCoverage=true` does nothing unless
  the test project references `coverlet.msbuild` (lesson
  `collectcoverage-needs-a-coverlet-msbuild-dependency.md`). For 90 test
  projects the BUILD file asks for an 80% gate, and nothing enforces it.
  Migrating them turns on a real gate for the first time (section 12).
- **Module selection is implicit.** Without an `Include` filter, coverlet
  instruments every non-test assembly in the output directory (lesson
  `net-coverlet-must-be-filtered-to-the-package-under-test.md`). Our tool
  requires an explicit module list.
- **There is exactly one shape to replace.** Every real gate is line coverage
  against a fixed per-package floor, on vstest with xunit 2.9, in Debug except
  for one package. Nothing reads coverlet's report files, so the verdict is the
  product, as with JaCoCo in B06c.

---

## 3. Goals and non-goals

### 3.1 Goals

- **Line coverage** for C# and F# modules, in **Debug and Release**, with a
  written line rule (section 8.2) and a gate per module.
- **Branch coverage** as a separate, report-only metric (section 4.5). It
  never gates until a branch fixture corpus exists, as chapter 4, section 4.5
  recommends. No BUILD file gates on branches today.
- **No race.** Data leaves the test process **before** the harness reports
  completion (section 6).
- **"No data" is never a percentage.** Each failure kind has its own exit code.
- **The build output is never touched.** Tests run from a staged copy
  (section 7.2).
- **Determinism.** The same input, tool version and options give byte-identical
  modules, plans and reports.
- **No new third-party package on the instrument or report path.**
  `System.Reflection.Metadata` (SRM) ships in the `net9.0` shared framework.
  The vstest object model the collector compiles against is already restored
  for every test project by `Microsoft.NET.Test.Sdk` 17.12.0.

### 3.2 Non-goals

- HTML or Cobertura reports. Nothing reads them; an exporter can come later,
  outside the gate.
- Method or complexity metrics, and exact hit counts in normal runs.
- .NET Framework, Mono, or any runtime that validates strong-name signatures.
- Profiler-based instrumentation at JIT time. It needs native code for each OS
  (chapter 6, section 6.6).
- Embedded PDBs in v1. No project uses them, and re-deflating one would make
  the output depend on the runtime's zlib. They are a typed refusal.

### 3.3 Typed refusals

A refused module comes back as `Refused(Reason, Detail)` with a stable reason
code. It is reported as **not instrumented** (exit 3), never as 0%. The
detection rules come from chapter 7, section 7.4, and chapter 1, section 1.9.

| Reason | Detected by | Why |
| --- | --- | --- |
| `ReadyToRun` | `ILLibrary` (0x4) flag; non-zero `ManagedNativeHeader` (`RTR\0`); an OS-XORed COFF Machine (e.g. `0xFD1D`) | its native code was compiled from the **old** IL, so the runtime would never reach our probes |
| `MixedMode` | `ILOnly` (0x1) clear; `NativeEntryPoint` (0x10); non-zero `VTableFixups` or `ExportAddressTableJumps` | native code and IL share data and calling conventions we cannot rewrite |
| `MultiModule` | a `File` row (0x26) flagged `ContainsMetadata` (rows flagged `ContainsNoMetadata` are resource files and are allowed) | probes placed in another module would not be in this file |
| `EmbeddedPdb` | debug directory entry type 17 | v1 non-goal |
| `PdbMissing`, `PdbMismatch` | no CodeView entry; PDB ID differs from CodeView; `PdbChecksum` mismatch | without the matching PDB, "line 17" is undefined |
| `StrongNamed` | `StrongNameSigned` (0x8) | no project uses it, and the honest rewrite (keep the key, clear the flag) is unverified (chapter 7, section 7.5) |
| `ReferenceAssembly` | `ReferenceAssemblyAttribute` | nothing executes |
| `AlreadyInstrumented` | our reserved type prefix, or a `Coverlet.Core.Instrumentation.Tracker.*` type | probes would be doubled; a coverlet type is a leftover in-place rewrite |
| `UncompressedMetadata` | `#-` stream; non-empty `ENCLog`/`ENCMap` | not what normal compilers produce |
| `ConfigurationMismatch` | the configuration observed from `DebuggableAttribute` differs from the declared one | the denominator depends on it (section 8.2) |

`Malformed(offset, reason)` is different from a refusal. It means the bytes
broke an invariant, so the reader cannot prove its model faithful
(section 9.2).

---

## 4. Architecture

### 4.1 Components

```text
 APPLICATION BOUNDARY: the only code with host authority (section 7)
 +----------------------------------------------------------------------+
 | programs/csharp/dotnet-coverage     CLI: `instrument` (+ stage),     |
 |                                     `report`                         |
 |   binds FileByteSource (read-only), AtomicDirectorySink (one dir)    |
 | packages/csharp/coverage-vstest-collector   shim inside the testhost |
 |   binds FileHitSink: create + rename in one directory (decided, 7.4) |
 +--------------------------------+-------------------------------------+
                                  | narrow interfaces only
 PURE LIBRARIES: capabilities []  v
 +----------------------------------------------------------------------+
 | packages/csharp/clr-image-model      bytes <-> model; typed errors   |
 | packages/csharp/coverage-instrumenter classify, plan, insert probes  |
 | packages/csharp/coverage-harness     IHitSink, snapshot logic        |
 | packages/csharp/coverage-report      plan + snapshots -> verdict     |
 +----------------------------------------------------------------------+
 GENERATED INSIDE EACH INSTRUMENTED MODULE (section 5)
 +----------------------------------------------------------------------+
 | <CodingAdventures.Coverage>Probes   static int32[] F; Canary();      |
 |                                     Snapshot(); PlanHash(); no I/O   |
 +----------------------------------------------------------------------+
```

The whole tool is C#. It runs where the tests run, and to it an F# module is
just IL. With one package per concern, each `required_capabilities.json` can
be honest.

### 4.2 SRM, not Mono.Cecil

We read with SRM (`PEReader`, `MetadataReader`, the portable PDB reader) and
write with its builders (`MetadataBuilder`, `ManagedPEBuilder`,
`PortablePdbBuilder`, `MethodBodyStreamEncoder`). Roslyn and the F# compiler
write the files we instrument with the same library (chapter 7, section 7.10).

We do not use Mono.Cecil or any other IL library. That is a measured choice,
not a matter of principle. Here is what Cecil did to our own lab files
(chapter 4, section 4.8; chapter 7, sections 7.3, 7.4 and 7.7):

| Observed Cecil behaviour | Why it matters here |
| --- | --- |
| kept the MVID, the COFF stamp and the Reproducible entry | the instrumented module is indistinguishable by identity, and falsely claims a content-derived identity |
| wrote the absolute output path into CodeView | output depends on its location and leaks a host path |
| moved the first `LocalScope` to `IL_0006` after an insert | breaks the Portable PDB rule, and ILVerify still passes it |
| changed the async catch-handler offset from "none" to 0 | silent PDB corruption that only a byte diff shows |
| a no-op round trip dropped 3 documents and moved `#Pdb` | "round trip" meant "rewrite to the library's taste" |
| failed on R2R and **left a 0-byte output file** | the error surfaces later, far from its cause |

Each row is a decision that a convenience layer made for us, and this spec
needs to make those decisions itself. SRM has no load-edit-save API, so the
code that copies every table from reader to builder is ours. It is the
largest part of the work, and slice 1 tests it first.

### 4.3 The instrumenter's contract

```csharp
// packages/csharp/coverage-instrumenter: no host types in this API.
public static InstrumentResult Instrument(
    IByteSource dll, IByteSource pdb, IArtifactSink sink, InstrumentOptions options);

public interface IByteSource   { ByteSourceRead ReadAll(long maxBytes); } // no path, no seek
public interface IArtifactSink { IArtifactWriter Begin(ArtifactKind kind); } // sink names files
public interface IArtifactWriter { void Write(ReadOnlySpan<byte> b); CommitResult Commit(); void Abort(); }
// ArtifactKind is closed: InstrumentedPdb, InstrumentedDll, ProbePlan.
// InstrumentOptions: module name, declared configuration, probe mode
// (flag | count), branch probes on/off.

public abstract record InstrumentResult {
  public sealed record Instrumented(PlanSummary Plan) : InstrumentResult;
  public sealed record Refused(RefusalReason Reason, string Detail) : InstrumentResult;
  public sealed record Malformed(long Offset, string Reason) : InstrumentResult;
  public sealed record CannotInstrument(int MethodToken, string Reason) : InstrumentResult;
  public sealed record VerificationFailed(string Check, string Detail) : InstrumentResult;
  public sealed record SinkFailed(ArtifactKind Artifact, string Error) : InstrumentResult;
}
```

The rules:

- **The library is pure.** It uses no clock, randomness, environment, file
  API, thread or console. Identity comes from content hashes (section 4.7).
- **No exception escapes.** An internal bounds failure becomes `Malformed`. Any
  other exception that reaches the API is an instrumenter bug, and the fuzz
  harness fails on it.
- **All bytes exist before the first `Begin`.** The library serializes the
  PDB, the DLL and the plan in memory. It then runs verification layers 1–3
  (section 9) on those bytes, using a **fresh** reader. Only after that does it
  hand them to the sink, in the order PDB, DLL, plan. A failed check commits
  nothing.

### 4.4 The model: instructions are objects

Chapter 3 and chapter 7, section 7.1 show why offsets must not be kept as
numbers. In `clr-image-model`:

- A body is a list of `Instruction` objects. Branch and `switch` operands
  **reference instructions**.
- EH clauses reference their try, handler and filter boundary instructions. An
  end boundary is the first instruction after the region, or an `EndOfBody`
  sentinel.
- Sequence points, local scopes, hoisted-local scopes (CDI `6DA9A61E-…`) and
  async stepping information (CDI `54FD2AC5-…`) also reference instructions.
  "No catch handler" stays an explicit `None`, never offset 0.
- A prefix chain (`tail.`, `constrained.`, `volatile.`, `unaligned.`,
  `readonly.`, `no.`) and its instruction form one unit. Nothing is inserted
  inside the chain, and no branch may target the instruction after a prefix.
- Token operands hold SRM handles, so a `ldstr` token stays correct even if
  the `#US` heap is rebuilt.

Offsets are computed **once**, at write time. The encoder widens short
branches to a fixpoint (never shrinking inside the loop), recomputes
`maxstack` with a worklist over the control-flow graph, chooses the body
header and EH format afresh, keeps `InitLocals` and the clause order, and
aligns fat bodies and EH sections to 4 bytes (chapter 3, section 11).

**The insertion rule.** Inserting block `P` "before instruction `I`" moves
every reference to `I` as a **start** onto `P`'s first instruction: branch and
`switch` targets, try/handler/filter starts, and scope starts. References to
`I` as an **end** stay on `I`. The method's outermost scope ends at
`EndOfBody`, so it grows on its own. Without this retargeting, the lab got
`Abs` hits of `2 2 1 0 0` instead of `2 2 1 1 2`. `Guarded` threw
`InvalidProgramException`, and ILVerify still said "All Verified" (chapter 7,
section 7.2). The rule is applied in exactly one place.

### 4.5 Where probes go

- **Line probes.** One probe before the first instruction of every **visible**
  sequence point, in every method that has a body (RVA ≠ 0) and is not
  `[Intrinsic]`. Sites are decided from the PDB only, never from attributes,
  names or IL shapes (chapter 5, section 0).
- **Exclusions.** `[ExcludeFromCodeCoverage]` on a method, type, accessor or
  the assembly removes its probes. The exclusion propagates to generated code
  through `[AsyncStateMachine]`, `[IteratorStateMachine]`, `<M>b__`, `<M>g__`,
  `<>c__DisplayClass` and F# `name@line`. It is not inherited by derived types
  (chapter 5, section 5).
- **F# `inline` bodies** get no probes. Their call sites are inlined, so the
  body only runs through reflection. Their lines are reported as
  `not-measurable` (chapter 5, section 2.6).
- **Tail calls.** A probe goes before the sequence point, which places it
  before any `tail.` prefix. Nothing is ever inserted between `tail. call` and
  `ret`, and `tail.` is never dropped: dropping it passed ILVerify and crashed
  at run time (chapter 3, section 11). A sequence point that starts at that
  `ret` gets no probe and is reported as `not-measurable`.
- **No exit probes.** Probes go only at sequence-point starts.
- **Branch probes** (slice 7, off until then). Each conditional branch or
  `switch` inside a visible range gets one probe per outcome. The fall-through
  probe goes right after the branch. The taken probe goes in a trampoline
  (`probe; br target`) in the same protected region. Branches in hidden ranges
  are not counted: await completion checks, delegate caches and F#
  decision-tree tests.

Probe ids are deterministic. Id 0 is the canary. The remaining ids follow
MethodDef token order, then original IL offset, then kind (line before
branch).

### 4.6 What is added to the metadata

We use chapter 2's design A, which keeps every existing token stable, with a
re-serializer (chapter 2, section 2.11):

- **Existing rows** are copied in their original order, so every RID, and so
  every token in IL, signatures and the PDB, stays valid by construction. New
  rows are **appended**: `<CodingAdventures.Coverage>Probes` after the last
  TypeDef, with its Field and MethodDef runs after the last existing rows,
  never inside `<Module>` or another type's run. The `<` makes the name
  unspeakable in C# and F#; the reserved prefix is how `AlreadyInstrumented`
  is detected.
- **Heaps** may be rebuilt by SRM, so the model holds handles. `#US` keeps its
  order and `ldstr` tokens are remapped through handles, never patched.
- **Sorted tables** stay sorted and the `Sorted` mask truthful. FieldRVA data
  and managed resources (including F#'s `FSharpSignatureData` and
  `FSharpOptimizationData`) are copied byte for byte. `.rsrc` is re-encoded
  from a parsed tree, because its entries hold RVAs.
- **The PDB** gets an empty `MethodDebugInformation` row per added MethodDef
  and new `#Pdb` row counts (chapter 4, section 4.8).

### 4.7 Identity and determinism

A rewritten module is a different module (chapter 7, section 7.3):

| Field | Rule |
| --- | --- |
| MVID, COFF TimeDateStamp | new, from a content hash |
| Reproducible debug entry | kept, and true again |
| PDB ID | `BlobContentId.FromHash(SHA-256(PDB with its ID zeroed))` |
| CodeView | GUID and stamp = the PDB ID; path = **file name only** |
| PdbChecksum | SHA-256 of the new PDB with its ID zeroed |
| PE checksum | recomputed if the input had one, 0 if it was 0 |
| Assembly name, version, culture, public key | **unchanged**: binding depends on them |

The PDB is serialized with a zero ID, hashed, and the ID patched in. The DLL
is serialized through `ManagedPEBuilder`'s `deterministicIdProvider`, which
hashes the content and patches the MVID and stamp, as Roslyn does (chapter 4,
section 4.8). No path enters the output, so the bytes do not depend on where
they were written. The new MVID is one of two independent guards against hits
from the wrong copy (exit 4). The canary is the other.

### 4.8 The probe plan file

`<Module>.probes.json` is the only record of what probe *i* means. Coverlet
kept that mapping in MSBuild state (chapter 6, exercise 6). Ours lives in a
file, so the reporter can refuse a stale or foreign snapshot. It is canonical
JSON (section 8.3):

```text
{ "format": "ca-dotnet-probe-plan/1",
  "probe_table": {                      <- hashed; the hash is compiled into
    "tool_version", "options",             the module as PlanHash()
    "input": { "module", "mvid", "dll_sha256", "pdb_id" },
    "configuration": "Debug",
    "documents": [ { "index", "name", "hash_algorithm", "hash" } ],
    "probes": [ { "id": 0, "kind": "canary" },
                { "id": 1, "kind": "line", "method_token": "0x06000002",
                  "method": "CSharpParser::Parse", "il_offset": 0,
                  "document": 1, "start_line": 41, "start_column": 9,
                  "end_line": 41, "end_column": 37 } ],
    "not_measurable": [ { "document": 1, "line": 77, "reason": "fsharp-inline" } ] },
  "probe_table_sha256": "…",
  "output": { "mvid", "dll_sha256", "pdb_id" } }
```

There is no hash cycle: `probe_table_sha256` is computed first and compiled
into the module, and only then is the module serialized and its identity put
in `output`. Document names under the repository root become
repository-relative with `/`. `/_/` path-mapped names are kept and marked
`path_mapped`. Anything else is kept and flagged.

---

## 5. Probe runtime

### 5.1 Flags, not `Interlocked` counters

Chapter 3, section 8.1 measured probe forms in a hot loop. The numbers are
ranges over two runs on a shared 4-vCPU VM:

| Form | ns/iter, 1 thread | ns/iter/thread, 4 threads | Counts |
| --- | --- | --- | --- |
| no probes | 0.82–0.84 | 3.7–4.1 | – |
| A. `Interlocked.Increment` | 24–40 | 126–171 | exact |
| C. call `Hit` (body = A) | 19–23 | 153–158 | exact |
| B1. non-atomic increment | 1.73–1.75 | 5.8–6.9 | **lossy** (90.2% in one run) |
| **D. flag store** | **0.64–1.84** | **4.2–10.7** | hit / not hit |
| E. test-then-flag | 1.1–1.7 | 6.0–9.0 | hit / not hit |

Atomic counters cost about 25–45 times as much in a tight loop, and more under
contention, because all cores fight over one cache line. Line coverage only
needs to know whether a point was reached. **Decision: the default mode is
`flag`, form D.**

```text
ldsfld   int32[] '<CodingAdventures.Coverage>Probes'::F   7E tt tt tt tt
ldc.i4   <id>                                             1, 2 or 5 bytes
ldc.i4.1                                                  17
stelem.i4                                                 9E
```

That is 8–12 bytes, 3 extra stack slots, no branch and no call. Racing writers
all store `1`, so nothing is lost. We keep the measured `int32[]`; a `byte[]`
would need its own measurement. **Not E:** its 4-thread range overlaps D's, and
it puts a branch inside every probe. **Not C:** C matched A only because the
JIT inlined `Hit`, and our BUILDs run Debug, where optimizations are off (not
measured, so not assumed).

**`count` mode** (form A) exists for the hit oracle (section 9) and for
diagnosis, because exact counts catch placement bugs that flags can hide. It is
never the BUILD default.

### 5.2 The generated type

```text
.class private abstract sealed '<CodingAdventures.Coverage>Probes'
  .field static assembly initonly int32[] F     length = probe count
  .cctor                         F = new int32[N]
  static void     Canary()       F[0] = 1
  static int32[]  Snapshot()     a copy of F
  static string   PlanHash()     ldstr "<probe_table_sha256>"
```

The type holds no I/O and no handles. It references no other type of ours and
registers itself nowhere. Its array is the one piece of ambient state the
scheme needs: a probe is a few IL instructions with nowhere to pass a
parameter (chapter 6, lesson 1). VER00 §8.6.4 forbids mutable statics so that
a library cannot hide or intercept *capabilities*. This array holds integers
and grants no authority. We record it as a reviewed deviation from that rule,
not an oversight.

### 5.3 Probe 0, the canary

The harness calls `Canary()` immediately before `Snapshot()`. A snapshot with
`F[0] == 0`, or a loaded module without the probe type, means the run used an
**uninstrumented** or different copy: exit 3, never "0%". The canary and the
MVID are independent checks, each with its own negative control.

### 5.4 A probe never throws

Probes run inside user `try` blocks, including the compiler's catch-all in
async `MoveNext`, where a thrown probe would silently fault a `Task` (chapter
3, section 8). So the array is created in the type initializer before any
probe can run, every id is below its length by construction (verified by the
structural check), and probes use no overflow-checked arithmetic.

---

## 6. Explicit harness flush

### 6.1 The contract

```csharp
// packages/csharp/coverage-harness: capabilities []
public interface IHitSink { SinkResult Accept(CoverageSession session); } // durable on return
public sealed record CoverageSession(string Format /* "ca-coverage-hits/1" */,
    Delivery DeliveredBy /* SessionEnd | ProcessExitFallback */,
    IReadOnlyList<ModuleSnapshot> Modules);
public sealed record ModuleSnapshot(string Module,
    ModuleStatus Status /* Ok | LoadedWithoutProbes | NotLoaded */,
    Guid LoadedMvid, string PlanHash, int LoadCount, ReadOnlyMemory<int> Flags);
```

The harness's configuration lists, for each planned module, the assembly name,
the expected instrumented MVID and the probe type name. The harness enumerates
the assemblies of every `AssemblyLoadContext` and matches modules **by name
and MVID**. It then calls `Canary()` and `Snapshot()` on that one named type,
through reflection, and ORs the results when the same module is loaded more
than once. Reflection is the narrowest bridge available, because the probe type
is internal to a module the harness cannot reference at compile time. This one
use is a recorded exception (section 14, question 2).

### 6.2 vstest: which hooks run, and in what order

The adapter is a vstest **in-process data collector** (`InProcDataCollection`),
loaded by the runsettings `<InProcDataCollectionRunSettings>` element. The
testhost's own code fixes the order (chapter 6, section 6.2: `BaseRunTests.cs`
lines 230–238 at vstest `v17.12.0`):

```text
testhost                                            vstest.console
--------                                            --------------
TestSessionStart   adapter: read config; optional
                   ProcessExit fallback; force-JIT
                   (verification layer 5)
... tests run; probes set flags ...
finally {
  SendSessionEnd()   in-proc TestSessionEnd:
                     Canary(); Snapshot() per module;
                     sink.Accept(): temp, fsync, rename
                     -- returns only when durable --
  RaiseTestRunComplete()  -- TestExecution.Completed -->  receive
}                                                         EndSession
                                                          wait T ms, SIGKILL
```

The snapshot is durable **before** `TestExecution.Completed` leaves the
testhost, and vstest cannot start its countdown before that message arrives.
That is a happens-before edge, not a timing margin. The same edge is why
`coverlet.collector` survives timeout 0 (chapter 6, timeline C).

If `TestSessionEnd` fails, the sink returns an error value and the adapter
logs it through vstest's diagnostic trace. No snapshot file then exists, so the
report says **no data** (exit 2). The adapter never fails or changes a test
result.

**To verify first in slice 4:** how an in-process collector receives its
configuration in vstest 17.12.0. We expect the collector's `<Configuration>`
element through `TestSessionStartArgs`. If it does not arrive that way, the
fallback is one environment variable, declared as
`env:read:CA_DOTNET_COVERAGE_CONFIG`.

### 6.3 Microsoft.Testing.Platform

No project uses MTP. When one does, the adapter is an
`ITestSessionLifetimeHandler` that snapshots in `OnTestSessionFinishingAsync`,
in the test process, before the session ends. Under MTP a plain run is one
process that exits on its own, and a controller waits for its child without a
timer (chapter 6, section 6.3). MTP's coverage messages were "Under
discussion" at `749b86635067`, so this is a later slice, pinned to the MTP
version then in use.

### 6.4 `ProcessExit` is a fallback that warns

If enabled, a `ProcessExit` handler registered at `TestSessionStart` does
nothing when the session-end flush succeeded, and otherwise attempts the same
snapshot with `DeliveredBy = ProcessExitFallback`. That data was exposed to the
very race this tool removes.

**Decided by the owner (question 3): fail in CI, warn locally.** When a module's
hits arrived only through the fallback:

- under `FallbackPolicy.Fail` the module is exit 2, `NO COVERAGE DATA:
  delivered only by the ProcessExit fallback (policy fail)`;
- under `FallbackPolicy.Warn` the report computes the fraction and prints
  `WARNING: delivered by ProcessExit fallback (session-end flush did not run)`.

"CI" is never detected by the tool. `coverage-report` takes the policy as a
**required** field of its options, with no default, and reads no environment.
The CLI maps a required `--on-fallback fail|warn` onto it and reads no
environment either: its manifest has no `env:read`. The choice is made by the
outermost boundary, the workflow. `.github/workflows/ci.yml` sets
`CA_DOTNET_COVERAGE_ON_FALLBACK: "fail"` in the `env:` of the job that runs
BUILD files (where #22521 puts `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT`), and each
BUILD expands it into the flag, with `warn` as the local default (section
7.1). The variable is read by the BUILD script, which is boundary code, and by
nothing below it. Because a missing variable degrades to `warn`, a pin test,
`code/scripts/tests/test_ci_dotnet_coverage_fallback_policy.py`, fails if
`ci.yml` stops setting it, and every report records `fallback_policy` and
prints it in its evidence line, so a CI log that says `warn` is visible.

---

## 7. Application boundary

### 7.1 The CLI

`code/programs/csharp/dotnet-coverage` has two subcommands. It never runs
`dotnet test` itself, so it needs no process authority.

```text
dotnet-coverage instrument --test-output <dir> --test-assembly <name>
    --module <name> [--module <name> ...]     required; no "all modules" default
    --configuration Debug|Release --out <dir>  (absent or empty; disjoint
                                                from --test-output)
  -> <out>/instrumented/<Module>.{dll,pdb,probes.json}
     <out>/stage/…   <out>/coverage.runsettings   <out>/snapshots/ (empty)

dotnet-coverage report --run <dir> --threshold line=<0..100>
    --on-fallback fail|warn                    required; no default (6.4)
    [--sources <package-root>]
  -> <dir>/report.json, a summary on stdout, an exit code (section 8.1)
```

A migrated BUILD has four steps. BUILD_windows has the same steps in `cmd`
syntax:

```sh
dotnet build tests/T/T.fsproj --disable-build-servers -c Debug --artifacts-path .artifacts
dotnet $TOOL instrument --test-output .artifacts/bin/T/debug --test-assembly T \
    --module CodingAdventures.CSharpParser --configuration Debug --out .coverage
dotnet test .coverage/stage/T/debug/T.dll --settings .coverage/coverage.runsettings
dotnet $TOOL report --run .coverage --threshold line=80 --sources . --on-fallback "${CA_DOTNET_COVERAGE_ON_FALLBACK:-warn}"
```

The build tool runs each BUILD line as its own shell, so the default is
written on the `report` line itself. BUILD_windows does the same in one `cmd`
line: `if defined CA_DOTNET_COVERAGE_ON_FALLBACK (… --on-fallback
%CA_DOTNET_COVERAGE_ON_FALLBACK%) else (… --on-fallback warn)`; a `set` on an
earlier line would not reach it.

How `$TOOL` gets built before a package's BUILD runs is open (section 14,
question 7). The build tool's .NET resolver follows only `ProjectReference`s
in project files at the package root (`parseDotnetDeps` in
`internal/resolver/resolver.go`), and a library must not reference its own
coverage tool.

**A CLI, not an MSBuild task.** A task runs inside an MSBuild node with the
whole build's authority, so it cannot be granted less, and it passes state
through MSBuild properties, which is how coverlet lost the identity of its hit
indexes. A process has its own manifest, exit code and observable file opens.

### 7.2 Staging: never instrument in place

`instrument` copies the test output directory into `<out>/stage/` and
**creates** the instrumented `<Module>.dll` and `.pdb` there instead of the
copies. `bin/` and `.artifacts/` are opened read-only and never changed: there
is nothing to restore and no half-written DLL for a parallel run to load
(chapter 6, lesson 6). Since the run loads only staged files, the
"uninstrumented copy on clean artifacts" failure (lesson
`coverlet-project-reference-coverage-needs-a-prebuild-on-clean-artifacts.md`)
cannot occur, and the canary would report it if it did. Staging uses
**copies, not hard links**, so a test writing into its output directory cannot
write into the real build output. The stage keeps the original's **depth**
below the package root (`.artifacts/bin/T/debug` →
`.coverage/stage/T/debug`) for tests that walk up from
`AppContext.BaseDirectory`. The pilot measures whether that is enough.

### 7.3 Atomic writes

Following chapter 7, section 7.6: create `.<name>.tmp-<random>` exclusively,
write, fsync, re-open and check its SHA-256 against the library's bytes, then
rename **PDB, then DLL, then plan**. The plan is the commit record: a crash
between renames leaves no plan, which `report` rejects, and never a new DLL
beside an old PDB. On failure only our own temporaries are deleted. The
collector writes its snapshot the same way before `TestSessionEnd` returns,
with two differences that keep it inside its grant (section 7.4): its temporary
name is fixed, `.<snapshot>.tmp`, created exclusively, so it needs no
randomness; and it never deletes. A temporary left by a failed flush stays in
`snapshots/`, where `report` ignores it for the verdict and lists it as
evidence. `--out` must be absent or empty at `instrument`, so no leftover
survives into the next run.

### 7.4 Capability declarations

The four libraries declare `"capabilities": []`, with the justification "pure
transformation of injected byte sources into injected sinks; no filesystem,
clock, randomness, environment, process, network or console". The generated
probe type has no manifest of its own and calls nothing except, in `count`
mode, `Interlocked.Increment`.

`programs/csharp/dotnet-coverage`. Targets are relative to the program. Each
`packages/csharp/` row has twins for `packages/fsharp/`, `programs/csharp/`,
`programs/fsharp/` and `programs/dotnet/`:

| Pair | Declared ceiling | Why |
| --- | --- | --- |
| `fs:list`, `fs:read` | `../../../packages/csharp/*/**/bin/**`, `../../../packages/csharp/*/.artifacts/**` | enumerate and copy the one `--test-output` directory, and read the target module's DLL and PDB; read-only |
| `fs:read` | `../../../packages/csharp/*/**/*.cs` (and `*.fs`, `*.fsi`) | `--sources` only: hash the exact documents the PDB names |
| `fs:create`, `fs:write` | `../../../packages/csharp/*/.coverage/**` | the run directory and its artifacts |
| `fs:delete` | `../../../packages/csharp/*/.coverage/**/.*.tmp-*` | our own temporary files after a failure, nothing else |
| `rand:read` | `*` | temporary file names only |
| `stdout:write` | `*` | evidence lines and errors |

`packages/csharp/coverage-vstest-collector`, loaded into the testhost, is the
**second binding site**. *Decided by the owner (question 1):* it is accepted,
and its grant is **one directory, create and rename only**, declared in its
own `required_capabilities.json`:

| Pair | Declared ceiling | Why |
| --- | --- | --- |
| `fs:create` | `../../csharp/*/.coverage/snapshots/*` (and twins) | create the temporary snapshot exclusively, and the final name by rename |
| `fs:write` | `../../csharp/*/.coverage/snapshots/.*.tmp` (and twins) | write bytes only through the handle that its own exclusive create returned; it never opens an existing file |

Nothing else: no `fs:read`, `fs:list` or `fs:delete`, no `rand:read`, no
`env:read`, no process or network authority. At run time the binding opens a
descriptor for the one directory that the runsettings name and creates and
renames only directly beneath it, with no `..`, no separators in names and no
symlink traversal; the static ceiling is a pattern only because one collector
serves every package. Spec 13's vocabulary has no `rename`. Until it does, the
manifest records the rename of its own temporary to its final name as a
declared note on the `fs:create` entry, and the capability analyzer's handling
of `File.Move` in this package is recorded as a coverage gap, not a pass. If
slice 4 finds that runsettings configuration does not reach an in-process
collector (section 6.2), the `env:read:CA_DOTNET_COVERAGE_CONFIG` fallback would
widen this grant, so it needs a fresh owner decision before it is declared.

**Least authority (rule 18).** The declared targets are patterns because one
tool serves about 320 packages. At run time the CLI opens a descriptor for
`--test-output` and resolves every path beneath it with no `..` and no
symlink traversal. It writes only beneath the `--out` descriptor. The input and
output directories are checked for disjointness by descriptor identity, never
by string prefix (VER00 §8.6.4). One grant is wider than "exact files": reading
a whole directory, which staging needs. That grant is read-only.

**Generation gap (rule 17).** There is no C# capability lane yet; the
TypeScript lane is D21a. Until one exists, `IByteSource`, `IArtifactSink` and
`IHitSink` are hand-written narrow interfaces, and the two boundary packages
hold hand-written bindings. Both READMEs record the gap. The interfaces are
shaped so that a generated lane can replace the bindings without changing any
library.

### 7.5 Checks on the checks (rule 19)

| Layer | Check | Negative control |
| --- | --- | --- |
| static | our own reader scans each library DLL's MemberRefs and TypeRefs and refuses `File*`, `FileStream`, `Directory*`, `Environment`, `DateTime.Now`/`UtcNow`, `Stopwatch`, `Random`, `RandomNumberGenerator`, `Process`, `Socket`, `HttpClient`, `Console`, `Thread`, `Task.Run` | a fixture library that calls `File.ReadAllBytes` is refused |
| doubles | the instrumenter runs with a source and a sink that refuse every call | the result is `SinkFailed` or an input error; nothing is thrown, nothing is retried |
| sandbox | the CLI runs under `strace -f -e trace=%file` on the pilot packages; every open and rename must match a grant | a CLI build that also opens `~/.bashrc` is flagged |
| repo | the existing capability analyzer runs over both boundary packages | an undeclared `File.Delete` fails it |

An analysis that cannot resolve a call is reported as unresolved, never as
clean.

---

## 8. Reporter and gate

### 8.1 Exit codes

| Code | Meaning | Example |
| --- | --- | --- |
| 0 | coverage computed; every module at or above its threshold | `CodingAdventures.CSharpParser: line 287/301 (95.34%) >= 80%` |
| 1 | coverage computed; some module below its threshold | `line 216/301 (71.76%) < 80%` |
| 2 | **no coverage data**: no snapshot, or an unreadable one | `NO COVERAGE DATA: no snapshot from the test session` |
| 3 | **not instrumented**: refused, loaded without probes, canary missing, no probe sites, or a source changed since build | `NOT INSTRUMENTED: …CSharpParser loaded without probes` |
| 4 | **identity mismatch**: loaded MVID ≠ planned output MVID; plan hash differs; snapshot length ≠ probe count; plan fails its own hash | `IDENTITY MISMATCH: snapshot MVID 1f… != instrumented 7c…` |
| 5 | tool fault: a verification layer failed, or an internal invariant broke | `TOOL FAULT: VerificationFailed(force-jit, …Parse)` |
| 64 | usage error | `--module is required` |

`instrument` uses 0, 3 (with the refusal code), 5 and 64.

**Precedence.** When several modules fail in different ways, the most severe
code wins: 64 > 5 > 4 > 3 > 2 > 1 > 0. Data that may belong to another build
(4) must never pass as an under-tested package (1). Each module's own line is
printed whatever the overall code is.

**`NotLoaded` is not "no data".** If the session ran but the tests never loaded
the library, its lines are unhit. The report prints `module never loaded by
the tests` and exits 1 when that puts the module below its threshold. That is
a true statement about the tests, unlike coverlet's 0%.

With `--on-fallback fail`, a module whose data arrived only through the
fallback is exit 2; with `--on-fallback warn`, it is computed and warned about
(section 6.4).

### 8.2 The line rule, written down

We adopt coverlet's rule (chapter 4, section 4.5; `Instrumenter.cs` lines
641–659 at v6.0.2) deliberately, so the numbers stay comparable:

1. A **coverable line** is `(document, line)`, never a bare number. Each
   visible sequence point that has a probe makes every line from `StartLine`
   to `EndLine` of its document coverable.
2. A line is **covered** when any of its probes fired. A probe fires when
   control reaches its sequence point's first instruction, either by falling
   through or by a branch (retargeting makes the branch case work).
3. Hidden sequence points (`0xFEEFEE`) make no line.
4. `not_measurable` lines (F# `inline` bodies, a tail-call `ret`) are listed
   and left out of both numerator and denominator.
5. Coverage is the **exact fraction** `covered / coverable`. The gate is
   integer arithmetic: it passes when `covered × 100 ≥ threshold × coverable`.
   The displayed percentage is truncated to two decimals and never decides
   anything.
6. Every selected module must meet the threshold on its own. That is coverlet's
   default `minimum` statistic. A module with zero coverable lines is exit 3,
   because a gate on nothing is a misconfiguration.

So (chapter 4, section 4.5): a multi-line statement is several lines, two
statements on one line are one line, a `?:` chain is one line, and in Debug,
braces are lines.

**Configuration is recorded.** Debug's `Abs` has 5 lines and Release's has 3.
The report records `configuration_declared` (command line) and
`configuration_observed` (`Debug` if `DebuggableAttribute` has
`DisableOptimizations`, else `Release`); `instrument` refuses a mismatch.
**Sources:** with `--sources`, each document under that root is hashed against
its PDB hash, and a mismatch is exit 3. Documents outside the root, and `/_/`
documents, are listed as `not checked`, never as verified.

### 8.3 Canonical JSON and evidence lines

`report.json`, the plan and the snapshot are canonical JSON: UTF-8, `\n`,
two-space indentation, a final newline; keys sorted by UTF-16 code units (as in
RFC 8785); integers only (fractions as `{"covered": 287, "coverable": 301}`);
arrays in a defined order (modules and documents by ordinal name, lines
ascending, probes by id); and no timestamps, host names, absolute paths,
process ids or per-run GUIDs. The report records `format` (`ca-dotnet-coverage-report/1`), the tool and
line-rule versions, both configurations, the threshold, each module's input
and output identity and its plan hash, the delivery path, the
`fallback_policy`, the per-document `covered`/`uncovered`/`not_measurable`
lines, branch counts when they were
measured (always with `gating: false`), and the verdict. The same inputs give
byte-identical reports. The snapshot (`ca-coverage-hits/1`) stores flags as a
lowercase hex string of the bit-packed array, least significant bit first,
with its length checked against the probe count.

The triage of #22497 needed `-v:d` to see what had happened. Every run of this
tool prints, at normal verbosity:

```text
dotnet-coverage: CodingAdventures.CSharpParser: instrumented 412 probes (Debug, plan 3f9a1c2e)
dotnet-coverage: CodingAdventures.CSharpParser: snapshot at session end (canary ok, 1 copy)
dotnet-coverage: CodingAdventures.CSharpParser: line 287/301 (95.34%) >= 80% PASS
```

---

## 9. Verification layers

In the lab, ILVerify passed a program the JIT rejected, and it passed a broken
PDB (chapter 7, section 7.7). So the layers below are independent and run
cheapest first. Each one has a **negative control** that must keep failing in
a known way.

| # | Layer | Runs | Negative control |
| --- | --- | --- | --- |
| 1 | **Re-read** with a fresh reader: PDB ID, PdbChecksum, a new MVID, Reproducible, CodeView = file name | every `instrument`, in memory and again from disk | flip one PDB byte; `PdbChecksum` must fail |
| 2 | **Structural diff**: every row, heap entry, resource and body equals the input, except where the plan says it changed | every `instrument` | a writer variant that drops one `CustomAttribute` row must fail |
| 3 | **PDB validation**: first scope `[0, codeSize)`; scopes nest; every offset (sequence points, scopes, hoisted scopes, async stepping) on an instruction boundary below the code size; one MDI row per MethodDef | every `instrument` | the four mutants of chapter 7, exercise 6, each failing with its own check name |
| 4 | **ILVerify** (`dotnet-ilverify` 9.0.0, pinned) | tool suite; pilot outputs | the `--bad` probe (only `ldc.i4`) must be rejected |
| 5 | **Force-JIT**: `RuntimeHelpers.PrepareMethod` on every method, by the collector at `TestSessionStart`; any failure is exit 5 | every BUILD in the pilot and wave 1, then decided by cost (question 4) | the `--no-retarget` variant must throw `InvalidProgramException` on `Guarded`, which layer 4 passes |
| 6 | **Differential test run**: original and staged builds; the TRX pass and fail sets must match | tool suite; each pilot and wave PR | a throwing probe variant must change the sets |
| 7 | **Hit oracle**: C# and F# fixtures, Debug and Release, F# `--tailcalls±`, with hand-derived expected counts (`count` mode) and sets (`flag` mode) per probe | tool suite | `--no-retarget` must give `2 2 1 0 0` and fail |
| 8 | **Second reader**: dumps from the Python decoders compared with ours | tool suite; pilot outputs | a dump with one shifted sequence point must fail |
| 9 | **Fuzzing** of both readers (section 9.2) | tool suite (bounded); scheduled build (longer) | a reader variant that lets `IndexOutOfRangeException` escape must fail |

Generic methods are force-JITted with instantiations that satisfy their
constraints. A method that cannot be instantiated is listed as
`not force-jitted`. It is never counted as passed.

**The fixture corpus** covers every row of chapter 5's summary table:
auto-properties, records, lambdas, local functions, iterators, async, switch
expressions, `using`/`lock`/`foreach`, `stackalloc`, `checked`,
`#line hidden` and `[ExcludeFromCodeCoverage]`; and for F#, module values,
tail calls, closures, unions, `match`, `inline`, `seq`, `task`, `async` and
`use`. It also covers chapter 3's offset-hostile shapes: tiny-to-fat
promotion, branch widening at the boundary, `switch` tables, filters, fault
clauses, a `catch` handler that starts with a non-empty stack, and Release
sequence points at a non-empty stack.

**What runs where.** Layers 1–3 take milliseconds and run on every
instrumentation. Layer 5 adds JIT time inside the test process. Layers 4 and
6–9 run in the tool's own BUILD and in each pilot and wave PR. Before wave 1, a
**no-op sweep** runs layers 1–3 and 8 over every module the waves will touch,
to find copy-through gaps before any gate depends on the writer.

### 9.1 The Python decoders as a second reader

`code/packages/python/clr-pe-file` and `clr-bytecode-disassembler` become an
independent reader in another language (chapter 7, section 7.10). First they
need the fixes in #22510 (`ResolutionScope` tags, the ignored `GENERIC` flag,
RVA-0 methods aborting the decode, missing element types, HeapSizes 0x40,
`#-`, zero-fill RVA mapping) and in #22512 (`0x01` as `ldnull`,
`call`/`callvirt` token kinds, ~40 opcodes, no prefixes, no EH), plus new
issues filed at slice 6: an opcode table generated from `opcode.def`, EH
sections, the debug directory and a Portable PDB reader (chapter 4's
`decode_sp.py` is a seed). Both readers emit one canonical dump,
`ca-clr-dump/1` (tables, heaps by handle, instruction lists, EH clauses,
sequence points, scopes, CDIs), compared byte for byte. Until #22510 and #22512
close, layer 8 is reported as **not run**, never as passed.

### 9.2 Fuzzing under a single-typed-error rule

Mutants of `Plain.dll` drew five exception types out of the Python PE decoder,
and 78% of them decoded "successfully" (chapter 7, section 7.8). Both readers
follow these rules:

1. **One error type.** The C# reader returns `Malformed(offset, reason)`. The
   Python reader raises only `MalformedImageError(offset, reason)`. Any other
   exception is a reader bug and fails the run.
2. **No hang.** Every read is bounded by a **work counter** with a budget
   proportional to the input length. Wall-clock time is never the bound:
   timing-dependent tests are one of #22497's causes.
3. **No unbounded allocation.** A size is checked before it is allocated
   (`rows × rowSize ≤ stream size`), signature nesting is capped, and element
   counts are bounded by the bytes that encode them. The harness asserts that
   allocation stays at or below `k × input length + c`, using
   `GC.GetAllocatedBytesForCurrentThread` in C# and `tracemalloc` in Python.
4. **Same corpus, replayable.** The seeds are the fixture corpus, built from
   source during the test. Mutation uses the `test-bootstrap` fuzz engines
   (VER06h for C#, and the Python counterpart) with `SplitMix64` seeds. The only
   committed artifacts are minimized reproducers, stored as hex in JSON.
5. **Differential.** When both readers accept a mutant, their dumps must be
   identical. A disagreement is a bug, and it gets filed.

---

## 10. Migration plan

### 10.1 Coexistence

At every commit on `main`, each package is gated by **exactly one** of coverlet
or this tool, never both and never neither (as in B06c). The 90 phantom-gate
packages are the only exception: they have no gate today, and they go straight
to ours. A package drops every coverlet reference in the **same** commit that
adds ours.

### 10.2 The ratchet: `coverlet_legacy_policy.py`

This is modelled on B06b's per-manifest ratchet. `code/specs/data/coverlet-legacy/`
holds one shard per package directory that still uses coverlet, named from its
path (`code__packages__fsharp__csharp-parser.json`). Each shard lists, sorted,
its `project_files` (a `coverlet.*` `PackageReference` or a coverlet
property), its `build_files` (`CollectCoverage`, `Threshold*`, `Include`,
`Exclude`, `CoverletOutput*` or `--collect:"XPlat Code Coverage"`), and its
`other_files` (any other tracked file naming coverlet, such as
`fsharp/conduit/tools/run-tests.sh`). `code/scripts/coverlet_legacy_policy.py`,
tested in `code/scripts/tests/test_coverlet_legacy_policy.py` and run in the
same CI step as the vitest ratchet, fails when:

- a file uses coverlet and no shard lists it;
- a shard lists a file that no longer uses coverlet (the set only shrinks);
- a shard names a missing or untracked path;
- with `--base-ref origin/main`, a shard names a file that the base did not.

It **lands with the pilot (slice 6)**, because before that a new .NET package
has nothing else to use. In the same PR the scaffold generator
(`code/programs/typescript/scaffold-generator`), which today writes coverlet
into every new .NET package, switches to the new BUILD shape. Each wave PR
deletes its shards in the commit that deletes the references, so concurrent
waves delete disjoint files and do not conflict.

### 10.3 Waves

| Wave | Packages | Purpose |
| --- | --- | --- |
| 0, pilot | `fsharp/csharp-parser` and `fsharp/resistor` (both failing in #22497), `csharp/cli-builder` | prove the shape on F# and C#. cli-builder adds iterators, a 60% floor and two explicitly excluded referenced assemblies |
| 1 | the 90 phantom-gate packages, ~15 per PR, leaf-first | turn on real gates, and add tests where a package falls below its floor |
| 2 | ~20 odd shapes: `fsharp/logic-gates` (Release), the 12 `ContinuousIntegrationBuild` projects, `csharp/board-vm-protocol` (`net10.0`, separate coverage-adapter project, 95%), `fsharp/conduit` (#11859) | find the edge cases before the bulk |
| 3…n | the remaining ~200, ~20 per PR, leaf-first, generated by script from the shards | bulk migration |

Every wave PR carries the deleted coverlet lines, the new BUILD and
BUILD_windows, the deleted shards, and at least one passing run at
`VSTEST_TESTHOST_SHUTDOWN_TIMEOUT=0`. Pilot and wave-2 PRs also record the
parity comparison of section 12. **Project files change once, and only by
deletion:** the two `coverlet.*` references and any coverlet
`<Include>`/`<Exclude>` go. Nothing is added, because the runsettings name the
collector and `--module` moves module selection into the BUILD.

### 10.4 Removal order

1. Per wave: the package's coverlet references, properties, BUILD flags and
   shard go together.
2. After the last shard: delete `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT: "30000"`
   from `.github/workflows/ci.yml` and its pin test
   `code/scripts/tests/test_ci_vstest_shutdown_timeout.py`. Our flush does not
   depend on the timeout, as the slice 4 test at timeout 0 shows.
3. Point the build tool's `COVERAGE NOT COLLECTED` diagnosis
   (`internal/reporter/coverage.go`, from #22521) at our exit codes 2–4
   instead of coverlet's output.
4. Delete `code/specs/data/coverlet-legacy/`, and keep the ratchet as an
   absolute rule that no tracked file names coverlet, as a permanent
   regression guard.

---

## 11. Smallest validated slices

Each slice is one PR with its own tests, is useful on its own, and leaves CI
green. The tool's packages cannot measure themselves before slice 4. Until
then their BUILDs run tests ungated, with a comment naming slice 4, which turns
on a self-hosted 95% gate (question 6).

1. **Reader and no-op round trip** (`clr-image-model`). Read PE, CLI header,
   all tables and heaps, bodies with EH, the debug directory and the portable
   PDB into the instruction model, with typed `Malformed`, fuel and allocation
   guards. Write the model back through SRM. On the C# and F#, Debug and
   Release fixtures, a no-op round trip must be **structurally equal** (layer
   2), pass layers 1 and 3, and get identity per section 4.7. Byte identity
   with the input, after identity normalization, is recorded per fixture as a
   fact but not gated, because Roslyn and F# lay out PE files differently. The
   slice also contains the refusal classifier (one fixture per reason), the C#
   fuzz harness and the `ca-clr-dump/1` dumper. *Useful alone:* a verified .NET
   assembly reader and dumper.
2. **Instrumenter.** First the probe type with zero probes, which must pass
   layers 1–5. Then line probes under the insertion rule, the plan, `flag` and
   `count` modes, the hit oracle and every negative control of section 9.
3. **Reporter.** Plan and snapshot in, canonical report out: the line rule,
   exit codes, precedence, and every failure built with doubles (stale
   snapshot, wrong MVID, canary 0, length mismatch, `NotLoaded`).
4. **Harness, collector and CLI.** Staging, atomic sinks, runsettings, the
   collector, the fallback and its policy (with the `ci.yml` pin test of
   section 6.4), manifests and the checks of section 7.5. First,
   verify how the collector receives its configuration (section 6.2).
   **Acceptance:** on a scratch copy of `fsharp/csharp-parser`, 20 of 20 runs
   at `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT=0` report the correct fraction, while
   coverlet.msbuild reports 0% in the same setup.
5. **No-op sweep** over every module the waves touch, in a scheduled job. Each
   finding is fixed, or becomes a typed refusal, before slice 6.
6. **Pilot and ratchet**: wave 0, the ratchet, the scaffold generator, and
   layer 8 once #22510 and #22512 are fixed.
7. **Branch probes**, report-only, with fixtures for every row of chapter 5's
   summary table.
8. **MTP adapter**, only when a project adopts MTP.
9. **Waves 1…n**, then section 10.4.

---

## 12. What coverage numbers to expect against coverlet

We use coverlet's line rule, so for most packages the covered-line **sets**
should agree. Where they differ, the pilot attributes each difference to one of
these causes:

1. **Packages that read 0% because of the race** now read their real number.
2. **Phantom gates become real.** The 90 packages were never measured against
   their 80% floor, and some will fall short. The rule stays: add tests, never
   lower the floor.
3. **Module selection.** `--module` names exactly what is gated, so a package
   that relied on coverlet's default loses its referenced assemblies from the
   denominator. Lesson
   `a-test-project-reference-to-a-cli-adds-that-assembly-to-coverlet.md` shows
   such a module dragging a package below its floor.
4. **Compiler-generated code.** On top of the sequence-point rule, coverlet
   skips some generated methods and branches with Cecil pattern matchers tied
   to particular compiler versions (chapter 4, section 4.5). We decide from the
   PDB and the explicit links of section 4.5. Which packages move is unknown
   until the pilot diff.
5. **F# `inline` bodies** are outside our denominator. We expect coverlet to
   count them as unhit, so those F# packages should read slightly **higher**
   with our tool. Not measured.
6. **The boundary.** We compare exact integers, so a package exactly at its
   floor can flip either way relative to coverlet's rounded figure.
7. **Path-mapped PDBs.** Coverlet's "exclude assemblies without sources" can
   silently drop a `/_/` module (chapter 4, section 4.4). We never drop one.
8. **Branch and method percentages** are not comparable, and nothing gates on
   them.

**The bar:** for the pilot packages, the covered-line sets match except for
differences attributable to causes 3–7, each listed in the PR. Any unexplained
difference blocks wave 1. There is no percentage-parity promise beyond that.

---

## 13. Risks

- **The copy-through.** SRM gives readers and builders, not an editor. Anything
  copied wrongly is a silent change. Defences: layer 2 on every run, the no-op
  sweep before any gate depends on the writer, and typed refusals for anything
  unrecognised. No fallback keeps "our own tool"; this is the bet the owner's
  decision makes.
- **Staging.** Tests that locate files relative to their output directory may
  behave differently. The same-depth rule and layer 6 catch this per package.
  Staging also costs a copy of each test output directory on runners whose
  disk is tight.
- **One unread vstest detail**: how configuration reaches an in-process
  collector. The happens-before order itself was read, at a pinned revision.
- **Recorded deviations**: the static probe array (5.2), reflection in the
  harness (6.1), and a second binding site in the testhost (7.4, accepted by
  the owner with a one-directory create-and-rename grant).
- **Force-JIT cost** on large generated modules, such as the parsers, is
  unmeasured.
- **Windows.** Rename semantics, scanners holding files open, and `cmd` BUILD
  syntax have to be exercised in every wave. `fsharp/resistor` fails only in
  the Windows run (#22497).
- **Toolchain drift.** New C# and F# idioms can escape the fixtures, so every
  SDK bump rebuilds the corpus and runs layers 4–7.

---

## 14. Open questions for the owner

1. **A second binding site.** *Decided (2026-12-22): yes.* The collector shim
   is a second binding site with its own `required_capabilities.json`, and its
   grant is one directory, create and rename only (section 7.4). Widening it,
   including the `env:read` configuration fallback of section 6.2, needs a new
   decision.
2. **Reflection in the harness**, by exact type name and MVID. Accept it as a
   recorded exception, or require a shared contract assembly referenced by
   every instrumented module (chapter 2's design B, which changes each module's
   references)? *(Recommended: accept the reflection.)*
3. **The `ProcessExit` fallback in CI.** *Decided (2026-12-22): fail in CI,
   warn locally.* The policy is a required option of `coverage-report` and a
   required `--on-fallback` flag of the CLI; neither reads the environment.
   `ci.yml` chooses `fail` explicitly, and a pin test keeps it there (section
   6.4).
4. **Force-JIT in every BUILD** after wave 1, or only in the tool's suite and
   the scheduled build? To be decided from the pilot's cost.
5. **Phantom-gate packages below their floor.** Should we add tests inside the
   wave, even if wave 1 takes more PRs? *(Recommended: yes.)*
6. **The tool's own packages stay ungated until slice 4.** Is that acceptable,
   given that the alternative is putting coverlet into the packages that
   replace it? *(Recommended: yes.)*
7. **How BUILDs get the built CLI.** The options are:
   - (a) a dependency declared in the BUILD that the build tool learns to read;
   - (b) one `dotnet-coverage run` that owns the build and test steps, which
     needs `proc:exec:dotnet`;
   - (c) a wrapper script per OS.

   *(Recommended: (a).)*
8. **Branch coverage.** Should it stay report-only for good, or allow opt-in
   gates once the fixtures exist?
9. **ILVerify** is a pinned NuGet tool, used only in the tool's own suite.
   Should we keep it as layer 4, or replace it later with our own verifier?

---

## 15. What this spec does not claim

- That our numbers will equal coverlet's. Section 12 says what will differ and
  why, and the pilot measures it.
- That the collector's configuration path works as sketched. Slice 4 checks it
  first, and section 6.2 names the fallback.
- Any performance beyond chapter 3's loop measurements. Each pilot PR records
  BUILD wall time before and after.
- Protection for packages still on coverlet. Until their wave, the #22521
  stopgap remains their protection.
