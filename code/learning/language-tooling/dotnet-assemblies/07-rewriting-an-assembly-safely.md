<!-- learning-concepts: clr-pe-file, cil-bytecode-builder, clr-bytecode-disassembler, cli-assembly-writer -->
# Chapter 7: Rewriting An Assembly Safely

Chapters 1 to 5 taught you to read every byte a coverage tool cares about.
Chapter 6 showed how to get hit counts out of a test process without a race.
This chapter joins them: we take an assembly and its PDB, add probes, and
write out a pair that the runtime, the debugger and the test harness all
accept. Every failure we can think of must stop the tool loudly.

This is **learning material, not the spec**. It walks through a complete
plan, says why each step is there, and shows what broke when we skipped it
in the lab. The spec for our tool will make the decisions. This chapter
gives the evidence for them.

> **Analogy.** Rewriting an assembly is like re-binding a book with extra
> pages. The words must not change. The page numbers in the table of
> contents, the index and every "see page 112" must be renumbered. The ISBN
> must change, because this is now a different edition. If the original was
> sealed with a wax stamp, you cannot reseal it with the same stamp, so you
> must decide what to do about the seal. And if a page is already glued in
> (a precompiled native page), you should not try to insert anything near it.

---

## 7.0 How To Follow Along

The lab used three rewriters, so we could compare their failures:

- `miniprobe`, about 200 lines of C# over Mono.Cecil 0.11.6. It inserts
  `ldc.i4 <id>; call __Probes::Hit(int32)` before each visible sequence point.
  Flags switch off parts of the job, to show what each part is for:
  - `--no-retarget`: do not move branch targets and exception-handler
    boundaries onto the probe;
  - `--bad`: emit only the `ldc.i4`, an intentionally invalid program;
  - `--noop`: add the probe class but no probes.
- coverlet 6.0.2's `Instrumenter` (chapter 6), which is Cecil-based too.
- The repository's Python packages, as readers only (section 7.9).

The input is chapter 4's `Lab.Cs.dll` (Debug, deterministic, no PathMap).
To run the rewritten code we used `harness`, a 40-line program that loads an
assembly by path, calls `Abs(-3)`, `Abs(3)` and `Guarded(0)`, catches
exceptions per call, and prints `__Probes.Hits`. Verification used
`dotnet-ilverify` 9.0.0 against the .NET 9.0.17 shared framework. All tools
ran on .NET SDK 9.0.118, Linux x64.

---

## 7.1 The Pipeline: Read, Model, Modify, Write, Verify

```text
 input.dll -+
 input.pdb -+-> READ ---> MODEL ---> MODIFY ---> WRITE -+-> out/input.dll
 (or embedded)   |          |           |          |    +-> out/input.pdb
                 |          |           |          |    +-> out/input.probes
              refuse?   invariants    probe      atomic          |
                         checked      plan       rename          |
                                    recorded                     v
            VERIFY: independent re-read, identity checks, PDB validator,
                    ILVerify, force-JIT, differential test run, hit oracle
```

Each stage has one job and one kind of failure:

| Stage | Job | Fails with |
| --- | --- | --- |
| Read | bytes to a faithful in-memory model of PE, metadata, IL and PDB | `MalformedImage(offset, reason)` |
| Classify | decide whether we will touch this module at all | `Refused(reason)` (section 7.4) |
| Model | a typed, editable view: methods as instruction lists with labels, EH clauses and sequence points attached to instructions, not offsets | invariant violation in the input |
| Modify | insert probes, add the probe class, build the **probe plan** | `CannotInstrument(method, reason)` |
| Write | re-encode bodies and tables, recompute every derived field, serialize | invariant violation in the output |
| Verify | re-read the output from bytes and check it independently | `VerificationFailed(check, detail)` |

The **model** is where most correctness lives. Chapter 3 showed why
instructions must be objects with identity, not offsets. A branch says
"go to *that* instruction", and the writer turns it back into an offset.
The same goes for everything else that holds an IL offset (chapter 4,
section 4.8): EH clause boundaries, sequence points, local scopes, hoisted
scopes, async stepping info. In the model they all point at instructions.
In the bytes they become numbers again, computed once, at write time.

> **What goes wrong if...** the model keeps raw offsets and "adds 10 to
> everything after the insertion point"? It works for straight-line code and
> fails for the cases that matter. Is a branch to the instruction you inserted
> before meant to land on the probe or after it? (On the probe, or the hit is
> lost.) Is a scope that *starts* at that instruction meant to include the
> probe? (Yes, for the first scope of the method.) An offset cannot answer
> these questions. An instruction reference with an explicit rule can.

---

## 7.2 Inserting Probes, And Why Retargeting Is Not Optional

The probe is two instructions:

```text
ldc.i4   <probe id>              short forms: 1 byte for ids 0-8 (ldc.i4.0 ..
                                 ldc.i4.8), 2 bytes up to 127 (ldc.i4.s),
                                 otherwise 5 bytes
call     __Probes::Hit(int32)    28 tt tt tt tt   (MethodDef token)
```

so 6 to 10 bytes. It pushes one value and the call pops it, so it leaves the
stack as it found it. It needs one extra slot of `maxstack` where it is
inserted. Do not assume that slot is the first: a `catch` handler starts with
the exception object already on the stack, so a probe at a handler's start
runs at depth 1 (`Guarded` needs `maxstack` 2 after instrumentation). Chapter 3 covers recomputing `maxstack`, tiny-to-fat header
promotion and short-to-long branch widening.

Here is `Abs` before and after (`miniprobe`, full retargeting, real output):

```text
BEFORE (20 bytes)                     AFTER (50 bytes)
                                      IL_0000: ldc.i4.0
                                      IL_0001: call __Probes::Hit
IL_0000: nop          <- SP line 6    IL_0006: nop           <- SP line 6
                                      IL_0007: ldc.i4.1
                                      IL_0008: call __Probes::Hit
IL_0001: ldarg.0      <- SP line 7    IL_000D: ldarg.0       <- SP line 7
IL_0002: ldc.i4.0                     IL_000E: ldc.i4.0
IL_0003: clt                          IL_000F: clt
IL_0005: stloc.0                      IL_0011: stloc.0
IL_0006: ldloc.0      <- hidden       IL_0012: ldloc.0       <- hidden
IL_0007: brfalse.s IL_000E            IL_0013: brfalse.s IL_0020   (probe 3)
                                      IL_0015: ldc.i4.2
                                      IL_0016: call __Probes::Hit
IL_0009: ldarg.0      <- SP line 8    IL_001B: ldarg.0       <- SP line 8
IL_000A: neg                          IL_001C: neg
IL_000B: stloc.1                      IL_001D: stloc.1
IL_000C: br.s IL_0012                 IL_001E: br.s IL_002A        (probe 4)
                                      IL_0020: ldc.i4.3
                                      IL_0021: call __Probes::Hit
IL_000E: ldarg.0      <- SP line 9    IL_0026: ldarg.0       <- SP line 9
IL_000F: stloc.1                      IL_0027: stloc.1
IL_0010: br.s IL_0012                 IL_0028: br.s IL_002A        (probe 4)
                                      IL_002A: ldc.i4.4
                                      IL_002B: call __Probes::Hit
IL_0012: ldloc.1      <- SP line 10   IL_0030: ldloc.1       <- SP line 10
IL_0013: ret                          IL_0031: ret
```

Every branch that used to land on a line's first instruction now lands on
that line's **probe**: `brfalse.s` goes to probe 3 (line 9), and both `br.s`
go to probe 4 (line 10). That is what "retargeting" means. The hidden point
at `IL_0012` gets no probe, because it is not a line.

We ran the same tests three ways. The tests pass in all three:

| Rewriter mode | ILVerify 9.0.0 | `Abs(-3)`, `Abs(3)` | `Guarded(0)` | `Abs` probe hits |
| --- | --- | --- | --- | --- |
| full retargeting | All Verified | 3, 3 | -1 | `2 2 1 1 2` (correct) |
| `--no-retarget` | **All Verified** | 3, 3 | **InvalidProgramException** | `2 2 1 0 0` (**wrong**) |
| `--bad` (only `ldc.i4`) | errors, e.g. `[ReturnEmpty] Stack must contain only the return value` at `Abs` offset 0x18 | crash | crash | n/a |

Read the middle row twice. It holds three lessons:

1. **Without retargeting, hits are silently lost.** The branches still jump to
   the original instructions and skip the probes, so lines 9 and 10 of `Abs`
   read 0 hits after `Abs(3)` ran them. No test fails. Only a test that checks
   the **hit counts** against known-correct values notices. Coverage bugs do
   not make tests fail. They make reports lie.
2. **Without retargeting, some exception regions become invalid.** If a
   handler's start is not moved onto its probe, the probe becomes the tail
   of the region in front of it, after that region's `leave`. The region
   now ends with code that falls through into the handler, which IL forbids
   even when that code is unreachable. That is our reading of the bytes;
   what we observed is that the JIT rejected `Guarded` at its first call.
3. **ILVerify passed that broken program.** It reported every method as
   verified, and the runtime then threw `InvalidProgramException`. ILVerify is
   a strong check, but it is not the JIT, and "verified" is not "runs". (We
   did not dig into which ILVerify rule should have caught this; the
   observable fact is enough to change the design.)

The `--bad` row is our **negative control**. It shows that ILVerify was
really running and really checking: a deliberately broken stack is caught.
Without a control like this, an "All Verified" from a misconfigured
verifier would look exactly like a pass (CLAUDE.md rule 19).

---

## 7.3 Identity: What Must Change, And What Must Not

A rewritten module is a **different module**. Chapter 4 listed the identity
fields. Here is what Cecil did with each, and what we want:

| Field | Original | After Cecil (`miniprobe`) | What we want |
| --- | --- | --- | --- |
| MVID | `c68e1d5a-8268-...` | **unchanged** | new, derived from the output (below) |
| COFF TimeDateStamp | `0x858D1AE1` (a hash) | **unchanged** | new, derived from the output |
| Reproducible entry (type 16) | present | **kept** | keep, and make it true |
| CodeView GUID + stamp | `1e1a7983-...` / `0xDFF6625A` | new | new = PDB ID |
| CodeView path | the `obj/` path | **absolute output path** (`/tmp/.../rewrite/out/Lab.Cs.pdb`) | file name only |
| PdbChecksum | matches | recomputed, matches | recomputed |
| PDB ID shape | `FromHash` (RFC 4122 bits set) | raw SHA-256 bytes, **not** `FromHash`-shaped | `FromHash`, like Roslyn and F# |
| Assembly name, version, public key | `Lab.Cs 1.0.0.0` | unchanged | **unchanged** (section 7.5) |

### Why a new MVID

The MVID is "this exact module". Chapter 6, lesson 4 makes every hit snapshot
carry the MVID of the **instrumented** module, so the reporter can refuse
hits from the wrong build. If instrumentation keeps the original MVID, the
original and instrumented modules are indistinguishable by identity. A run
that accidentally loads the uninstrumented copy would then produce a
snapshot that passes the identity check. The canary probe catches that case
too, but two independent checks are the point (rule 19).

Changing the MVID is safe for ordinary test runs. The MVID is not part of
the assembly name, so references and binding do not use it. Tools that cache
by MVID (debuggers, hot reload, some serializers) correctly see a new module.

### How to derive it

Do what Roslyn does for deterministic builds. SRM's `ManagedPEBuilder` takes
a `deterministicIdProvider`: serialize with the MVID and stamp zeroed, hash
the bytes, then patch both from the hash (`BlobContentId.FromHash`, chapter
4). The result is deterministic, so the same input, tool version and options
give a byte-identical output. That makes the kept **Reproducible** entry
true again, and it makes instrumented outputs cacheable by input hash.

> **What goes wrong if...** you keep the original COFF stamp and the
> Reproducible entry, as Cecil did? The file still claims "my identity fields
> are hashes of my content", and the claim is false. Anything that relies on
> it, such as a build cache or a reproducibility checker, now gives the wrong
> answer.

### The CodeView path

Cecil wrote the absolute output path into the DLL. Two problems follow. The
output now depends on **where** you wrote it, which breaks determinism. And
it leaks a host path (on CI, a runner's workspace path) into an artifact.
Write the file name only, as the embedded-PDB build in chapter 4 did
(`Lab.Emb.pdb`). Readers pair DLL and PDB by PDB ID, not by path.

---

## 7.4 What To Refuse

A coverage tool for this repository has to handle exactly one kind of input
well: Debug, IL-only, deterministic builds of our own C# and F# libraries.
Everything else should be refused **with a precise reason**, and a refused
module is reported as "not instrumented" (chapter 6, exit 3), never as 0%.

| Input | How to detect it | Why refuse |
| --- | --- | --- |
| ReadyToRun image | CLI flags has `ILLibrary` (0x4); `ManagedNativeHeader` non-zero, pointing at `RTR\0`; COFF Machine is OS-XORed (0xFD1D on Linux x64) | native code was compiled from the *old* IL; see below |
| Mixed-mode / C++/CLI | `ILOnly` (0x1) clear; native entry point flag (0x10); `VTableFixups` directory non-zero; extra native sections or imports | native code and IL share data and calling conventions we cannot rewrite |
| Missing or mismatched PDB | no CodeView entry; PDB not found; PDB ID mismatch; `PdbChecksum` mismatch | without the PDB, "line 17" is undefined (chapter 4) |
| Source changed since build | PDB document hash != SHA-256 of the file on disk | a report would annotate the wrong text |
| Reference assembly | `ReferenceAssemblyAttribute`; bodies are `throw null` | nothing executes |
| Already instrumented | our probe class is present; coverlet's `Coverlet.Core.Instrumentation.Tracker.*` type is present | double probes; wrong counts |
| Uncompressed / EnC metadata | `#-` stream instead of `#~`; `ENCLog`/`ENCMap` tables (0x1E, 0x1F) non-empty | layouts that normal compilers do not produce; a sign of edit-and-continue output or tampering |
| Multi-module assembly | `File` table (0x26) lists `.netmodule` files | probes in other modules would not be in this file |
| Obfuscated or hand-crafted | any invariant failure from the reader: overlapping streams, out-of-range indexes, unsorted sorted tables, bodies that overrun their section, invalid opcodes, EH clauses off instruction boundaries | if the reader cannot prove the model faithful, the writer cannot be either |

### ReadyToRun, concretely

We published `Lab.R2R` with `PublishReadyToRun` for `linux-x64`:

```text
COFF Machine           : 0xFD1D  = 0x8664 (AMD64) XOR 0x7B79 (Linux override)
CorFlags               : ILLibrary (0x4)            <- ILOnly is NOT set
ManagedNativeHeader    : rva=0x31600 size=160
  52 54 52 00 0a 00 01 00 4a 00 00 00 0c 00 00 00
  "RTR\0"     v10.1       flags=0x4A  12 sections
```

The XOR constant comes from `src/coreclr/inc/pedecoder.h` line 102
(`IMAGE_FILE_MACHINE_NATIVE_OS_OVERRIDE`) at `dotnet/runtime@0b981f3d0cc7`;
the header from `docs/design/coreclr/botr/readytorun-format.md`. An R2R image
still contains the IL. In principle one could **strip** the native code:
clear `ILLibrary`, set `ILOnly`, zero `ManagedNativeHeader`, restore the
Machine field. Then the runtime would JIT from our rewritten IL. But that
gives up the reason the image was R2R in the first place, and it is one more
format to get exactly right. Test projects in this repository are never R2R,
so refusing is both safer and cheaper.

Cecil's behaviour here is a lesson of its own. Asked to write the R2R module
it threw `NotSupportedException: Writing mixed-mode assemblies is not
supported`, and it left a **0-byte output file** behind. Loading that file
gives `BadImageFormatException`. A tool that failed but left a file where the
test run expects a DLL turns one clear error into a confusing one later. Our
writer must never expose a partial file (section 7.6).

---

## 7.5 Strong Names And Signing

A strong-named assembly carries a public key in its `Assembly` row, the
`StrongNameSigned` CLI flag (0x8), and a `StrongNameSignature` directory that
holds an RSA signature over the file. We built `Lab.Signed` with a fresh
1024-bit key:

```text
CorFlags                : ILOnly|StrongNameSigned (0x9)
StrongNameSignature dir : size=128                      (1024-bit RSA)
Assembly                : Lab.Signed publicKey=160 bytes
signature bytes         : 4c 09 14 87 ...
```

After a Cecil rewrite **without** the private key:

```text
CorFlags                : ILOnly|StrongNameSigned (0x9)   <- still claims signed
Assembly                : publicKey=160 bytes             <- kept
signature bytes         : 00 00 00 00 ... (all 128 zero)
```

.NET 9 loaded and ran it, with correct probe hits. .NET (Core) does not
validate strong-name signatures; the name is identity, not security. So for
this repository's targets (all `net9.0`) the options are:

| Option | Needs the private key? | Result on .NET 9 |
| --- | --- | --- |
| Keep public key and flag, zero the signature (what Cecil did) | no | loads; the file claims a signature it does not have |
| Keep public key, **clear** the `StrongNameSigned` flag, zero the signature | no | loads; the file no longer claims a signature (we did not run this variant) |
| Re-sign with the original key | **yes** | loads; a valid signature |
| Remove the public key | no | **breaks** every reference that names the public key token |

Recommendation: never remove the public key, because it is part of the
assembly's name. Do not ask for the private key either: an instrumenter has
no business holding signing authority (rule 18). Prefer clearing the flag so
the file is honest, verify that variant on every runtime we target, and
refuse strong-named inputs for any target framework that validates
signatures.

---

## 7.6 Writing: Derived Fields And Atomic Output

The writer recomputes every derived field. It must never copy one through:

```text
per method:  code size; header format (tiny/fat); maxstack; EH section
             (small/fat clauses); local signature unchanged
metadata:    row counts; heap sizes; index widths; sorted tables re-sorted
             (InterfaceImpl, CustomAttribute, NestedClass, ...); new rows
             for the probe class, its field, its methods
PE:          section sizes and RVAs; data directories; CLI header
             (metadata RVA/size, flags); the PE checksum: recompute it if
             the input had one, keep 0 if it was 0 (our Lab.Cs has 0;
             chapter 1, section 1.14 shows the algorithm)
identity:    MVID + COFF stamp (7.3); PDB ID; CodeView; PdbChecksum;
             embedded PDB re-deflated if the input had one
PDB:         everything in chapter 4's table 4.8
```

### Atomic output

```text
1. write  out/.Lab.Cs.dll.tmp-<random>  and  out/.Lab.Cs.pdb.tmp-<random>
2. flush and fsync both
3. re-open both temporary files, re-read, verify identity (7.7, level 1)
4. rename the PDB into place, then the DLL      (rename is atomic on one
                                                 file system)
5. on any failure: delete the temporaries; leave out/ as it was
```

Rename the PDB first. A reader that sees the new DLL then also sees the new
PDB. A crash between the two renames leaves a new PDB next to an old DLL,
which the PDB ID check rejects, rather than the reverse case of a new DLL
silently paired with an old PDB.

Write to a **separate output directory**, never over the input (chapter 6,
lesson 6). Then the original build output is never at risk, and there is
nothing to restore.

---

## 7.7 Verification In Layers

No single check is enough. Section 7.2 showed ILVerify passing a program the
JIT rejects. Chapter 4 showed ILVerify passing a broken PDB. So we stack
independent checks, cheapest first:

| Level | Check | Catches | Missed in our lab by the levels above it |
| --- | --- | --- | --- |
| 1 | **Re-read** the output with an independent reader; DLL-PDB identity (PDB ID, checksum, MVID changed, Reproducible true) | serialization bugs, torn writes, identity drift | — |
| 2 | **Structural diff**: every table row, heap entry and body of the output equals the input except where the probe plan says it changed | accidental changes to code we did not mean to touch | — |
| 3 | **PDB validator**: first scope `[0, codeSize)`; scopes nest; every offset on an instruction boundary and below the code size; one MDI row per MethodDef; CDI offsets in range | Cecil's `LocalScope` and async catch-handler bugs (chapter 4) | ILVerify does not read PDBs |
| 4 | **ILVerify** (with `--bad`-style negative control) | stack errors, type errors, invalid branch targets | — |
| 5 | **JIT every method**: load the module and force compilation of every method (`RuntimeHelpers.PrepareMethod`) | `InvalidProgramException` that ILVerify misses (the `--no-retarget` case) | ILVerify said "Verified" |
| 6 | **Differential test run**: the test suite against original and instrumented builds; the sets of passed and failed tests must be equal | behaviour changes | — |
| 7 | **Hit oracle**: fixture methods with hand-derived expected hit counts per probe | lost or misplaced hits (`2 2 1 0 0` vs `2 2 1 1 2`) | all of the above: tests still passed |

Level 7 is the one people skip, and it is the one that caught our worst bug.
A fixture library with small methods (`Abs`, a loop, try/catch/finally,
`async`, `switch`, a lambda, an F# match, an F# `task`) and a table of
expected hits per probe for a fixed call sequence is cheap to write once and
catches whole classes of placement bugs. Build it in both C# and F#, and in
Debug and Release, because chapter 4 showed that the four combinations emit
different sequence points.

### The no-op round trip

Before inserting a single probe, the tool must be able to read a module and
write it back unchanged in meaning: same tables, same bodies, same PDB
content, with only the identity fields recomputed. Our Cecil `--noop` run is
a cautionary example. The output's PDB dropped three unused `obj/` documents
(5 rows down to 2), re-encoded document names, moved the `#Pdb` stream to the
end, and produced a non-`FromHash` PDB ID. None of that broke anything here.
But each is a place where "round trip" quietly meant "rewrite to the
library's taste". For our own writer, the no-op round trip is the first test
written, and level 2's structural diff is how it is judged.

---

## 7.8 Hostile Input: Fuzzing The Reader

The reader parses bytes that came from a compiler, but a test can hand it
anything. A reader that crashes with a random exception type, hangs, or
allocates gigabytes on a corrupt file is a bug, and on a shared CI runner it
can also be a denial of service. So the reader gets fuzzed from day one.

We tried two quick mutation fuzzers on existing Python code. They are short
scripts: flip, truncate or insert bytes in real inputs, then record what
happens.

**The repository's `clr-pe-file` decoder**, 3,000 mutants of `Plain.dll`
(1 to 3 random byte changes each):

```text
accepted (decoded without error)   2,328
ValueError                           203   "subsection not found"
UnicodeDecodeError                   375   (a ValueError subclass)
IndexError                            45   "index out of range"
struct.error                          38   "unpack_from requires a buffer ..."
KeyError                              11   "16785384"
slowest single decode                 < 1 s
```

**Our sequence point decoder** (`decode_sp.py`, chapter 4), 20,000 mutants
of the real blobs: 8,818 accepted, 9,399 `IndexError`, 1,783 `ValueError`.

What this tells us about the reader we need:

- **One error type.** Five different exception types means a caller cannot
  tell "malformed input" from "bug in the reader". Every bounds failure
  should raise `MalformedImage(offset, reason)`. Anything else escaping the
  reader is a reader bug, and the fuzz harness should fail on it.
- **Bounds-checked cursors everywhere.** `IndexError` and `struct.error` are
  unchecked reads past the end of a buffer. Read through a cursor type that
  knows its limit.
- **Resource limits before allocation.** A row count is attacker-controlled.
  Check `rows * rowSize <= stream size` before allocating anything.
  Signatures nest, so cap the nesting depth. Bound the number of method
  bodies, EH clauses and sequence points by the bytes that encode them.
- **Accepted is not the same as correct.** 78% of PE mutants decoded without
  error. Many flips land in IL or padding, which the PE decoder does not
  interpret. The model's invariant checks (section 7.4, last row) and the
  differential reader (section 7.9) are what turn "decoded" into "trusted".

---

## 7.9 Dependency Injection And Capabilities (CLAUDE.md Rules 16-19)

The tool touches files, so the repository's capability rules apply directly.
The shape that satisfies them:

```text
   APPLICATION BOUNDARY  (the CLI / MSBuild task; required_capabilities.json
   |                      declares exactly these grants)
   |   reads:  input.dll, input.pdb            (exact files, read-only)
   |   writes: out/ (create + rename only)     (one directory, reviewed)
   |   binds:  FileByteSource, AtomicFileSink, FileHitSink
   v
   +--------------------------------------------------------------------+
   | instrumenter library      capabilities: []                         |
   |   Instrument(IByteSource dll, IByteSource pdb,                     |
   |              IArtifactSink sink, InstrumentOptions opts)           |
   |   -> InstrumentResult | Refused | MalformedImage | ...             |
   |   pure: no clock, no randomness, no environment, no file APIs      |
   +--------------------------------------------------------------------+
   | probe runtime (inside the instrumented module)   capabilities: []  |
   |   static int[] Hits; Hit(int); Canary()   no I/O at all            |
   +--------------------------------------------------------------------+
   | harness adapter     receives IHitSink; snapshot at session end     |
   +--------------------------------------------------------------------+
   | reporter library     capabilities: []                              |
   |   Report(ProbePlan, CoverageSnapshot[], ISourceHashes) -> Report   |
   +--------------------------------------------------------------------+
```

Points worth noticing:

- **The libraries declare no capabilities.** Like
  `code/packages/fsharp/csharp-parser/required_capabilities.json` today, they
  declare `"capabilities": []` and receive narrow interfaces (rule 17).
  `IByteSource` exposes "give me these bytes", not "open a path". That also
  makes the core testable without a file system.
- **No ambient nondeterminism.** The temporary-file name in section 7.6 needs
  randomness, but only at the boundary. Inside the library, identity comes
  from content hashes, so the library needs neither a clock nor a random
  source. Determinism (7.3) and capability hygiene ask for the same thing.
- **Smallest authority** (rule 18). Read grants name the two input files.
  The write grant is the one place that needs a directory, because atomic
  rename creates files there. That is a broader target than a single file,
  so it needs the explicit justification rule 18 asks for. It is write-only
  (create and rename; no read, no delete outside our temporaries), and it is
  never the input directory.
- **Defense in depth** (rule 19). The capability declarations are one
  layer. The others are: a static check that the library assemblies
  reference no `System.IO.File*`, `Environment`, `DateTime.Now` or
  `Random` APIs; a test that runs the library with sinks that **refuse**
  every call and checks that it fails cleanly; and a sandboxed run of the
  CLI that observes it opening only the granted paths. Each layer gets its
  own negative control: a deliberately non-compliant build that the layer
  must reject.

### Test doubles and fault injection

Because every effect goes through an interface, every failure can be
simulated without touching a disk:

| Double | Simulates | Expected behaviour |
| --- | --- | --- |
| `MemoryByteSource(bytes)` | any input, including fuzz mutants | typed result, never a stray exception |
| `TruncatingByteSource(n)` | a file shorter than its headers claim | `MalformedImage` at the right offset |
| `RecordingArtifactSink` | a normal write | byte-identical output on two runs (determinism) |
| `FailAfterNBytesSink(n)` | disk full / I/O error mid-write | no artifact committed; error names the artifact |
| `FailOnCommitSink` | rename fails | temporaries cleaned up; input untouched |
| `RefusingHitSink` | the harness cannot deliver | distinct "no coverage data" failure (chapter 6, exit 2) |
| `StaleSnapshot(mvid=original)` | hits from the uninstrumented build | identity mismatch (exit 4) |

---

## 7.10 Reuse Or Write New? The Repository's Python Packages

The repository already has CLR tooling in Python. We measured it against the
lab's real DLLs (chapters 2 and 3 have more detail):

| Package | Size | What it does | Measured on real C#/F# DLLs |
| --- | --- | --- | --- |
| `clr-pe-file` | 1,290 lines | PE, CLI header, metadata root and streams; TypeRef, TypeDef, MethodDef, MemberRef, AssemblyRef and StandAloneSig tables; tiny and fat method headers | **fails** on `Lab.Cs`, `Lab.Fs` and the R2R build: `Unsupported CLR signature element type 0x15` (`GENERICINST`, from `Task<int>`). Decodes the generic-free `Plain.dll` (6 methods). No EH sections, debug directory or PDB. |
| `clr-bytecode-disassembler` | 249 lines | about 35 opcodes | on `Plain.dll`: 4 methods OK; `Abs` fails at `0x65` (`neg`), `Guarded` at `0xDE` (`leave.s`) |
| `cil-bytecode-builder` | 535 lines | IL emission with labels and short/long branch relaxation | the right *idea* for the model's branch handling; no EH, no PDB |
| `cli-assembly-writer` | 1,317 lines | writes minimal PE/CLI files from scratch | no debug directory, no strong-name directory; cannot round-trip an existing file |
| `cli-runtime-model` | 908 lines | runtime state objects for an interpreter | not relevant to rewriting |

So the Python packages cannot instrument the repository's real assemblies
today, and making them able to would mean writing most of a reader, a
writer and a PDB codec. That is the same work as the tool itself.

A practical split:

- **The tool itself** runs where the tests run: in .NET. It reads and writes
  through `System.Reflection.Metadata` (SRM). SRM ships with the runtime,
  and both Roslyn and the F# compiler use it to write the very files we
  instrument. SRM does **not** offer "load, edit, save". Its reader and its
  builders are separate. Copying every table from reader to builder, and
  re-encoding bodies, is our code, and that is where the round-trip tests of
  section 7.7 focus. We avoid Mono.Cecil because its convenience hides
  exactly the decisions this chapter says we must make explicitly. In the lab
  it shifted scopes wrongly, rewrote the async catch handler, kept the MVID,
  embedded absolute paths and left a 0-byte file.
- **The Python packages become the independent oracle.** Extend
  `clr-pe-file` with `GENERICINST` and the rest of the signature grammar,
  EH sections, the debug directory and a Portable PDB reader (chapter 4's
  `decode_sp.py` is a seed). Extend `clr-bytecode-disassembler` to the full
  opcode table. Then every instrumented output can be read by two
  independent implementations, in two languages, and their dumps compared.
  That is verification level 1 done properly, and it keeps the packages'
  learning value.
- **Both readers get the fuzz harness** of section 7.8, with the same seed
  corpus: the fixture library in C# and F#, Debug and Release, plus the
  repository's own test assemblies.

---

## 7.11 Exercises

**1.** A branch targets the instruction at which you insert a probe. Should
the branch land on the probe or on the original instruction? What breaks in
each case?

> *Answer.* On the probe. Landing on the original instruction skips the
> probe, so that line's hits are lost whenever it is reached by a jump (our
> `Abs`: `2 2 1 0 0` instead of `2 2 1 1 2`). If the instruction also starts
> a handler, leaving the probe behind can make a protected region fall
> through its end, which the JIT rejects.

**2.** ILVerify reports "All Classes and Methods Verified" for your output.
List two things that can still be wrong, with an example of each from this
chapter.

> *Answer.* (a) The JIT may still reject a method: `--no-retarget` passed
> ILVerify and threw `InvalidProgramException`. (b) The PDB may be wrong:
> ILVerify does not read it, and Cecil's output had a first `LocalScope`
> starting at `IL_0006`. Also (c): hit counts may be wrong while everything
> verifies and every test passes.

**3.** Why is "keep the original MVID" a problem for a coverage tool even
though the runtime does not care?

> *Answer.* The snapshot's identity check cannot then distinguish hits from
> the instrumented module from a run that loaded the original. One of the two
> independent guards against "wrong copy loaded" is gone.

**4.** Your writer crashes after renaming the DLL into place but before
renaming the PDB. What does the next reader see, and how does section 7.6
avoid this?

> *Answer.* A new DLL whose CodeView PDB ID names a PDB that does not exist
> next to it. Old PDB, new DLL: a careless reader could pair them and map
> offsets wrongly. Renaming the PDB first means the only possible torn state
> is new PDB with old DLL, which the PDB ID check rejects.

**5.** A module has `CorFlags = 0x4` and a non-zero `ManagedNativeHeader`.
What is it, and what do you do?

> *Answer.* A ReadyToRun image (`ILLibrary` set, `ILOnly` clear). Refuse it
> with a precise reason, and report the module as "not instrumented", never
> as 0%.

**6.** Design a negative control for verification level 3 (the PDB
validator).

> *Answer.* Take a correct output and mutate its PDB in each way the validator
> claims to catch: move the first scope's start to a non-zero offset, put a
> sequence point offset past the code size, put an offset in the middle of an
> instruction, drop a `MethodDebugInformation` row. Each mutant must fail with
> the matching check name.

**7.** Why does the instrumenter library need no clock and no random source,
even though it creates new GUIDs?

> *Answer.* The new MVID, COFF stamp and PDB ID are all derived from content
> hashes (`BlobContentId.FromHash`). Only the temporary file names at the
> application boundary need randomness.

---

## 7.12 Checklist

Reading and classifying:

- [ ] One typed error for malformed input; fuzz harness fails on any other
      exception, hang or excessive allocation.
- [ ] Refuse, with a reason: R2R, mixed-mode/C++/CLI, missing or
      mismatched PDB, changed source, reference assemblies, already
      instrumented, `#-`/EnC metadata, multi-module, invariant failures.
- [ ] Refused modules are reported as "not instrumented", never as 0%.

Modelling and modifying:

- [ ] Instructions are objects; branches, EH boundaries, sequence points and
      every PDB offset point at instructions, never at numbers.
- [ ] Probes go before each visible sequence point; branches and EH
      boundaries that targeted that instruction move to the probe.
- [ ] Probe ids are deterministic (method token order, then IL offset) and
      recorded in a probe plan with document, span, method and original
      offset.

Writing:

- [ ] Recompute every derived field; copy none through.
- [ ] New MVID and COFF stamp from a content hash; Reproducible kept and true;
      CodeView path is a file name only; PDB ID via `FromHash`.
- [ ] Never remove a public key; never require a private key.
- [ ] Separate output directory; temporaries, fsync, rename PDB then DLL;
      clean up on failure; never a partial file.

Verifying:

- [ ] Independent re-read and identity check.
- [ ] Structural diff against the input and the probe plan.
- [ ] PDB validator, with mutant-based negative controls.
- [ ] ILVerify, with a deliberately invalid control.
- [ ] Force-JIT every method.
- [ ] Differential test run: same pass/fail sets.
- [ ] Hit oracle on C# and F# fixtures, in Debug and Release.

Capabilities:

- [ ] Libraries declare `"capabilities": []` and receive narrow interfaces.
- [ ] The application boundary grants exact input files read-only and one
      output directory create/rename-only, with a written justification.
- [ ] Static, test-double and sandbox checks, each with a negative control.
