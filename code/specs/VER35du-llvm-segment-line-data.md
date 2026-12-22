# VER35du — Bounded LLVM segment-to-line data reconstruction

#21398 under #21303/#21161/#21158 follows reviewed numeric-data delivery
#21399 for #21390. PR babysitting and genuine CI/conflict repairs remain first
priority. Main was freshly fetched and integrated before selecting this item.
Commit this contract before implementation. No native exporter or host parser.

## Scope and public source

Pinned public rust-lang/llvm-project revision
0a5579eb649d3634a9c30ac873300cc2944fa070 exports JSON3.1.0 segment tuples
`[line,column,count,hasCount,isRegionEntry,isGapRegion]`. Implement a separately
named **segment-array data profile**, not admission of an LLVM JSON document.
Full document/version/header/filename/function/branch/expansion/MCDC/summary
and source-role admission stays separate. Arrays carry no authenticated origin.

Use the pinned CoverageMapping.cpp `LineCoverageStats`/`LineCoverageIterator`
and CoverageMapping.h constructor, alongside CoverageExporterJson.cpp and
CoverageExporterLcov.cpp. These public semantics are the reference, not naive
interval union. JSON counters clamp uint64 to INT64_MAX, whereas existing LCOV
data retains full uint64. Preserve all older LCOV/JSON/source/producer behavior.

## Closed data API and admission

Add `ver35_llvm_segment_lines.decode_segment_lines(payload)` with immutable
bytes only, no knobs, parser hooks, backend, command, path or injected service.
Use unchanged `ver35_llvm_json.decode_llvm_json` for bounded original grammar,
duplicates, types and numeric lexemes. The root must be a list; each member is
a list of exactly six fields. No object wrapper, export header or extra field
is inferred, accepted or silently discarded. Fixed refusal messages never
include input data, counters, coordinates or private paths.

Bounds: nonempty raw input at most512KiB; the existing numeric adapter's depth18,
100000 structural-node/separator,64-character number and explicit exponent512
policies stay fixed. At most8192 segments. True int line/column in1..1000000;
true int count in0..INT64_MAX-1 (maximum accepted2**63-2). Refuse INT64_MAX as
ambiguous, larger and negative counters. Decimal/integral-exponent/string/bool
counters or coordinates must not coerce. The final three fields are true bools.
Coordinates are strictly increasing `(line,column)` pairs; duplicates and
out-of-order input refuse rather than sorting/deduplicating. The inclusive
first-to-last line scan span is at most4096; check this before reconstruction
or mapped-line allocation. Empty input array is valid with span0.

All segments are admitted before reconstruction. Retain exact raw bytes plus
immutable tuple copies of admitted segments and ordered unique mapped
`(line,count)` rows in a frozen result. Empty versus nonempty wholly unmapped
arrays remain distinguishable. Do not invent a constraint forcing count0
when hasCount is false: retain the admitted count and mirror the reference
algorithm, including its wrapped-count initialization. This profile validates
finite data semantics without claiming every admitted flag combination was
emitted by the native producer.

The result's description identifies the raw length/SHA256, explicit data-only
profile, segment/span/mapped/hit counts and unresolved mapping/source/producer/
origin/effect/eligibility boundaries. No threshold or pass/qualification verdict.
Hashing caller bytes establishes identity only. Empty/unmapped descriptions
must not divide by zero or imply perfect coverage.

## Reconstruction semantics

Visit lines from the first segment's line through the last segment's line,
inclusive, and never synthesize a trailing interval. Keep the last segment of
the previous nonempty line as `wrapped`; a line without new segments leaves it
unchanged. Gather current same-line segments in admitted column order.

Let starts be current non-gap segments with hasCount and isRegionEntry. Let
skippedStart mean the first current segment has no count and isRegionEntry.
The line is mapped when either:

- not skippedStart, and (wrapped hasCount or starts is nonempty); or
- any current segment hasCount and isRegionEntry, including a gap entry.

For a mapped line, initialize execution count from wrapped.count if wrapped
exists, otherwise0. If starts is nonempty, take the maximum of that initial
count and all starts' counts. When starts is empty, a counted gap entry may
map the line without contributing its count. Copy these perhaps surprising
reference semantics explicitly; no silent reinterpretation of gap/skipped
or wrapped flags. Append one row per mapped line, then advance the carried
segment only after that line has been evaluated. All loops/allocation are
bounded by the admitted segment count and scan span.

## Controls and remaining obligations

Use hand-derived cases for empty/unmapped/zero/nonzero data, absent lines,
wrapped carry, multiple same-line starts/max selection, skipped first segment,
later counted entry remapping, counted gap entries, non-entry gap behavior,
wrapped count without hasCount, same-line columns and final-line termination.
Independently compare a small exhaustive truth table of flag/count cases with
a direct literal model of the pinned public algorithm; a copied production
helper cannot supply expected values. Assert original bytes/immutable tuples,
fixed error text, no caller hooks and data-only descriptions.

Exercise malformed root/tuple/types/order/coordinates/saturation, actual8192
segment boundary and +1, actual4096 scan-span boundary and +1, raw512KiB and +1.
Prove a malformed later segment and overlong span refuse before reconstruction.
Keep original strict float refusals and existing full-uint64 LCOV behavior.
High meaningful focused coverage, full VER35/registry/Ruff/full documentation
shards/lessons/diff checks and independent exact-head read-only review precede
push. No native run is required for this pure data-only slice.

Later isolated JSON export, two-source admission and JSON-derived/LCOV row
comparison are separate backlog work. Both exports share CoverageMapping;
matching them is common-producer consistency, not raw mapping-universe
completeness or independently authenticated execution. Source/SDK/compiler/
production/branch/region coverage, physical reads, complete effects, capability
honesty, origin, hardware approval and eligibility remain unresolved. Do not
close #21303, adopt KILN/Warrant providers, add an executor/store, run candidate
code or perform registry/key/account/enrollment/F13 operations.

## Standalone main delivery

This bounded main delivery for #21398 preserves the reviewed production
implementation and uses the unchanged numeric and strict JSON dependencies
already merged on main. Migrate the older imported-function replacement
controls to direct byte fixtures and exact refusal assertions for current
CI-S16/#21985. Preserve real byte/count/span boundaries, independent reference
semantics and all public API/limit/refusal behavior. Review validation-before-
reconstruction ordering directly without adding parser/backend/limit hooks.
Unit controls do not establish runtime denial of ambient host services.
Full document/version/source/producer admission, raw mapping completeness,
effects, authenticated origin and qualification remain separate obligations.
No policy/allowlist/workflow change, native execution, registry or key operation.
