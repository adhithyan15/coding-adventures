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
