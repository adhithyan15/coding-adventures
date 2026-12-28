# Python graph matrix parity current-main verification

Status: **READY LOCAL; independent review pending**. Candidate branch:
`codex/python-matrix-restack-1935`, based on
`origin/main@1935b06454f8ffd4367e47835e43b17a91b9d1e4`. The candidate patch
was originally based on `d3779904d4b1877921577aafa5b6ae5df5fee814`. Live main
advanced by 11 commits and 171 changed paths; only
`code/specs/data-structures-backlog.md` overlaps this patch. The restack keeps
main's merged TypeScript backlog entries and adds a Python-specific entry for
this work. The four Python graph/DT00 paths remain unchanged from the PR head.

## Change and historical provenance

The current-main graph implementation now keeps an explicit boolean presence
matrix beside numeric weights. Matrix `has_edge`, `edge_weight`, `edges`,
`neighbors`, and `neighbors_weighted` use presence, so weight zero is valid.
Adding/removing nodes updates both matrices. Matrix edge enumeration visits the diagonal once and canonicalizes endpoints by `repr`, with
node insertion order as a tie-break when distinct nodes have equal representations.
List enumeration uses the same tie-break and emits each unordered edge once;
property identity uses an orientation-independent endpoint set.
Adjacency-list self-loop removal now deletes its one stored entry only once.
The test suite includes a complete independent three-node state enumeration and
a replayable action history. The README, changelog, DT00 spec, and backlog record the behavior and its
status.

The prior exact-source chain was based on stale main
`ced4ff517b0dbfb351bb672bf49b5e6634f23c1a`: `b61e35aa18` (self-loop spec),
`b6775333e4` (matrix loop enumeration), `093d822ce5` (canonical endpoints),
`8b154298dd` (zero-weight spec), `244b8edc72` (spec clarification),
`c18a61a1c8` (presence matrix), and `7ff881f086` (validation evidence docs).
These commits were not cherry-picked unchanged: their patch does not apply to
current-main test, changelog, and spec contexts. The full raw delta from that
historical base to `7ff881f086` was retained at
`/dev/shm/python-matrix-original.patch` (29,849 bytes,
SHA-256 `3215bc426a8cd028748ad9eb5f7111ecd36d2e26eb3b7c13954503654fe196a5`).

## Local validation

- Python 3.13.17: `PYTHONPATH="src:../test-bootstrap/src" python3.13 tests/test_graph.py` — TAP plan 149; all passed. The live test harness differs from the historical `BUILD` run (151/155 tests); no old count is attributed to this base.
- Python package `bash BUILD` — 149 tests passed.
- Ruff: `ruff check src tests` — passed.
- `git diff --check` — passed.
- Exhaustive model: all `3^6 = 729` assignments for the six unordered node pairs (three loops included), with states absent, weight zero, and weight two. Both representations are checked against expected edge enumeration, presence, weight lookup, and weighted neighbors.
- Replay corpus: `DS-GRAPH-PY-ZERO-WEIGHT-ACTIONS.bin`, 8,192 bytes / 2,048 four-byte actions, SHA-256 `bd29609d26cd34d859c056b05f9a67d990088f6d90538e4204c7fc3b247af727`. The test replays add/update/remove/invalid-remove operations against an independent canonical edge-map oracle for both representations. The list self-loop double-delete was exposed by this replay and fixed. A custom
node collision test also checks equal-`repr` endpoints, reverse-order property
access/update/removal, and single edge enumeration.
- Wheel: `coding_adventures_graph-0.1.0-py3-none-any.whl`, built with Python 3.13.17 and Hatchling 1.33.0; wheel SHA-256 `591dc63e6fa7fefca2ff93d7d44cb674f798543d0bd7953e07abb14436304552`.
- Installed wheel consumer: installed into a separate target directory and exercised zero-weight ordinary edges and self-loops for both representations, including equal-`repr` endpoint identity, reverse-order property lookup, and loop
removal; passed.
- SAT feasibility: no SAT solver was available. A SAT model for six three-state edges would be small, but exhaustive enumeration already checks all 729 states, so SAT adds no coverage to this bounded question. No solver run is claimed.

These are local bounded checks only. No hosted CI, push, PR, merge, or publication is claimed. Independent exact-HEAD review is pending.
