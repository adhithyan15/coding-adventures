# B06d — An In-House .NET Coverage Instrumenter

**Status:** specification only, revision 2 (answers the round-1 adversarial
review). Nothing is implemented; code follows in the slices of section 11.

**Parent:** [B06](B06-zero-dependency-migration.md). The .NET twin of
[B06c](B06c-jvm-coverage-agent.md): it replaces `coverlet.msbuild` and
`coverlet.collector` for the repository's C# and F# packages with our own tool.

**Evidence:** the learning track `code/learning/language-tooling/dotnet-assemblies/`
(chapters 1–7), section 2's inventory, and vstest source at the tags of 6.2.

**Related:** #22497 (main's full build is red; `fsharp/csharp-parser` and
`fsharp/resistor` are attributed to coverlet), #22521 (the stopgap, still open:
references to files it adds are conditional on it merging), #11859
(`fsharp/conduit`'s quarantined gate), #22510 and #22512 (Python CLR decoder
bugs), [Spec 13](13-capability-security.md),
[VER08c](VER08c-grammar-driven-capability-analyzer.md).

---

## 1. Why this exists

Coverlet's MSBuild driver writes its hit array from a `ProcessExit` handler,
and a later MSBuild task reads the file. After the session ends, vstest waits
`VSTEST_TESTHOST_SHUTDOWN_TIMEOUT` ms (100 by default) and sends SIGKILL
(chapter 6, section 6.2). If the kill wins, no file exists, coverlet says so
only at verbose level, and the gate prints "0%" for a package whose tests all
passed. Measured (chapter 6, section 6.5):

| Configuration | Runs | Result |
| --- | --- | --- |
| coverlet.msbuild, default 100 ms, busy machine | 25 | 24 × 93.75%, **1 × 0%** |
| coverlet.msbuild, timeout `0` | 5 | **5 × 0%** |
| coverlet.collector, timeout `0` | 3 | 3 × 93.75% |

#22521 raises the timeout to 30 s and makes the build tool say "COVERAGE NOT
COLLECTED": rarer and visible, but the kill is still unconditional. The owner
has decided: **we build our own tool**; **project files change once**, from
coverlet straight to it; **no gate is lowered and no test is skipped**. The fix
is to hand the data over **before** telling vstest we are done.

---

## 2. What coverlet does for us today (measured)

On `origin/main` at `be1e70fbf09`, over every tracked `BUILD*`, `*.csproj` and
`*.fsproj` under `code/`:

| Fact | Count |
| --- | --- |
| Package directories whose BUILD files run `dotnet test` | 332 |
| BUILD files that run `dotnet test` (329 `BUILD` + 327 `BUILD_windows`) | 656 |
| …of which pass `/p:CollectCoverage=true` | 642, in 321 directories |
| `Threshold=` 80 / 95 / 90 / 60 / 30 (`ThresholdType` is always `line`) | 570 / 36 / 32 / 2 / 2 files |
| Project files naming `coverlet.msbuild` / `coverlet.collector` | 243 / 246 |
| Test projects on `Microsoft.NET.Test.Sdk` 17.12.0 / 17.10.0 | 332 / 1 (`csharp/Mosaic.Flux`) |
| Test projects under a `CollectCoverage` BUILD line / **without `coverlet.msbuild`** | 320 / **83** |
| BUILD files with `/p:Include=` / `/p:Exclude=` | 156 / 12 |
| Projects on MTP / strong-named / with `ContinuousIntegrationBuild` | 0 / 0 / 12 |
| Packages gating coverage on a Release build | 1 (`fsharp/logic-gates`, 95%) |

The testhost comes from Test.Sdk; **vstest.console**, which holds the kill,
from the SDK (CI pins 9.0.319, in the 17.14 line). The phantom count resolves
each `CollectCoverage=true` test line to its project and looks for a real
`coverlet.msbuild` reference (9 of the 83 have only `coverlet.collector`); a
second method agrees, and no `Directory.Build.*` names coverlet. The
ratchet's `--inventory` (10.1) reproduces these counts.

- **83 phantom gates:** `CollectCoverage` does nothing without
  `coverlet.msbuild` (lesson `collectcoverage-needs-a-coverlet-msbuild-dependency.md`).
- **Implicit module selection:** without `Include`, coverlet instruments every
  non-test assembly (lesson `net-coverlet-must-be-filtered-to-the-package-under-test.md`).
- **One shape:** line coverage against a fixed floor, vstest with xunit only,
  Debug except one package. Nothing reads coverlet's reports.

---

## 3. Goals, non-goals and threat model

**Goals.** Line coverage for C# and F# modules in Debug and Release, with a
written line rule (8.2) and a gate per module. Branch coverage report-only
(slice 7) until a branch corpus exists. **No race:** data leaves the test
process before the harness reports completion (6). **"No data" is never a
percentage.** **The build output is never touched:** tests run from a staged
copy. **Determinism:** the same input, tool version (which includes the runtime
and SRM versions) and options give byte-identical modules, plans and reports.
**No new third-party package** on the instrument or report path: SRM ships in
the `net9.0` shared framework, and the vstest object model is already restored
by Test.Sdk.

**Non-goals.** HTML or Cobertura reports; method metrics; exact hit counts in
normal runs; .NET Framework or Mono; profiler-based instrumentation (native
code per OS); embedded PDBs in v1 (none in the repo; a typed refusal).

### 3.1 Typed refusals

A refused module is `Refused(Reason, Detail)`, reported as **not instrumented**
(exit 3), never 0%. Detection rules: chapter 7, section 7.4, and chapter 1,
section 1.9.

| Reason | Why |
| --- | --- |
| `ReadyToRun` | native code compiled from the **old** IL never reaches our probes |
| `MixedMode` | native code and IL share data we cannot rewrite |
| `MultiModule` (a `File` row with metadata) | probes in another module are not in this file |
| `EmbeddedPdb` | v1 non-goal |
| `PdbMissing`, `PdbMismatch` | without the matching PDB, "line 17" is undefined |
| `StrongNamed` | unused in the repo; the honest rewrite is unverified (chapter 7, section 7.5) |
| `ReferenceAssembly` | nothing executes |
| `AlreadyInstrumented` (our prefix, or a coverlet `Tracker` type) | probes would be doubled |
| `UncompressedMetadata` (`#-`, `ENCLog`/`ENCMap`) | not normal compiler output |
| `ConfigurationMismatch` | `DebuggableAttribute` disagrees with `--configuration`; the denominator depends on it |

`Malformed(offset, reason)` is different: the bytes broke an invariant, so the
reader cannot prove its model faithful.

### 3.2 Threat model

The guards (content-derived MVIDs, plan hashes, the run nonce, the same-name
rule, distinct exit codes, the ratchet) target **accidents**: stale or torn
snapshots, uninstrumented or foreign copies, mis-wired BUILDs, dropped or
lowered gates. They do not stop **hostile test code**, which runs with full
authority in the testhost and can set `F[i]`, forge a snapshot (MVID, plan
hash and nonce are readable under `.coverage/`) or load a crafted copy with
the planned MVID; the collector's grant bounds the collector, not the
process. A pass means "the package's own tests, assumed honest, reached these
lines", as with coverlet. *Pending owner decision (N2).* The ratchet lints
that no tracked test source names `<CodingAdventures.Coverage>` or
`.coverage/snapshots` (10.1).

---

## 4. Architecture

### 4.1 Components

| Package | Role | Authority |
| --- | --- | --- |
| `programs/csharp/dotnet-coverage` | CLI: `instrument` (with staging) and `report` | boundary: binds `FileByteSource` (read-only) and `AtomicDirectorySink` (one directory) |
| `packages/csharp/coverage-vstest-collector` | shim loaded into the testhost | boundary, **second binding site** (decided): `FileHitSink` (create in one directory) and `ReflectionProbeModuleSource` |
| `packages/csharp/clr-image-model` | bytes ↔ model, typed errors | `capabilities: []` |
| `packages/csharp/coverage-instrumenter` | classify, plan, insert probes | `capabilities: []` |
| `packages/csharp/coverage-harness` | match modules, OR flags, build the snapshot | `capabilities: []` |
| `packages/csharp/coverage-report` | plan + snapshot → verdict | `capabilities: []` |
| `<CodingAdventures.Coverage>Probes` | generated in each instrumented module (5) | none: an array and three methods, no I/O |

The tool is C#; to it an F# module is just IL.

### 4.2 SRM, not Mono.Cecil

We read and write with SRM's readers and builders, which Roslyn and the F#
compiler use. This is measured: on our lab files Cecil kept the MVID, wrote an
absolute path into CodeView, moved a `LocalScope` (ILVerify passed), turned an
async "no catch handler" into 0, dropped 3 documents on a no-op round trip,
and left a 0-byte file after failing on R2R (chapter 4, section 4.8; chapter
7, sections 7.3, 7.4, 7.7). SRM has no load-edit-save API, so the table
copy-through is ours: the largest part of the work, tested first (1a, 1b).

### 4.3 The instrumenter's contract

```csharp
// packages/csharp/coverage-instrumenter: no host types in this API.
public static InstrumentResult Instrument(
    IByteSource dll, IByteSource pdb, IArtifactSink sink, InstrumentOptions options);
public interface IByteSource   { ByteSourceRead ReadAll(long maxBytes); } // no path, no seek
public interface IArtifactSink { IArtifactWriter Begin(ArtifactKind kind); } // sink names files
public interface IArtifactWriter { void Write(ReadOnlySpan<byte> b); CommitResult Commit(); void Abort(); }
// ArtifactKind is closed: InstrumentedPdb, InstrumentedDll, ProbePlan. InstrumentOptions:
// module, declared configuration, probe mode (flag | count), branch probes on/off,
// skip_auto_props (default false), document root (an opaque string), tool version.
public abstract record InstrumentResult {                                  // CLI exit
  public sealed record Instrumented(PlanSummary Plan) : InstrumentResult;               // 0
  public sealed record Refused(RefusalReason Reason, string Detail) : InstrumentResult; // 3
  public sealed record CannotInstrument(int MethodToken, string Reason) : InstrumentResult; // 3
  public sealed record Malformed(long Offset, string Reason) : InstrumentResult;        // 5
  public sealed record VerificationFailed(string Check, string Detail) : InstrumentResult; // 5
  public sealed record SinkFailed(ArtifactKind Artifact, string Error) : InstrumentResult; // 5
}
```

`Malformed` is exit 5: compiler output our reader rejects is presumed our bug.
The library is **pure**; **no exception escapes** (any that does fails the
fuzz harness); and **all bytes exist before the first `Begin`**: PDB, DLL and
plan pass layers 1–3 with a fresh reader in memory, then go to the sink PDB
first, plan last. A failed check commits nothing.

### 4.4 The model and the one offset rule

Offsets are never kept as numbers (chapter 3; chapter 7, section 7.1). In
`clr-image-model` a body is a list of `Instruction` objects. Branch and
`switch` operands, EH clause boundaries (try start and end, handler start and
end, filter start; an **end** is the first instruction after the region, or
the `EndOfBody` sentinel), sequence points, local scopes, hoisted-local scopes
(CDI `6DA9A61E-…`) and async stepping information (CDI `54FD2AC5-…`) all
**reference instructions**; "no catch handler" stays `None`, never 0. A prefix
chain (`tail.`, `constrained.`, `volatile.`, `unaligned.`, `readonly.`, `no.`)
and its instruction are one unit: nothing goes inside, and no branch targets
the instruction after a prefix. Token operands hold SRM handles.

**The insertion rule.** Inserting probe block `P` before instruction `I`
moves **every** reference to `I`, start or end, onto `P`'s first instruction:
branch and `switch` targets; try, handler and filter starts **and ends**; scope
starts and ends; hoisted-scope and async-stepping offsets; and the sequence
point at `I`. This is chapter 3, section 7.2's single map, `new(old)` = the
first byte emitted for `old` (the probe's, when a probe precedes it), used for
every offset in the body and the PDB ("including FilterOffset and region
ends", chapter 3, section 11); `EndOfBody` maps to the new code size. So a
probe **belongs to the instruction it precedes**: it is inside exactly the
regions and scopes that contain `I`. The rule lives in one place, the model's
`InsertBefore`.

*Worked: `Ch3.ParseOr`* (chapter 3, sections 5.2 and 7.4; 21-byte `count`
probes before lines 42, 44, 46, 50, 51 and 52; old offsets):

```text
IL_0000 ldarg.0      line 42   try1 start, try2 start
IL_0009 pop          line 44   try1 END = catch start
IL_000E ldstr "done" line 50   catch END = try2 END = finally start
IL_0018 endfinally   line 51
IL_0019 ldloc.0      line 52   finally END; target of both leave.s
```

| Reference to | old | r1 rule ("ends stay on `I`") | one map |
| --- | --- | --- | --- |
| try1 end, catch start | 0x09 | try1 `[0x00, 0x33)`, catch from 0x1E: **P44 in both** | both → P44, 0x1E |
| catch end, try2 end, finally start | 0x0E | catch to 0x62, finally from 0x4D: **P50 in both** | all → P50, 0x4D |
| finally end, both `leave.s` targets | 0x19 | finally to 0x97, leaves → 0x82: **leaves land in the finally** | all → P52, 0x82 |

Measured with the one map: try1 `[0x00, 0x1E)`, catch `[0x1E, 0x4D)`, try2
`[0x00, 0x4D)`, finally `[0x4D, 0x82)`; `ParseOr("12") = 12`,
`ParseOr("x") = -1`; line hits 2 1 1 2 2 2. Both broken shapes, "probe at a
handler start where the try ends" and "probe at the statement after a
try/catch", are corpus fixtures with negative controls (9).

Offsets are computed once, at write time: short branches widen to a fixpoint
(never shrinking); `MaxStack = max(old, max over sites of depth(site) +
probe_depth)` from a worklist depth pass (`probe_depth` 3 for `flag`, 2 for
`count`), keeping the compiler's value (chapter 3, sections 7.8, 11); header
and EH format are chosen afresh; `InitLocals` and clause order are kept; fat
bodies and EH sections are 4-aligned.

### 4.5 Where probes go

- **Line probes:** one before the first instruction of every **visible**
  sequence point, in every method with a body that is not `[Intrinsic]`.
  Sites come from the PDB only (chapter 5, section 0).
- **Exclusions:** `[ExcludeFromCodeCoverage]` on a method, type, accessor or
  the assembly, propagated to generated code (`[AsyncStateMachine]`,
  `[IteratorStateMachine]`, `<M>b__`, `<M>g__`, `<>c__DisplayClass`, F#
  `name@line`) and not inherited (chapter 5, section 5). Names only **link**
  generated code to its source method; they never decide sites. The repo's one
  use is on Conduit's `[UnmanagedCallersOnly]` `Trampolines`.
- **Auto-properties** count, as with coverlet's default `SkipAutoProps=false`;
  `skip_auto_props` is an explicit option recorded in the plan (chapter 5,
  section 1.1). No BUILD sets it today.
- **F# `inline` bodies count like any method in v1**, as with coverlet; both
  read them as unhit because callers inline them. Identifying them (chapter 5,
  section 2.6) means inflating and decoding F#'s version-dependent pickle in
  `FSharpSignatureCompressedData.*` and `FSharpOptimizationCompressedData.*`
  (and `…B` variants; names from the lab's F# 9 `FsSamples.dll`). **Gap G1,
  decode or refuse:** a later slice may decode it for pinned F# versions; on
  any other version it excludes nothing and says so.
- **Tail calls:** the probe precedes the sequence point and so any `tail.`.
  Nothing goes between `tail. call` and `ret`, and `tail.` is never dropped
  (dropping it passed ILVerify and crashed). A sequence point starting at
  that `ret` gets no probe and is `not_measurable`.
- **Branch probes** (slice 7): one per outcome of each conditional branch or
  `switch` in a visible range; fall-through after the branch, taken in a
  trampoline (`probe; br target`) in the same protected region.

Probe ids: 0 is the canary, then MethodDef token order, original IL offset,
kind (line before branch).

### 4.6 Metadata and identity

Chapter 2's design A keeps every token stable: **existing rows** are copied in
order; `<CodingAdventures.Coverage>Probes` and its Field and MethodDef runs are
**appended** (the `<` makes the name unspeakable). Heaps may be rebuilt (the
model holds handles; `#US` keeps its order); sorted tables stay sorted with a
truthful `Sorted` mask; FieldRVA data and managed resources (including the F#
resources above) are copied byte for byte; `.rsrc` is re-encoded from a parsed
tree. The PDB gets an empty `MethodDebugInformation` row per added MethodDef.

Identity follows chapter 7, section 7.3: a new MVID and COFF stamp from a
content hash (`ManagedPEBuilder`'s `deterministicIdProvider`); the
Reproducible entry kept; PDB ID and PdbChecksum from SHA-256 of the PDB with
its ID zeroed; CodeView = the PDB ID and the **file name only**; the PE
checksum recomputed if the input had one; assembly name, version, culture and
public key **unchanged**. No path enters the output. `tool_version` includes
the runtime and SRM versions (SRM ships in the shared framework, so a runtime
patch could change bytes). Because the MVID is a content hash, a copy with the
planned MVID **is** our module, and any other copy with the planned name is
foreign (6.1).

### 4.7 The probe plan file

`<Module>.probes.json` is the only record of what probe *i* means, in
canonical JSON (8.3):

```text
{ "format": "ca-dotnet-probe-plan/1",
  "probe_table": {   <- hashed; the hash is compiled into the module as PlanHash()
    "tool_version", "options", "configuration": "Debug",
    "input": { "module", "mvid", "dll_sha256", "pdb_id" },
    "documents": [ { "index", "name", "hash_algorithm", "hash" } ],
    "probes": [ { "id": 0, "kind": "canary" },
                { "id": 1, "kind": "line", "method_token": "0x06000002", "il_offset": 0,
                  "document": 1, "start_line": 41, "start_column": 9, "end_line": 41, "end_column": 37 } ],
    "not_measurable": [ { "document": 1, "line": 77, "reason": "tail-call-ret" } ] },
  "probe_table_sha256": "…",
  "output": { "mvid", "dll_sha256", "pdb_id" } }
```

`probe_table_sha256` is computed and compiled in first, then the module is
serialized and its identity recorded, so there is no hash cycle. Document
names under the explicit document root (`instrument --repo-root`, resolved by
the CLI binding and passed as an opaque string) become repository-relative
with `/`; `/_/` path-mapped names are kept and marked `path_mapped`; others
are kept and flagged.

---

## 5. Probe runtime

### 5.1 Flags, not `Interlocked` counters

Chapter 3, section 8.1 measured a flag store at 0.64–1.84 ns/iter on one
thread and 4.2–10.7 ns/iter/thread on four, against 24–40 and 126–171 for
`Interlocked.Increment`; a non-atomic increment lost counts. **The default
mode is `flag`:**

```text
ldsfld   int32[] '<CodingAdventures.Coverage>Probes'::F   7E tt tt tt tt
ldc.i4   <id>                                             1, 2 or 5 bytes
ldc.i4.1                                                  17
stelem.i4                                                 9E
```

8–12 bytes, no branch, no call; racing writers all store `1`. Test-then-flag
adds a branch for no measured gain; a `Hit` call matched `Interlocked` only
because the JIT inlined it, and our BUILDs run Debug. **`count` mode**
(`Interlocked`) serves the hit oracle and diagnosis, never a BUILD.

### 5.2 The generated type

```text
.class private abstract sealed '<CodingAdventures.Coverage>Probes'
  .field static assembly initonly int32[] F     length = probe count
  .cctor                         F = new int32[N]
  static void     Canary()       F[0] = 1
  static int32[]  Snapshot()     a copy of F
  static string   PlanHash()     ldstr "<probe_table_sha256>"
```

No I/O, handles, references to our types or registration. The array is the
one ambient state the scheme needs (a probe has nowhere to pass a parameter).
VER00 §8.6.4 forbids mutable statics so a library cannot hide *capabilities*;
this array holds integers and grants none. It is a reviewed deviation,
recorded here and in the README; no manifest can record it (the type has none,
and the schema cannot name C#, 7.3). Probes **never throw** (they run inside
user `try` blocks, chapter 3, section 8): the array exists before any probe
runs, ids are in range by construction (layer 2 checks), no checked arithmetic.

**Probe 0, the canary.** The harness calls `Canary()` and then `Snapshot()`
on the same reflected type, so `F[0] == 1` whenever both reach the array the
harness thinks they reach. The canary is therefore a **self-test of the
harness's reflection path** and nothing more: `F[0] == 0` is exit 5. It cannot
detect "the tests ran another copy"; identity does, through the same-name rule
(6.1, exit 4). r1's claim that canary and MVID are independent is withdrawn.

---

## 6. Explicit harness flush

### 6.1 The contract

```csharp
// packages/csharp/coverage-harness: capabilities []
public interface IProbeModuleSource { IReadOnlyList<ILoadedModule> Loaded(); } // touches no module
public interface ILoadedModule { string Name { get; } Guid Mvid { get; }
  ProbeRead Read(string probeTypeName); }      // Canary(), Snapshot(), PlanHash()
public interface IHitSink { SinkResult Accept(CoverageSession session); }
public sealed record CoverageSession(string Format /* "ca-coverage-hits/1" */, string RunNonce,
    Delivery DeliveredBy /* SessionEnd | ProcessExitFallback */, IReadOnlyList<ModuleSnapshot> Modules);
public sealed record ModuleSnapshot(string Module, ModuleStatus Status /* Ok | NotLoaded | Foreign */,
    int MatchingCopies, IReadOnlyList<Guid> ForeignMvids, string PlanHash, ReadOnlyMemory<int> Flags);
```

The configuration lists, per planned module, its name, planned output MVID and
probe type, plus the run nonce (7.1). The harness **first** records from
`Loaded()` which planned names are loaded, with which MVIDs, before anything
touches a module. Then it reads only the copies whose MVID matches, ORs their
flags and checks each `PlanHash()`. **Same-name rule:** any loaded assembly
with a planned name and another MVID makes the module `Foreign` (exit 4),
whether or not a matching copy is also loaded, so hits in an uninstrumented
copy (say, `bin/` loaded by path into a test's own `AssemblyLoadContext`)
never vanish silently. A module with no loaded copy is `NotLoaded` and is never
touched. The evidence line prints matching and foreign copy counts.

Enumerating every `AssemblyLoadContext` and invoking the probe type by
reflection are ambient introspection, so they live in the **shim's**
`ReflectionProbeModuleSource`; reflection is the narrowest bridge to a type
internal to modules the shim cannot reference (*pending owner decision, Q2*).
Touching a loaded module can run `<Module>..cctor` and so C#
`[ModuleInitializer]` methods, whose lines would then read covered even if the
tests never ran the module. No tracked source uses one; the corpus has one.

### 6.2 vstest: which hooks run, and in what order

The adapter is a vstest **in-process data collector** (runsettings
`<InProcDataCollectionRunSettings>`). At vstest `v17.10.0`, `v17.12.0` and
`v17.14.1` alike, `BaseRunTests.RunTests` calls `SendSessionEnd()` (line 233
at 17.12.0) before `RaiseTestRunComplete` (238) in its `finally`; in-process
collection alone enables the events handler
(`TestRequestHandler.GetTestCaseEventsHandler`); and xunit.runner.visualstudio
2.8.2 runs tests synchronously. Testhost from Test.Sdk, console from SDK 9.0.319:

```text
testhost                                         vstest.console
TestSessionStart: read config; create the start marker
... tests run; probes set flags ...
finally { SendSessionEnd() -> TestSessionEnd: snapshot; write + move return
          RaiseTestRunComplete() -- TestExecution.Completed --> wait T ms, SIGKILL }
```

The snapshot has its final name **before** `TestExecution.Completed` leaves
the testhost, and vstest cannot start its countdown before that message: a
happens-before edge, not a timing margin (chapter 6, timeline C). Only
`BaseRunTests.Abort()` skips session end, and tests fail there anyway. If
`TestSessionEnd` fails, the collector logs to vstest's trace and the report
says **no data** (exit 2); it never changes a test result.

**Loading.** `InProcDataCollector` loads the `codebase` with
`LoadAssemblyFromPath`, adds the collector's directory to the resolver only
for coverlet's own collector, matches the type by exact
`AssemblyQualifiedName`, and swallows load failures into EqtTrace
(`InProcDataCollectionExtensionManager.cs`, around lines 222 and 280). A
collector needing a separate `coverage-harness.dll` could silently not exist,
and every package would read exit 2. So:

- The collector is **one assembly** referencing only the BCL and
  `Microsoft.TestPlatform.ObjectModel` (already loaded by the testhost); the
  harness's sources are compiled in as linked files.
- `instrument --collector <dll>` (Q7, N3) copies it into `<out>/collector/` and
  writes that copy's path as `codebase` and its exact type name.
- A **start marker** lets exit 2 tell "collector never loaded" from "flush
  failed". Slice 4's first check: the collector loads, resolves its
  references and receives its configuration.

**Configuration.** `InProcDataCollector.TriggerInProcDataCollectionMethod`
sets `TestSessionStartArgs.Configuration` to the `<Configuration>` element's
OuterXml. r1's `env:read` fallback is withdrawn; if slice 4's behavioural
check fails, the slice stops for an owner decision instead of widening the
grant. **MTP**, which no project uses, would get an
`ITestSessionLifetimeHandler` that snapshots in `OnTestSessionFinishingAsync`
(chapter 6, section 6.3): slice 8, pinned to the MTP version then in use.

### 6.3 `ProcessExit` is a fallback

If enabled, a `ProcessExit` handler registered at `TestSessionStart` does
nothing when the session-end flush succeeded, and otherwise attempts the same
snapshot with `DeliveredBy = ProcessExitFallback`, data exposed to the very
race this tool removes. **Decided (question 3): fail in CI, warn locally.**
Under `FallbackPolicy.Fail` such a module is exit 2 (`delivered only by the
ProcessExit fallback (policy fail)`); under `Warn` it is computed and warned.

The tool never detects CI. `coverage-report` takes the policy as a
**required** option; the CLI maps a required `--on-fallback fail|warn` onto
it; neither reads the environment. `ci.yml` sets
`CA_DOTNET_COVERAGE_ON_FALLBACK: "fail"` in the `env:` of **every** job that
runs BUILD files (the Linux, macOS and Windows rows), and each `report` line
expands it with `warn` as the local default (7.1). The pin test
`code/scripts/tests/test_ci_dotnet_coverage_fallback_policy.py` fails if any
such job stops setting it, and every report records and prints
`fallback_policy`.

### 6.4 Child processes

coverlet.msbuild's tracker flushes from every process that loads an
instrumented module; ours flushes only from the testhost. Hits in a child
process are lost and read as unhit: an undercount, never a false pass. Known
cases: `csharp/board-vm-protocol`'s coverage-adapter tests run the staged DLL
in a child `dotnet exec` (95%, wave 2); the C# and F# `zip` and `zstd` tests
and `build-tool-csharp`'s tests start processes. *Pending owner decision
(N1).* Wave 2 measures the loss on `board-vm-protocol` either way.

---

## 7. Application boundary

### 7.1 The CLI and the BUILD shape

`code/programs/csharp/dotnet-coverage` never runs `dotnet test`, so it needs
no process authority.

```text
dotnet-coverage instrument --test-output <dir> --test-assembly <name>
    --module <name> [--module <name> ...]   required; none may equal --test-assembly (else 64)
    --configuration Debug|Release --collector <dll> --repo-root <dir>
    --out <dir>                              must be absent; disjoint from --test-output
  -> <out>/instrumented/<Module>.{dll,pdb,probes.json}  <out>/stage/…  <out>/collector/…
     <out>/coverage.runsettings  <out>/run.json  <out>/snapshots/ (empty)
dotnet-coverage report --run <dir> --threshold line=<0..100> --on-fallback fail|warn
    [--sources <package-root>]
  -> <dir>/report.json, a summary on stdout, an exit code (8.1)
```

`instrument` draws a **run nonce** (its `rand:read`) and writes it into the
runsettings `<Configuration>` and `run.json`; the collector echoes it in the
snapshot; `report` requires it. The nonce never enters a module, a plan or
`report.json`, which stay deterministic.

**One BUILD line, one shell.** The build tool runs each BUILD line in its own
shell (`executor.runCommands`, `code/programs/go/build-tool/internal/executor/executor.go`),
joins no `\` continuations, and keeps nothing (`set`, `export`, `cd`,
variables) between lines. So each step is one complete line, and the wave
generator copies each package's per-line environment prefix (such as
`DOTNET_CLI_HOME="$PWD/.dotnet"`) onto every `dotnet` line. A migrated BUILD
(`TOOL.dll` and `COLLECTOR.dll` stand for the literal paths Q7 settles):

```sh
rm -rf .coverage
dotnet build tests/T/T.fsproj --disable-build-servers -c Debug --artifacts-path .artifacts
dotnet TOOL.dll instrument --test-output .artifacts/bin/T/debug --test-assembly T --module CodingAdventures.CSharpParser --configuration Debug --collector COLLECTOR.dll --repo-root ../../.. --out .coverage
dotnet test .coverage/stage/T/debug/T.dll --settings .coverage/coverage.runsettings
dotnet TOOL.dll report --run .coverage --threshold line=80 --sources . --on-fallback "${CA_DOTNET_COVERAGE_ON_FALLBACK:-warn}"
```

BUILD_windows has the same five lines in `cmd`, starting `if exist .coverage
rmdir /s /q .coverage`, with one `report` line `if defined
CA_DOTNET_COVERAGE_ON_FALLBACK (… --on-fallback
%CA_DOTNET_COVERAGE_ON_FALLBACK%) else (… --on-fallback warn)`. The first line
is the only deletion of `.coverage`, by BUILD-script authority, not the CLI's.
A CLI, not an MSBuild task: a task has the whole build's authority.

### 7.2 Staging and writes

`instrument` copies `--test-output` into `<out>/stage/` (never hard links) and
**creates** the instrumented DLL and PDB there; the build output is opened
read-only (chapter 6, lesson 6), so the "uninstrumented copy on clean
artifacts" failure (lesson
`coverlet-project-reference-coverage-needs-a-prebuild-on-clean-artifacts.md`)
cannot occur. The stage keeps the original's **depth**
below the package root (`.artifacts/bin/T/debug` → `.coverage/stage/T/debug`)
for tests that walk up from `AppContext.BaseDirectory`.

The CLI writes as chapter 7, section 7.6 says: create `.<name>.tmp-<random>`
exclusively, write, re-open and check its SHA-256, then move without
replacing (`File.Move(…, overwrite: false)`) **PDB, then DLL, then plan**. The
plan is the commit record: a crash between moves leaves no plan, which
`report` rejects. On failure only its own temporaries are deleted.

The collector never deletes or re-reads. At `TestSessionStart` it creates an
empty `snapshots/session-<k>.started` for the smallest `k` whose exclusive
create succeeds. At `TestSessionEnd` it creates
`.session-<k>.tmp` exclusively, writes through that handle only, closes it,
and moves it without replacing to the **fixed final name**
`session-<k>.hits.json`. The snapshot carries the SHA-256 of its flags, so
`report` detects a torn write. "Written" means the calls have returned: the
file is visible to other processes and survives SIGKILL; power-loss
durability is not claimed (.NET cannot fsync a directory). On Unix a
non-replacing move may be `link` plus `unlink` of the source; slice 4's
sandbox run records which calls occur.

### 7.3 Capability declarations

The four libraries declare `"capabilities": []`. The generated probe type has
no manifest and calls nothing but, in `count` mode, `Interlocked.Increment`.

**`programs/csharp/dotnet-coverage`.** Targets are relative to the program;
each `packages/csharp/` target (written `P/` below, for
`../../../packages/csharp/*/`) has twins for `packages/fsharp/`,
`programs/csharp/`, `programs/fsharp/` and `programs/dotnet/`:

| Pair | Declared ceiling | Why |
| --- | --- | --- |
| `fs:list`, `fs:read` | `P/.artifacts/**`, `P/**/bin/**` | copy one `--test-output` directory, read the target DLL and PDB |
| `fs:read` | `P/**/*.cs`, `*.fs`, `*.fsi` | `--sources`: hash the documents the PDB names |
| `fs:read` | the built collector DLL, one exact file (N3) | `--collector`: copy it into the run |
| `fs:create` | `P/.coverage`, `P/.coverage/**` | the run directory itself and its artifacts |
| `fs:write` | `P/.coverage/**` | only through handles from its own creates |
| `fs:list`, `fs:read` | `P/.coverage/**` | `report` lists `snapshots/`, reads plans, `run.json`, snapshots; `instrument` re-reads its temporaries |
| `fs:delete` | `P/.coverage/**/.*.tmp-*` | its own temporaries after a failure |
| `rand:read`, `stdout:write` | `*` | temporary names and the nonce; evidence lines |

**`packages/csharp/coverage-vstest-collector`**, the second binding site.
*Decided (question 1):* **one directory, create and rename only**, in its own
`required_capabilities.json`: `fs:create` on `../../csharp/*/.coverage/snapshots/*`
(the marker, the temporary, and the final name by move) and `fs:write` on
`../../csharp/*/.coverage/snapshots/.*.tmp` (only through the handle its own
exclusive create returned), with twins. No `fs:read`, `fs:list`, `fs:delete`,
`rand:read`, `env:read`, process or network authority. At run time it opens
the one directory the runsettings name and creates only directly beneath it
(no `..`, no separators in names, no symlink traversal); the ceiling is a
pattern only because one collector serves every package. **Recorded gaps:**

- Spec 13 has no `rename` action; the manifest notes the move on `fs:create`.
- The shim's non-file ambient uses have no taxonomy pair: load-context
  enumeration, reflection invoke (Q2), and `AppDomain.ProcessExit`
  registration (only with the fallback on). The README justifies each.
- `banned_construct_exceptions[].language` in
  `code/specs/schemas/required_capabilities.schema.json` excludes `csharp`
  (VER08c section 4), so no C# exception, such as the shim's reflection, can
  be written. Extending the enum is a **prerequisite of slice 4**; VER08c's
  LGE-A0 extends it "only when a package needs one", and this one does.

**Least authority (rule 18):** at run time the CLI resolves paths beneath the
`--test-output` descriptor with no `..` or symlinks, writes only beneath the
`--out` descriptor, and checks disjointness by descriptor identity (VER00
§8.6.4); its one directory-wide grant is read-only. **Generation gap (rule
17):** with no C# capability lane, the four interfaces and both bindings are
hand-written, and both READMEs say so.

### 7.4 Checks on the checks (rule 19)

**No C# or F# capability analyzer exists today.** Analyzers exist for Go,
OCaml, Python, Rust and TypeScript; VER08c says a C# or F# package declaring
`capabilities: []` "is believed, not checked". The source analyzer is VER08c's
`LGE-A1-csharp`, not built here. Until it lands, each of our packages' BUILD
prints `source capability analysis: NOT RUN (VER08c LGE-A1-csharp)`, and
nothing counts it as passed. The interim primary layer is our own IL scan:

| Layer | Check | Negative control |
| --- | --- | --- |
| IL allowlist (slice 1a) | per package, an **allowlist** of AssemblyRefs, TypeRefs and MemberRefs; any `ImplMap` row, `unmanaged` calling convention, function pointer or `calli` fails; so does anything unlisted, such as `Type.GetType`, `Assembly.Load*`, `Activator`, `MethodInfo.Invoke`, `Marshal`, `NativeLibrary`, `Guid.NewGuid`, `DateTimeOffset.Now`, `Environment.TickCount*`, `TimeProvider.System`, `Timer`, `ThreadPool`, `Parallel`, `AppDomain`, `AppContext.GetData`, pipes, memory-mapped files, isolated storage | a fixture reaching `File` through `Type.GetType("System.IO.File")`; one with a `[DllImport]` |
| doubles | the instrumenter runs with a source and sink that refuse every call | the result is `SinkFailed` or an input error; nothing thrown or retried |
| sandbox (slice 4) | the CLI and collector under `strace -f -e trace=%file` on the pilot packages; every open, link, unlink and rename matches a grant | a CLI build that also opens `~/.bashrc` is flagged |
| source analyzer | VER08c `LGE-A1-csharp` | **not run** until it exists |

The boundary packages get larger allowlists, each entry justified. An
unresolved reference is reported as unresolved, never as clean.

---

## 8. Reporter and gate

### 8.1 Exit codes

| Code | Meaning | Example |
| --- | --- | --- |
| 0 | every module at or above its threshold | `CodingAdventures.CSharpParser: line 287/301 (95.34%) >= 80%` |
| 1 | some module below its threshold, including `NotLoaded` | `line 216/301 (71.76%) < 80%` |
| 2 | **no data**: no snapshot (with or without a start marker), an unreadable or torn one, or fallback-only data under `fail` | `NO COVERAGE DATA: collector started, no snapshot` |
| 3 | **not instrumented**: `Refused`, `CannotInstrument`, no probe sites, or a source changed since build | `NOT INSTRUMENTED: ReadyToRun` |
| 4 | **identity mismatch**: a `Foreign` copy; plan hash or plan self-hash differs; snapshot length ≠ probe count; nonce differs; more than one session snapshot | `IDENTITY MISMATCH: …CSharpParser loaded with MVID 1f…, planned 7c…` |
| 5 | **tool fault**: `Malformed`, `VerificationFailed`, `SinkFailed`, canary 0, a broken invariant | `TOOL FAULT: VerificationFailed(pdb-scopes, …Parse)` |
| 64 | usage error | `--module equals --test-assembly` |

`instrument` uses 0, 3, 5 and 64 (4.3). The most severe code wins (64 > 5 >
4 > 3 > 2 > 1 > 0), so data that may belong to another build never passes as
an under-tested package. Each module's line is printed regardless. `NotLoaded` is
not "no data": the tests ran and never loaded the library, so its lines are
unhit (`module never loaded by the tests`). Two session snapshots (two
testhosts, or `RunTests` twice) are exit 4 in v1; N1 may change that.

### 8.2 The line rule, written down

We adopt coverlet's rule (chapter 4, section 4.5; `Instrumenter.cs` lines
641–659 at v6.0.2) so the numbers stay comparable:

1. A **coverable line** is `(document, line)`. Each visible sequence point with
   a probe makes every line from `StartLine` to `EndLine` coverable.
2. A line is **covered** when any of its probes fired, by fall-through or by
   branch (the one offset map makes the branch case work).
3. Hidden sequence points (`0xFEEFEE`) make no line.
4. `not_measurable` lines (a tail-call `ret`) are listed and excluded from
   numerator and denominator.
5. The gate is integers: pass when `covered × 100 ≥ threshold × coverable`.
   The displayed percentage is truncated to two decimals and decides nothing.
6. Every selected module meets the threshold on its own (coverlet's default
   `minimum`). A module with zero coverable lines is exit 3.

Debug's `Abs` has 5 lines to Release's 3, so the report records
`configuration_declared` and `configuration_observed` (`DebuggableAttribute`).
With `--sources`, each document under that root is hashed against the PDB; a
mismatch is exit 3; others are listed as `not checked`.

### 8.3 Canonical JSON and evidence lines

`report.json` and the plan are canonical JSON: UTF-8, `\n`, two-space
indent, final newline, keys sorted by UTF-16 code units (as RFC 8785),
integers only (fractions as `{"covered": 287, "coverable": 301}`), ordered
arrays, and no timestamps, host names, absolute paths, process ids, nonces or
GUIDs other than module identities. `ca-dotnet-coverage-report/1` records the
tool and line-rule versions, both configurations, the threshold, each
module's identities and plan hash, the delivery path, `fallback_policy`,
per-document line sets, branch counts with `gating: false`, and the verdict.
The snapshot (`ca-coverage-hits/1`, canonical plus the nonce) stores `flag`
mode as lowercase hex of the bit-packed array, least significant bit first,
and `count` mode as an integer array; its length and `flags_sha256` are
checked. Every run prints, at normal verbosity:

```text
dotnet-coverage: CodingAdventures.CSharpParser: instrumented 412 probes (Debug, plan 3f9a1c2e)
dotnet-coverage: CodingAdventures.CSharpParser: snapshot at session end (1 copy, 0 foreign, fallback_policy fail)
dotnet-coverage: CodingAdventures.CSharpParser: line 287/301 (95.34%) >= 80% PASS
```

---

## 9. Verification layers

ILVerify passed a program the JIT rejected and a broken PDB (chapter 7,
section 7.7), so the layers are independent, run cheapest first, and each has
a **negative control** that must keep failing in a known way, landing in the
first slice that has its prerequisites.

| # | Layer | Runs | Negative control | Slice |
| --- | --- | --- | --- | --- |
| 1 | **Re-read** with a fresh reader: PDB ID, PdbChecksum, new MVID, Reproducible, CodeView = file name | every `instrument`, in memory and from disk | flip one PDB byte; `PdbChecksum` fails | 1b |
| 2 | **Structural diff**: every row, heap entry, resource and body equals the input except where the plan says | every `instrument` | a writer that drops one `CustomAttribute` row | 1b |
| 3 | **PDB validation**: first scope `[0, codeSize)`; scopes nest; every offset on an instruction boundary below the code size; one MDI row per MethodDef | every `instrument` | chapter 7, exercise 6's four mutants, each failing its own check | 1b |
| 4 | **ILVerify** (`dotnet-ilverify` 9.0.0, pinned) | tool suite; pilot outputs | the `--bad` probe is rejected | 2 |
| 5 | **Force-JIT**, out of process: `PrepareMethod` on every method, in a separate process and load context, never in the testhost | tool suite; scheduled sweep; each pilot and wave PR over its modules | `--no-retarget` throws `InvalidProgramException` on `Guarded`, which layer 4 passes | 2 |
| 6 | **Differential test run**: original and staged builds give the same TRX pass and fail sets | tool suite; each pilot and wave PR | a throwing probe changes the sets | 4 |
| 7 | **Hit oracle**: C# and F# fixtures, Debug and Release, F# `--tailcalls±`, expected counts (`count`) and sets (`flag`) per probe | tool suite | `--no-retarget` gives `2 2 1 0 0`; the r1 end rule fails both `ParseOr` shapes | 2 |
| 8 | **Second reader**: Python decoder dumps equal ours | tool suite; pilot outputs | one shifted sequence point | 1a (partial), 6 |
| 9 | **Fuzzing** of both readers (9.2) | tool suite (bounded); scheduled (longer) | a reader that lets `IndexOutOfRangeException` escape | 1a |

Force-JIT left the testhost: there it loaded every planned module before any
test (so `NotLoaded` was unobservable), could trigger module initializers, and
slowed every run. A generic method that cannot be instantiated within its
constraints is `not force-jitted`, never passed. Slice 4 adds a **timing
control**: a collector that sleeps 5 s inside `TestSessionEnd` at timeout 0
still delivers, proving the happens-before edge rather than a margin.

**The fixture corpus** covers every row of chapter 5's summary table (with F#
`use` and its two `endfinally` per handler), chapter 3's offset-hostile
shapes (tiny-to-fat, branch widening, `switch`, filters, fault clauses,
non-empty stacks at a `catch` or a Release sequence point), the two `ParseOr`
shapes, UCO, function-pointer and `calli` methods, a `[ModuleInitializer]`, and
a test that loads a second copy by path.

### 9.1 The Python decoders as a second reader

`code/packages/python/clr-pe-file` and `clr-bytecode-disassembler` become an
independent reader (chapter 7, section 7.10) once #22510 and #22512 are fixed,
plus issues filed in slice 1a for an `opcode.def`-generated table, EH sections,
the debug directory and a Portable PDB reader. Both readers emit
`ca-clr-dump/1` (tables, heaps by handle, instructions, EH clauses, sequence
points, scopes, CDIs), compared byte for byte. Until then layer 8 covers only
what both decode and reports the rest as **not run**.

### 9.2 Fuzzing

Mutants of `Plain.dll` drew five exception types out of the Python decoder,
and 78% decoded "successfully" (chapter 7, section 7.8). Both readers follow
VER06h's fuzz engines and seeds, plus: **one error type** (`Malformed` in C#,
`MalformedImageError` in Python; anything else fails the run); **no hang** (a
work counter proportional to input length, never wall-clock time); **bounded
allocation** (sizes checked before allocating, nesting capped, asserted at
`k × input length + c`); **differential** (when both accept a mutant, their
dumps must match).

---

## 10. Migration plan

### 10.1 Coexistence and the ratchet

At every commit on `main`, each BUILD file that runs `dotnet test` is gated by
**exactly one** of coverlet or this tool, never both and never neither; the 83
phantom-gate packages go straight to ours, and a package drops every coverlet
reference in the commit that adds ours. `dotnet_coverage_policy.py` enforces
this, modelled on B06b's ratchet, with per-package shards so concurrent waves
touch disjoint files:

- **Floors (permanent).** `code/specs/data/dotnet-coverage-floors/` has one
  shard per package directory whose BUILD or BUILD_windows runs `dotnet test`
  (332 today), named from its path
  (`code__packages__fsharp__csharp-parser.json`). For each of `BUILD` and
  `BUILD_windows` it records the `floor` (today's `Threshold`, including a
  phantom gate's) and the `modules` (today's `Include` filters, else the
  package's own non-test assembly names). A script generates them from
  `origin/main` in slice 6, and that PR reviews them; the scaffold generator
  writes one for every new .NET package.
- **Legacy (shrinking).** `code/specs/data/coverlet-legacy/` has one shard per
  package still on coverlet, listing its coverlet `project_files`,
  `build_files` and `other_files` (such as `fsharp/conduit/tools/run-tests.sh`).

`code/scripts/dotnet_coverage_policy.py` (tests in
`code/scripts/tests/test_dotnet_coverage_policy.py`) runs on every PR in the
step that runs the vitest ratchet and fails when:

- **negative half:** a file uses coverlet and no legacy shard lists it; a
  legacy shard lists a file that no longer does (the set only shrinks); a shard
  names a missing or untracked path; or, with `--base-ref origin/main`, a
  legacy shard names a file the base did not;
- **positive half:** a package that runs `dotnet test` has no floor shard; a
  BUILD file in a legacy shard has no `Threshold=N` with `N ≥ floor`; or a
  BUILD file in no legacy shard lacks, each on one line, an `instrument` whose
  `--module` set covers the recorded `modules` and never equals
  `--test-assembly`, a `dotnet test` of the staged copy, and a `report` with
  `--threshold line=N`, `N ≥ floor`, and the `--on-fallback` expansion (in
  `cmd`, in every branch). `BUILD` and `BUILD_windows` are checked
  independently;
- **no lowering:** with `--base-ref`, a floor falls, a module leaves a recorded
  set, or a floor shard is deleted while its package exists;
- **lint (3.2):** a tracked test source names `<CodingAdventures.Coverage>` or
  `.coverage/snapshots`.

`--inventory` reproduces section 2's counts, phantom gates included. The
ratchet lands with the pilot (slice 6), when the scaffold generator
(`code/programs/typescript/scaffold-generator`) switches new .NET packages to
the new shape. Each wave PR deletes its legacy shards with the references.

### 10.2 Waves

| Wave | Packages | Purpose |
| --- | --- | --- |
| 0, pilot | `fsharp/csharp-parser`, `fsharp/resistor` (both in #22497), `csharp/cli-builder` | F# and C#; cli-builder adds iterators, a 60% floor and two excluded referenced assemblies |
| 1 | the 83 phantom-gate packages, ~15 per PR, leaf-first | real gates, adding tests where one is below its floor (Q5) |
| 2 | ~20 odd shapes: `fsharp/logic-gates` (Release), the 12 `ContinuousIntegrationBuild` projects, `csharp/board-vm-protocol` (`net10.0`, child process, 95%), `fsharp/conduit` (#11859), `csharp/Mosaic.Flux` (Test.Sdk 17.10.0) | edge cases before the bulk |
| 3…n | the remaining ~200, ~20 per PR, leaf-first, generated from the shards | bulk |

Each wave PR carries the deleted coverlet lines, the new BUILD and
BUILD_windows, the deleted legacy shards, a green policy check, layer 5 over
its modules, and a passing run at `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT=0`; pilot
and wave-2 PRs add section 12's comparison. **Project files change once, by
deletion only.** Only 78 of 329 BUILDs use `--artifacts-path` today, so about
250 packages also move their build output; failures show as failing tests.

### 10.3 Removal order

1. Per wave: references, properties, BUILD flags and legacy shard together.
2. After the last legacy shard: delete `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT` from
   `ci.yml` and its pin test (from #22521, if merged); our flush does not
   depend on it (slice 4's timeout-0 test).
3. Point the build tool's `COVERAGE NOT COLLECTED` diagnosis (from #22521, if
   merged) at our exit codes 2–4.
4. Delete `code/specs/data/coverlet-legacy/` and keep the negative half as an
   absolute rule: no tracked **project file, BUILD file or script** names
   coverlet (specs, learning material, lessons and changelogs may). The floors
   and the positive half stay.

---

## 11. Smallest validated slices

Each slice is one PR with its own tests, useful alone, CI green. The tool's
packages run tests ungated until slice 4 (Q6).

- **1a. Reader and dumper** (`clr-image-model`, read side): PE, CLI header,
  tables, heaps, bodies with EH, debug directory and portable PDB into the
  instruction model, with typed `Malformed`, work and allocation guards; the
  refusal classifier (a fixture per reason); the `ca-clr-dump/1` dumper; the
  C# fuzz harness (layer 9); the IL allowlist scanner (7.4). *Useful alone:*
  a differential oracle against the Python decoders at once, feeding #22510
  and #22512 and starting layer 8.
- **1b. Writer and no-op round trip.** On C# and F#, Debug and Release
  fixtures, a no-op round trip is **structurally equal** (layer 2), passes
  layers 1 and 3, and gets the identity of 4.6. Byte identity after
  normalization is recorded per fixture, not gated.
- **2. Instrumenter.** The probe type with zero probes (layers 1–5), then line
  probes under the one offset map, the plan, both modes, the hit oracle, and
  the controls of layers 4, 5 and 7, in the tool's own test process.
- **3. Reporter.** Plan and snapshots in, canonical report out, with every
  failure built from doubles: stale nonce, foreign MVID, two snapshots, torn
  snapshot, length mismatch, `NotLoaded`.
- **4. Harness, collector and CLI.** Prerequisite: the schema enum names
  `csharp`. **First:** the collector loads, resolves its references and gets
  its configuration (6.2). Then staging, writes, nonce, markers, the fallback
  and its pin test, manifests, layer 6, the sandbox layer and the timing
  control. **Acceptance:** on a scratch copy of `fsharp/csharp-parser`, 20 of
  20 runs at timeout 0 report the fraction the hit oracle predicts, while
  coverlet.msbuild reports 0% in the same setup.
- **5. Sweep:** layers 1–3, 5 and 8 over every module the waves touch, in a
  scheduled job; each finding is fixed or becomes a typed refusal.
- **6. Pilot and ratchet:** wave 0, the policy, the floor shards, the scaffold
  generator. **7.** Branch probes, report-only. **8.** MTP, when adopted.
  **9.** Waves 1…n, then 10.3.
- **Outside these slices, reported as gaps until built:** the C# source
  capability analyzer (VER08c `LGE-A1-csharp`) and F# `inline` detection (G1).

---

## 12. What coverage numbers to expect against coverlet

Covered-line **sets** should mostly agree. The pilot attributes each
difference to a cause:

1. **Race victims** read their real number.
2. **Phantom gates become real;** some of the 83 fall short, and we add tests.
3. **Module selection:** referenced assemblies leave the denominator (lesson
   `a-test-project-reference-to-a-cli-adds-that-assembly-to-coverlet.md`).
4. **Compiler-generated code:** coverlet also skips some generated methods by
   Cecil pattern matching (chapter 4, section 4.5); we decide from the PDB.
5. **The boundary:** exact integers against coverlet's rounded figure.
6. **Path-mapped PDBs:** coverlet can silently drop a `/_/` module; we never do.
7. **Child processes** (6.4): coverlet counted their hits; v1 may not.
8. **Module initializers** (6.1): none in the repo today.
9. **Parity, not differences:** F# `inline` bodies are unhit in both (G1), and
   F# Release inlines small non-`inline` functions across assemblies in both
   (`fsharp/logic-gates`).

**The bar:** pilot covered-line sets match except for differences attributed
to causes 3–8, each listed in the PR; any unexplained difference blocks wave
1. Branch and method percentages are not compared.

---

## 13. Risks, and what this spec does not claim

- **The copy-through.** SRM gives readers and builders, not an editor; a bad
  copy is a silent change. Defences: layer 2 every run, the sweep before any
  gate depends on the writer, typed refusals. No fallback keeps "our own tool".
- **Staging.** About 55 test sources use `BaseDirectory` or `Assembly.Location`;
  the same-depth rule and layer 6 catch changes per package. Staging costs a
  copy of each test output on disk-tight runners.
- **Deviations and gaps:** the probe array (5.2), reflection (Q2), the second
  binding site, taxonomy and schema gaps (7.3), no source analyzer (7.4), G1.
- **Windows:** move semantics, scanners holding files, `cmd` syntax.
- **Toolchain drift:** every SDK bump rebuilds the corpus and runs layers 4–7.

Not claimed: equal numbers to coverlet (12); performance beyond chapter 3's
loop measurements (pilot PRs record BUILD wall time; force-JIT cost on large
generated modules is unmeasured); protection for packages still on coverlet
(the #22521 stopgap); protection against hostile tests (3.2).

---

## 14. Questions for the owner

**Decided (2026-12-22).** *Q1:* the collector is a second binding site with
its own manifest; its grant is one directory, create and rename only (7.3);
widening it needs a new decision. *Q3:* fallback-only data fails in CI and
warns locally, through a required `--on-fallback` that `ci.yml` sets (6.3).

**Pending owner decision.** Each carries a recommendation; none is decided.

- **Q2. Reflection in the shim**, by exact type name and MVID, or a shared
  contract assembly referenced by every instrumented module (chapter 2's design
  B, which changes each module's references)? *Recommended: reflection, as a
  recorded exception confined to the shim behind `IProbeModuleSource`, written
  into its manifest once the schema can name C#.*
- **Q4. Force-JIT in every BUILD?** *Recommended: no; out of process only (9).*
- **Q5. Add tests inside the wave** for phantom-gate packages below their
  floor, even if wave 1 takes more PRs? *Recommended: yes (83 packages).*
- **Q6. Leave the tool's own packages ungated until slice 4**, rather than put
  coverlet into the packages that replace it? *Recommended: yes.*
- **Q7. How BUILDs get the built CLI and collector:** (a) a dependency
  declared in the BUILD that the build tool learns to read (its .NET resolver
  follows only `ProjectReference`s, and a library must not reference its own
  coverage tool); (b) one `dotnet-coverage run` owning build and test, needing
  `proc:exec:dotnet`; (c) a wrapper script per OS. Each BUILD line needs a
  literal path. *Recommended: (a), resolving to fixed repository-relative
  paths for both DLLs.*
- **Q8. Branch coverage:** report-only for good, or opt-in gates once the
  fixtures exist? *Recommended: report-only through the waves; revisit with
  slice 7's corpus.*
- **Q9. ILVerify** (pinned NuGet, tool suite only): keep it as layer 4, or
  replace it later? *Recommended: keep it as one independent layer.*
- **N1. Child-process coverage in v1?** It needs per-process snapshot names and
  a writer in each child, which the one-binding-site design lacks.
  *Recommended: not in v1; a measured parity loss (wave 2,
  `board-vm-protocol`), with in-process tests added wherever a gate would fall
  below its floor.*
- **N2. Does the threat model exclude hostile test code** (3.2)?
  *Recommended: yes, as an explicit assumption, with the ratchet's lint as
  cheap friction.*
- **N3. An exact-file read grant for the collector DLL** in the CLI's manifest
  (6.2, 7.3)? *Recommended: yes, one file, so the CLI stages the collector
  instead of a BUILD line copying it with shell authority.*

---

## 15. Revision history

- **r1:** initial spec, then the owner's decisions on Q1 and Q3.
- **r2:** answers the round-1 review (H1–H3, M1–M13, the LOW items in place)
  and adds questions N1–N3. The changelog shard lists the changes.
