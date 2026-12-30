# Plan 9 ordered namespace lookup (1995)

Plan 9 constructs per-process name spaces from mounted file hierarchies; an ordered union directory is one feature of that model. This small synthetic study compares reinstalling the active view on each switch with retaining one immutable mapping per view. It does not access a host filesystem or implement a kernel namespace.

The primary citation is *Plan 9 from Bell Labs*, Computing Systems 8(3), Summer 1995, pp. 221–254. Section 10, “Implementation of Name Spaces,” pp. 238–239 (PDF sheet 18), describes ordered union-directory lookup. The article builds on the earlier *The Use of Name Spaces in Plan 9*, presented at the 5th ACM SIGOPS European Workshop in 1992 and reprinted in *Operating Systems Review* 27(2), 1993, pp. 72–76, DOI 10.1145/155848.155861. The verified primary and alternate copies are recorded as citation metadata only. No source text, screenshots, or source bytes are included.

## Reproduction

From the repository root:

```sh
PYTHONPATH=code/packages/python/test-bootstrap/src python3 -B code/learning/papers/plan9_1995_namespace_experiment_tests.py
python3 -B code/learning/papers/plan9_1995_namespace_experiment.py --check
python3 -B code/learning/papers/plan9_1995_namespace_experiment_adj.py --check
adj-verify --snapshots code/specs/data/papers/experiments/plan9-1995/snapshots/sha256 code/specs/data/papers/experiments/plan9-1995/plan9-1995.query.adj
```

To regenerate the single report, snapshot, and Adj files:

```sh
python code/learning/papers/plan9_1995_namespace_experiment.py --write
python code/learning/papers/plan9_1995_namespace_experiment_adj.py --write
```

The report is [report.json](../../specs/data/papers/experiments/plan9-1995/report.json), with its exact digest snapshot under `snapshots/sha256/`. The generated dictionary, rulebook, and query are in that same experiment directory.

## Fixture and result

Two immutable synthetic directories contain `shared` plus one side-specific name. View A searches L then R; view B searches R then L. Every view is queried for `shared`, `left-only`, `right-only`, and `absent`. All 16 four-turn A/B schedules run under both policies, for 256 lookup results and 384 directory probes per policy. The independent test oracle specifies each answer and probe sequence literally.

The serial policy installs a mapping on its first turn and on each view change: 40 installs over the schedule matrix. The retained policy installs each view at most once per schedule: 30 installs. For ABAB, that is 4 versus 2 installs, a saving of 2. For AABB, both use 2 installs, so the saving is 0; retained mappings still reach a peak of 2 while serial uses one active mapping. Mixed schedules use one extra retained mapping at peak. These are logical install counts, not memory or latency measurements.

The Adj trace replays the ABAB result and separately tests the deliberately overbroad claim that retaining mappings always reduces installation count. Its AABB tie is a concrete counterexample. Replay validity and the truth of the claim are separate results. The tests also inject a stale first-B mapping, reversed B precedence, and a first-miss stop; the latter is distinguished from the genuine absent-name probe sequence.

## Limits

This is a bounded deterministic comparison of synthetic immutable lookup tables. It does not establish real filesystem semantics, kernel behavior, security isolation, or performance. Linux mount namespaces are noted only as a modern conceptual comparison, not as evidence for the model.
