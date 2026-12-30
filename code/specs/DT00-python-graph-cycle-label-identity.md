# DT00 Python Graph cycle detection: label-safe parent identity

## Source and priority

P1 correctness fix for the existing `graph.has_cycle` query. Source pin:
`main@8de2f78a9f8f261d54f2df549ebdfe5b04a5956f`, Python graph
`algorithms.py@157614438d21`, `graph.py@1fb04c6d11d9`. The public Graph API
accepts hashable labels. Its two representations use Python dictionary/set
membership for node identity. `has_cycle` currently uses `None` as a root's
parent marker and `neighbour != par` to identify back edges. A `None`-label
self-loop can be mistaken for a parent edge; the same NaN object used as a
parent compares unequal to itself, making an acyclic path appear cyclic.

The source change is limited to the existing algorithm and its tests. The
Graph storage API, exports, BUILD files, and edge weight semantics stay fixed.
Track release/verification status in [issue #24351](https://github.com/adhithyan15/coding-adventures/issues/24351)
and a bounded receipt, following the repository's issue-based backlog rule.

## Contract

For each connected component, iterative depth-first search returns `true` if
the undirected graph contains a self-loop or another cycle and `false`
otherwise. Isolates and paths have no cycle. Edge weights, including zero,
do not affect the result. The query does not mutate the graph.

Track whether a frame has a parent independently of its label. Suppress the
return edge only when that parent exists and the neighbor denotes the same
Graph node: identity first, then equality as used by Python's hash-based
containers. Never use a user label as an absence sentinel. Preserve the
existing iterative traversal and public signature. Do not canonicalize
labels by `repr`, string conversion, or numeric coercion. Distinct NaN
objects remain distinct hashable graph nodes when Python's containers do.

The Graph's hash/equality rules define the scope. Mutable-hash labels,
non-reflexive custom equality with unstable hashes, and concurrent mutation
are outside this query's guarantee. Runtime is O(V + E) in hash-table
operations for adjacency lists, plus the existing neighbor enumeration cost
of the chosen representation; memory is O(V + E) worst case for the visited
set and pending frames. No recursion depth depends on the graph size.

## Verification and negative controls

- Exercise empty, isolates, paths, triangles, self-loops, zero-weight edges,
  insertion and removal, `None` at root/parent, one reused NaN object, and
  distinct NaN objects in both adjacency representations.
- Use an independent index-based undirected edge model and union-find oracle
  for bounded finite graphs. Do not derive the expected answer from
  `Graph.edges()`, from the other representation, or from `has_cycle` itself.
  Map labels to model indices explicitly so the oracle never relies on
  non-reflexive NaN equality.
- Run finite small-graph enumeration, seeded replayable byte histories, and
  stateful mutation checks. Fabricated stale-after-edge-addition and extra
  cycle answers must fail the same model acceptance predicate as good runs.
  Run the old source as an executed negative control on the two label bugs.
- Check a 12,000-node path and the same path closed by one edge for depth
  safety. Build a wheel, install it outside the editable source tree, and
  call the public query from a consumer.
- Run official Python graph BUILD, Ruff, scoped MyPy with baseline comparison,
  coverage, compiled scoped/global changelog checks, CI-S20, boundary and
  corpus checks, and normal validated full-tree plans on the exact source.
  Record inherited failures and disposable prerequisite integrations as such.
- SAT is optional for a bounded finite encoding only. A passed finite oracle
  or SAT run is evidence for its enumerated domain, not a proof for all
  hashable Python labels or arbitrary graph size.

## Release boundaries

Migrate the existing Python graph monolithic changelog byte-exactly as a
separate reviewed commit before adding a ranked feature shard. Audit the
chosen rank against current main, queued PRs, and Python graph warehouse
branches before push. Review source/test blobs and queue overlap with the
queued Python articulation branch and corpus prerequisite. Publish only after
exact-tree gates, independent review, CI-S19 security/preflight, and remote
tree/blob verification. Use the #23732 queue protocol; the writer does not
open a PR directly.
