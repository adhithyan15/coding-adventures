# Profiling evidence: captures, scans and compiler layout

The purpose is to remove specific inefficiencies relative to existing engines,
without a fixed ratio stopping target. These are short local diagnostics,
not publication-length results or evidence that every workload improved.
No raw corpus patterns are retained here.

## Capture bookkeeping and output contracts

One immutable binary runs keep/discard/discard/keep on the same six disclosed
PyPI indices, using seventeen samples / 20 ms floor, 1 MiB texts and one pinned
CPU. Each run checks exact span agreement against PikeVM before timing. The
table averages the two per-run VM medians; it is not a confidence interval.

| Corpus index | Groups | Matches | Keep core ms | Discard core ms |
|---|---:|---:|---:|---:|
| 11108 | 0 | 110295 | 94.6 | 95.0 |
| 42753 | 0 | 74919 | 54.9 | 59.1 |
| 11898 | 2 | 184553 | 142.3 | 70.2 |
| 5580 | 2 | 0 | 191.9 | 128.6 |
| 50273 | 0 | 21920 | 123.9 | 111.3 |
| 21464 | 1 | 0 | 133.2 | 63.0 |

Two cases take roughly twice as long while retaining captures. In particular,
index 21464 produces no matches in either mode, so the difference includes
capture bookkeeping on failing paths, not just returned-result allocation.
Discard mode also removes capture-save instructions: these timings alone do
not isolate allocation from instruction dispatch. Allocation profiling is a
separate check. Zero-group controls expose run-to-run variation; small changes
should not be treated as established gains.

`CaptureMode::Discard` is an existing, explicit request for less output. It is
not an optimization of the capture-preserving API and is excluded from that
API's headline comparisons. The historical PikeVM `find_all` baseline collects
spans; SafeX's default regex API retains groups. Any fair full-capture comparison
must ask both engines for groups. The adapter still returns numbered `None`
placeholders in discard mode, so its conversion can cost more than the core.
See `capture-focused.json` for raw core, adapter and PikeVM times and usage.

## Scan and fast-execution gaps across engines

The existing memo-candidate H1 diagnostic also times ten fixed workloads
against the meta engine, lazy DFA, RE2 and prefiltered PikeVM. The following
illustrative rows use the same five-sample / 2 ms-floor measurement; times are
milliseconds. `all-engine-workloads.json` retains all operations, not just these
large gaps.

| Workload / operation | SafeX | Meta | PikeVM | Lazy DFA | RE2 |
|---|---:|---:|---:|---:|---:|
| literal / is_match_dense | 44.5317 | 0.3943 | 0.3841 | 2.3396 | 1.2278 |
| email-like / is_match | 55.9673 | 0.0126 | 34.7638 | 1.9674 | 1.8441 |
| ipv4 / find_dense | 224.9114 | 2.2164 | 144.4905 | 1.8916 | 1.6442 |
| quoted / find_dense | 77.3378 | 2.0429 | 56.4955 | 2.0227 | 1.7283 |

These expose architectural gaps that a VM-only headline can conceal. A literal
near-miss can be rejected by a whole-prefix scan. An email-like miss lacking
required punctuation can be rejected before starting the VM. Dense numeric
near-misses also favor DFA execution over the general Pike-style simulation.
These synthetic inputs do not establish corresponding ratios for arbitrary
real inputs, but identify mechanisms worth investigating.

The current SafeX start skip deliberately recognizes only a first-character
set. `skip.rs` explains why: rejected first characters have a constant virtual
VM charge, while whole-prefix near-misses have variable partial-match costs.
A richer scan needs an explicit budget-preserving design; silently omitting
work from accounting is not an acceptable acceleration.

## Single-atom look experiments

The separate VM warehouse preserves `look-direct-20261227.json` and
`look-outlined-20261227.json`. Direct one-character windows improve two slow
boundary cases, but compiler-layout variants regress other controls. Those
experiments are not released as a net improvement. Their matching and charge
comparisons pass; full qualification remains incomplete after a contended
wall-time failure and an isolated passing rerun.

Source blobs, driver snapshots, corpus identity and binary hashes are in
`provenance.json` and the individual result files. Capture, layout and scan
findings are separate experiments; do not combine their ratios into one claimed
end-to-end speedup.

The exact integration base is available on the published
[`lab/safex-h1-c9c22a2e-0d02-4ed8-82fa-2a1352655179` reference](https://github.com/adhithyan15/coding-adventures/tree/76775988b95b8cd11471e44350bf84e7673538c7).
This frozen reference makes the recorded base fetchable. Apply the separately
identified production blobs and driver snapshot when reproducing an individual
experiment; the reference alone does not include those overlays and must not
be released as a component PR.
