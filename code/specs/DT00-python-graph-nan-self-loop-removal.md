# Python Graph NaN self-loop removal

Issue: [#24352](https://github.com/adhithyan15/coding-adventures/issues/24352).
Source pin: `main@a9625f6f09e6bf73f5b7962adbda078a85f8a2dd`,
`code/packages/python/graph/src/graph/graph.py@1fb04c6d11d94ee5c89e350d77cd313b3c604a43`.

## Contract

`Graph.remove_edge(u, v)` removes one undirected edge in either representation.
A self-loop stored under a single node key is deleted once, even when the key
is a reused NaN object for which `u != v` is true. The edge property bag is
removed after a successful deletion. Nodes and unrelated edges/properties
stay unchanged. A missing edge raises `KeyError` before changing the graph.
The public API and BUILD files stay unchanged. The contract covers stable,
hashable Python labels under the graph's existing dictionary key semantics;
it does not promise behavior for keys whose hash or equality changes during
an operation.

The adjacency-list implementation must identify whether the two endpoint
lookups address the same stored adjacency bucket, rather than interpreting
`u != v` as proof of distinct nodes. The matrix representation remains a
behavioral cross-check, not the independent oracle. The successful self-loop
case must work with `None`, a reused NaN object, and ordinary equal keys;
distinct NaN objects remain distinct nodes.

## Verification

- Test both representations and both endpoint orders. Check edge absence,
  property cleanup, node persistence, and unrelated data after removal;
  check missing-edge failure leaves the full observable graph unchanged.
- Build a separate ordered-index edge/property model. Enumerate small finite
  undirected edge sets with at most one edge per unordered pair, including self-loops,
  `None`, reused and distinct NaN objects, and labels with equal `repr`.
- Run replayable seeded operation histories and byte-seed fuzz. Feed fabricated
  stale and extra edges through the same model acceptance predicate as real
  results. Keep any excluded inputs explicit rather than claiming unrestricted
  fuzz coverage.
- Run the pre-fix source as a negative control: its same-object NaN self-loop
  removal must fail. Verify the fixed wheel from an isolated installed consumer
  and the package's official BUILD, Ruff, MyPy and coverage gates.
- Use a separate byte-exact changelog migration before the feature shard. Pick
  a free rank after checking current main, relevant warehouse refs and open
  PRs. Verify normal full-tree feature and combined plans, global doc-shard,
  CI-S20, boundary and corpus gates; distinguish inherited corpus failures
  from a disposable reviewed corpus-fix integration.
- A finite index model is feasible for bounded enumeration. No finite or SAT
  check proves correctness for all Python labels or all graph sizes.

## Release

This is a main-rooted item. Before warehouse upload and queue handoff, prove
exact-tree merges with the queued Python cycle, articulation and corpus heads;
preserve their migration metadata. Publish a reviewed branch through CI-S19
and request coordinator release through #23732. Name actual `after:` branches
for sequencing; no PR or hosted CI result is claimed by this specification.
