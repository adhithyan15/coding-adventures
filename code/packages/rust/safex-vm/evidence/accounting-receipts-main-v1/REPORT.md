# Main M2 accounting and receipt probes: local results

The authorized quiet-window experiment completed successfully in about
35.5 seconds: two separate B-A-A-B pairs, 840 rows per run and 6,720 raw rows
overall. The coordinator was notified immediately when measurements ended so
other agents could resume compilation. No repository source/default was changed.

Both changes remain research leads, not release recommendations. Receipt
specialization removes real machine-code bookkeeping and has favorable selected
ordinary-query cells. Cache-only does not show a consistent ordinary-query win.
Large ranges and gains in unchanged/control paths limit causal attribution.

## Binding and safety checks

Pinned main is `49609ddb118dcbf307b43a9433c5b88abe2f2fb7`, tree
`5487a966cda34aab22e9925bc1933d630a9286f4`. This is corrected M2 scalar:
no M3 blocks, M5 ASCII byte tail, M4 outcome-only length rejection or forced
inline annotations. The previous held-source inline experiment is separate
and was not mixed into these controls.

The two candidates are independent: cache-only changes plan/literal files;
receipt-only changes checked/literal files. No combined candidate was measured.
They use the same direct-rustc command vectors, compiler, copied registry
archives and harness source. Older Cargo-built artifacts are not interchangeable
controls. Build manifest SHA256:
`008014499f129b0e28957d903385f599e0ed23334c073b3db14bbbcf2c925b8b`.

Each variant passed 8 existing public plan/scalar controls and 3 existing
literal/event-model unit tests. The latter reach private runtime workspace
limits, which public compile admission otherwise rejects first. The three
functional snapshots are byte-identical: 1,400 successful-compilation API
observation records plus 16 compile-refusal records per variant, with ordinary
results, successful usage and complete reported result/error/usage/receipt data.
Work/decode/result boundaries and adjacent limits, input, live and workspace
refusals are included. Snapshot SHA256:
`e3628d8331d8fd71303d50a313e6c1f8464202be3ed2a53f3a8b4b54de65f088`.
These include duplicate tiny inputs/limits; they are not a unique-input coverage
denominator or an independent general proof of VM accounting.

All actual meter charges and Usage updates remain in both candidates. Cache-only
retains every call's dynamic workspace comparison and its original failure
priority; no planning refusal replaces a runtime failure. Receipt-only leaves
reported routes enabled and merely omits metadata which ordinary/usage-only
callers cannot return. The strict ISA/full-header/shape gate is unchanged.
CONSTRAINTS.md details the ownership, budget and observation obligations.

## Selected timing cells

All values below are ns/query: median and sample min–max in brackets, with
14 samples per variant/cell. Compare a candidate with its own paired control.

| Pair / scalar cell | Paired control | Candidate |
| --- | ---: | ---: |
| Cache: 8-byte find hit | 78.55 [61.73–122.50] | 67.65 [56.45–209.41] |
| Cache: 1-byte find hit | 75.97 [55.50–112.89] | 82.28 [51.57–143.49] |
| Cache: 1024-byte is_match hit | 2058.81 [1846.25–2692.09] | 2350.16 [1824.11–3369.48] |
| Cache: 1024-byte first-miss find | 29.33 [24.33–63.79] | 34.46 [26.64–230.66] |
| Cache: 8-byte empty-input reported find | 22.17 [17.69–26.43] | 17.80 [14.77–28.73] |
| Receipt: 8-byte find hit | 98.05 [69.49–155.07] | 71.06 [60.46–100.15] |
| Receipt: 1024-byte find hit | 2592.59 [1906.57–4265.06] | 1868.57 [1547.16–2506.33] |
| Receipt: 1024-byte find_with_usage hit | 2502.00 [2117.20–3918.40] | 1757.19 [1554.57–2843.32] |
| Receipt: 1024-byte is_match hit | 2409.04 [1842.62–3613.77] | 1768.36 [1601.70–2303.05] |
| Receipt: 1024-byte reported find hit | 2113.47 [1845.80–3004.51] | 1673.69 [1485.24–2633.56] |
| Receipt: 1-byte empty-input find | 30.20 [24.73–135.28] | 39.78 [27.51–136.25] |

Cache-only plausibly removes a small fixed cost on some short paths, such as
reported empty-input calls. It does not consistently improve ordinary queries:
some hit/first-miss cells regress. Long-loop differences are much larger than
the removed once-per-call arithmetic alone would suggest, so their complete
magnitude cannot be assigned to caching.

Receipt-only has favorable long ordinary/usage-only hit cells, consistent with
removing a saturating counter update and associated register pressure per tested
scalar. However, its reporting-enabled long-hit control also improves materially.
That path still records all receipts. Thus the entire observed improvement is
not isolated evidence of counter-update cost. Tiny/empty misses are mixed and
include regressions. No threshold for landing or general speed claim follows.

## Code generation and controls

Cache-only preserves the outlined literal helper but removes its call to the
general workspace function (control call at 0x1e91dc). Its helper shrinks from
0x37c to 0x34c bytes. The general workspace function remains linked for
compile/reference uses. Cache-only adds a fixed Option<u64> field and changes
plan/owner layout; it is not zero-memory-cost.

Receipt-only has separate outlined false/true helpers (0x34c/0x382 bytes) and
separate scan instantiations. The false helper omits entered-backend and
completed-scalar report updates; the true helper retains them. No forced
inlining is present and both helpers still call workspace_bytes. Code
duplication/layout therefore remains a tradeoff. None of this is hardware
trace or SIMD evidence; main M2 has no block kernel.

Within the receipt pair, 1024-byte reference find-hit medians are
35651.98 → 35594.96 ns and unchanged regex find-hit medians are
2279.76 → 2303.48 ns. At 8 bytes, reference find-hit shifts
665.08 → 534.07 ns and regex 38.39 → 34.26 ns. These changes warn against
treating every candidate delta as the direct cost of the suppressed counter.

Even the same control binary changes across the two pair intervals: its
1024-byte scalar find-hit median is 2183.43 ns in the cache pair and
2592.59 ns in the receipt pair. The receipt pair's control run medians for that
cell are 2299.87/3438.02 ns, while the candidate is 1863.03/1928.15 ns. Do not
pool the two control intervals or normalize results by another engine's drift.
The per-run medians and full ranges are retained in each pair's cells.csv.

## Environment, retained evidence and next lead

Child processes were pinned to CPU0; the coordinator process could use CPUs0–4.
Root and Rosie explicitly paused heavy work for the measurement interval. Host
load averages fell roughly 2.14 → 1.71; they include prior activity and are not
proof of CPU0 isolation. Frequency control, hardware counters and cloud host
isolation were not established. Process snapshots and begin/end/load values are
in the run manifests. Raw scalar metadata is from separate detailed queries,
not a trace of timed ordinary calls; main has no observed ordinary API.

The directories paired-workspace-cache-20261228T094855Z and
paired-receipt-static-20261228T094913Z retain full rows, summary/cells with
separate run medians/ranges, exact patch, build/preflight/postflight bindings,
symbols/disassembly and focused check logs. Native binaries and full functional
snapshots stay in the parent probe directory and are hash-bound there.

The concrete next implementation lead is optional execution-report bookkeeping
under the existing output contract, with every budget/Usage path retained.
Its performance effect still needs a controlled implementation/qualification
decision, not a forced-inline default or suppression of mandatory counters.
Cache-only merits caution given its mixed ordinary-query data. Any future
repository change must be separately spec-first and independently reviewed.
No source was changed in the repository by this investigation, and no blanket
engine rank, fixed target, corpus/readability/paper result or release readiness
is claimed.
