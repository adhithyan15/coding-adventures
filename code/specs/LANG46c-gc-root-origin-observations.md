# LANG46c: bounded native GC root-origin observations

## Question

The Linux x86-64 unoptimized fixtures in LANG46b retain 34 bytes after the
helper returns. A separate integer-only stack-reuse call changes the result to
13 bytes. Neither result identifies a root or justifies dropping a conservative
scan. Issue #23858 needs an observation of the actual inputs to collection.

## Observation contract

Observe an already emitted, retained, hash-bound native fixture in a fresh owned
process. On Linux x86-64, an external debugger may stop that process at the entry
to `collect_precise_from` and `FlatHeap::collect_mixed`. It must use the actual
image's symbols and disassembly to establish argument locations and heap layout;
Rust's internal ABI is not a stable cross-build interface.

At the first entry, record the explicit frame-chain anchor. At the second entry,
read the heap's live block list, exact root-slot addresses and values, and each
conservative region's words. Classify candidate words using the collector's
actual raw and low-three-bit-stripped rules and inclusive payload-end bound.
Record each matching source address and whether it belongs to an exact slot or
a particular conservative region. Distinguish the below-anchor collector span
and the explicit register spill from the remaining indexed conservative spans.
Do not attribute those remaining spans to a caller or fallback without a separate
frame-chain and stack-map analysis. Preserve overlapping regions rather than
deduplicating away their provenance.

The observer must not call code inside the stopped process, allocate managed
objects there, change roots or registers other than the instruction pointer
needed to resume a restored debugger breakpoint, or edit the on-disk image.
Restore each breakpoint instruction before stepping it. A debugger stop changes
timing; observations apply to the traced invocation and are not an equivalence
proof for every untraced run.

## Bounds and controls

Use a parent-owned child only, never attach to an existing process. Bound object,
slot, region, frame, total-read and event counts. Validate readable address
ranges before reading memory. Keep the observer outside the managed heap and
omit unrelated stack contents from reports. Restrict fixture launches to a
reviewed image allowlist, with CPU, address-space, output and core limits.
Collect the actual child status and distinguish debugger/setup errors, signals,
resource stops and normal program return data.

A constant-42 fixture establishes the debugger's launch/wait path independently
of GC layout. An intentionally wrong expected hash must refuse before launch.
An intentionally wrong observed result must be rejected by the comparison.
Root records require a verified image, one observed collection, finite valid
heap blocks and source addresses that match the reported root category. Missing
symbols, unsupported ABI/layout, unreadable spans or exhausted bounds are
refusals, never empty-root success.

## Interpretation and exclusions

Relate observed payloads to the fixture's two literal buffers and concatenated
buffer using their lengths and bytes. State exactly which recorded words can
keep which objects alive. A word in an active collector frame does not by itself
establish who last wrote it; distinguish current retaining location from its
earlier producer. Comparing a stack-reuse fixture may narrow that question but
must not silently redefine the original test.

Keep the existing 13-byte assertion, collector code, caller-register spill and
conservative fallbacks intact. This diagnostic does not repair GC, establish
complete coverage, qualify another build profile or platform, or prove a
complete root set for arbitrary code.

## Observed collector-frame retention

Two fresh debugger-owned executions of the retained LANG46b images, emitted from
source revision `cb3c27b`, used Linux x86-64, Rust 1.100.0 and the explicitly
unoptimized profile recorded in LANG46b. Each stopped before the first
instruction of `collect_mixed`, with all three string buffers still allocated.
Payload lengths and bytes identified the 10-byte `AB`, 11-byte `CDE` and 13-byte
`ABCDE` buffers, including each eight-byte length prefix.

Here `A` is the naked entry trampoline's frame-chain anchor. Ranges exclude their
upper endpoint. All observed candidates below were raw, exact payload bases.

| Root input | Helper, returned 34 live bytes | Helper after 32-word stack reuse, returned 13 |
|---|---|---|
| Exact slots | `A+56` names `ABCDE` | `A+72` names `ABCDE` |
| Collector span `[A-288,A)` | `A-88` names `CDE`; `A-24` names `AB` | No candidate naming any of the three buffers |
| Explicit register spill `[A-232,A-88)` | No candidate naming any of the three buffers | No candidate naming any of the three buffers |
| Remaining indexed conservative span | No candidate naming any of the three buffers | No candidate naming any of the three buffers |

Whole-function disassembly identifies the two helper-case locations more
closely. The collector body establishes `bodyRBP=A-16` and reserves 256 bytes.
`A-88` is its `bodyRBP-0x48` collection-result slot: on the valid-stack normal
path it is written only after the collection call returns. `A-24` is
`bodyRBP-8`, an exception-cleanup discriminator written on cleanup edges, with
no normal-path write before collection. Neither location is a saved caller
register or part of the explicitly initialized register-spill buffer.

Thus these traced invocations locate a concrete candidate-root route to excess
retention: the conservative collector-frame scan presents pre-existing contents
of its own not-yet-written scratch slots as roots. The comparison has no such
literal candidates and returns 13. This identifies current retaining locations;
it does not identify which earlier instruction produced their old contents or
prove behavior for every invocation or profile.
No intervention establishes that removing those words alone would free the
buffers or that they are the only possible retaining inputs.

The owned launch control returned 42 with no GC snapshot. Wrong whole-image
hashes were refused before launch; comparing that saved control result against
43 was rejected without another execution. Each traced image had the same
whole-file hash before and after execution, one collected owning wait, empty
output and no observer errors. Debugger stops did not call into the managed
process or alter its root values.

The collector and original 13-byte assertion remain unchanged. A future repair
must preserve incoming live caller-register values before excluding collector
scratch storage; simply advancing the scan start past compiled collector frames
could discard values a compiler prologue saved there. These observations are not
that repair or a coverage, platform, or release qualification.
