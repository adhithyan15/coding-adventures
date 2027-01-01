# Provisional memo bookkeeping profile

Greedy candidates often extend a match one character at a time. The previous
memo builds pending hash/queue entries and discards them when that candidate
extends. The staged implementation buffers up to sixteen visits, clears the
buffer on extension, and only builds mark tables for an overflow or commit.
Its lazy buffer is charged against the same memo workspace budget, including
retained capacity. Only committed dead states can prune a search.

## Focused repeated diagnostic

The six indices below refer to the exact seeded PyPI candidate order used in
the closure-dispatch diagnostic. No raw corpus patterns are stored here.
Each run measures public VM `find_all`, the adapter and the prefiltered
PikeVM separately on a 1 MiB hit text. It uses seventeen samples with a 20 ms
floor, on one fixed CPU, in baseline/candidate/candidate/baseline order.
The following ranges cover the two medians from each binary, rather than
confidence bounds. Lower ratios mean less time than the PikeVM baseline.

| Corpus index | Before, core/PikeVM | Staged, core/PikeVM |
|---|---:|---:|
| 11108 | 5.019–5.024 | 1.180–1.493 |
| 42753 | 3.056–4.081 | 0.914–1.046 |
| 11898 | 2.963–3.399 | 1.696–1.817 |
| 5580 | 3.450–4.017 | 3.669–3.758 |
| 21464 | 2.584–2.621 | 2.215–2.492 |
| 50273 | 3.219–3.352 | 2.983–3.230 |

The first three are the clear memo-sensitive cases. The last three still
show substantial overhead; this change does not resolve every slow case.
See `memo-focused-20261227.json` for per-run times, usage and binary hashes.

## Broader diagnostic and limits

A separate baseline/candidate pair uses the unchanged H1 selection and
judging: 200 measured corpus patterns, 49 judged corpus rows, 18 judged
workload rows, 56 distinct judged patterns, zero disagreement failures.
Texts are 1 MiB. Sampling is shortened to five samples with a 2 ms floor,
so this is a diagnostic rather than publication-length evidence.

| SafeX/PikeVM median | Before | Staged |
|---|---:|---:|
| All judged rows | 1.397 | 1.372 |
| Pattern-cluster 95% interval | 1.312–1.570 | 1.195–1.494 |
| Corpus rows | 1.397 | 1.356 |
| Workload rows | 1.444 | 1.447 |
| Unjudged scan rows | 2.899 | 2.768 |
| Unjudged idle rows | 2.703 | 2.764 |

Some categories did not improve. The broad median is less sensitive than the
specific allocation-heavy cases; investigate patterns individually. Do not
compare medians between separately built diagnostic programs as if they were
one continuous controlled experiment. There is no fixed performance-ratio
stopping target.

## Correctness checks

The 5,642 ordinary accounting cases agree on results, captures, steps,
decodes, peak threads, fixed workspace and typed errors. Only auxiliary
`memo_bytes` telemetry differs intentionally. The staged buffer's retained
capacity stays charged. Targeted tests cover laziness, overflow, visit order,
mark-set equality and aggregate workspace admission. Generated memo checks
compare against disabled and deliberately broken controls.

The same corpus member and RE2 version as the closure-dispatch profile were
used. The adjacent JSON files preserve the measurement metadata; the benchmark
harness and profiling driver are separate from timing assertions in tests.
