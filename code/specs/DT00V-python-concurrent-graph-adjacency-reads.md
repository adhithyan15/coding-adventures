# DT00V: Python ConcurrentGraph adjacency reads

## Source and scope

This bounded P1 item starts on independently verified
`warehouse/python-concurrent-graph-current-main@4587ad18cfe703eb9eee7f9b4664c21d44fed3ec`,
after separate planning commit `feb90b7c996498c5b4442bd99a003f9e5962cced`.
Fresh main was `ee48691e18c34f8da1386fcf86b0e6460a726f5b` at selection.
Ordinary `src/graph/graph.py` blob
`1fb04c6d11d94ee5c89e350d77cd313b3c604a43` is identical in main and
this stack. Owner `src/graph/concurrent.py` is blob
`e6eb19e977f789f8bfca82d7945f158a38f086e1`; `BUILD`,
`BUILD_free_threaded` and `BUILD_windows` are respectively
`67ef060c70f5b872cc86e9f16c52895997fe8739`,
`b6c5909ca61ee2de1de29d1a7c815ac2d391f108` and
`c81a9e11b45ab3eba6e0c6538edd5ea6ede135b5`.
The ordinary Graph already has `neighbors`, `neighbors_weighted` and
`degree`; the opt-in owner lacks these three reads. Preserve the ordinary API
and all existing owner write, property and snapshot behavior.

## Contract

Add exactly three owner methods: `neighbors(node: str) -> frozenset[str]`,
`neighbors_weighted(node: str) -> dict[str, float]`, and
`degree(node: str) -> int`. Each calls `_check_node` before taking the
owner's lock, then delegates once to the matching ordinary Graph method
under that lock. Exact built-in `str` IDs are accepted; subclasses and other
objects fail with the existing owner `TypeError` before any graph lookup or
user callback under lock. A missing valid ID raises ordinary `KeyError(node)`.
The frozenset is immutable and the weighted dict is a detached copy that
cannot mutate the owner. An isolated node returns empty collections/zero.
Self-loop degree is one. Matrix zero-weight edges are present via the
ordinary Graph's presence sidecar and must appear in both neighbor reads.
No multi-call transaction or shared-object thread-safety promise is added;
each method is one atomic owner read.

## Verification and limits

- Test both representations, missing/error precedence and exact-str rejection
  (including callback-bearing str subclasses), empty and self-loop states,
  zero and nonzero weights, detached dict mutation, and read parity with an
  ordinary Graph built from the same finite actions. Maintain a separate
  weighted adjacency model that derives expected frozenset, dict and degree
  without calling graph neighbor APIs. Enumerate bounded three-node pair
  states with absent/zero/two values, run fixed seeded mutation/read histories
  and replayable fuzz seeds, and feed fabricated skipped-edge and post-write
  stale-weight outcomes through the same predicate used for positives.
- Use a ready-barrier real-thread schedule and a bounded mixed-call history
  checker with response-before-invocation constraints. Search legal serial
  orders over model transitions; require one matching order for actual
  neighbor/weighted/degree reads and reject an executed stale-read mutant.
  The same selected test must run in the opt-in free-threaded recipe if an
  actual CPython 3.13t GIL-disabled toolchain can be provisioned. Verify both
  `Py_GIL_DISABLED == 1` and `sys._is_gil_enabled() is False`; otherwise state
  the exact toolchain limitation. A non-editable wheel consumer checks the
  installed public API in both representations.
- Run ordinary `BUILD` (Ruff, format, strict mypy, tests and >=95% coverage),
  inspect `BUILD_windows` as a separate recipe, and run global compiled
  doc-shard/CI-S20/boundary/corpus and normal validated feature/combined Go
  plans. Apply CI-S19 exact-history/security and independent staged/remote
  review before warehouse upload. Finite SAT encoding of pair presence,
  selected weights and bounded read order is feasible; record whether a
  solver actually ran. Finite enumeration, replay and GIL-off schedules do
  not prove all histories, arbitrary scheduling, hardware cache effects or
  safety of mutable objects outside the owner's exact-scalar domain. This
  branch remains stacked and warehouse-only until predecessors merge and
  release restack; no second PR queue request is made.
