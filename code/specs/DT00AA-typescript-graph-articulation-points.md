# DT00AA — TypeScript Graph articulation points

## Source and dependency

This item starts from `main@550e1005e859183978cffd09cc466b5357feb2a3`.
The ordinary graph uses `graph.ts` blob `810da2241267990c54090704c56e2d962e67faf8`;
`algorithms.ts` blob `fb5c62b2f6ad8dd331fa10d92e0a4addcd13242a`
has no articulation-point query, and `index.ts` blob
`4f1389a62de92394f2397c25d338b6eafee0d9dc` has no export. The existing
`graph.test.ts` blob is `13ea1b96aa18b183bdcf88e158ceb85207d57167`.
`BUILD` / `BUILD_windows` blobs are `8e27c963b6a458da5468b0567d3c2a5b30d6287c` /
`3a700e9d6cd7ecfe771bf21382890125ab529d3f`. The tracked monolithic
`CHANGELOG.md` blob is `f915ee1b48c3ad592aae2d0565a21abef37c3d4e`.
Migrate that monolith to ranked `CHANGELOG.d` byte-for-byte in a separate
reviewed commit before adding a feature shard.

## Contract

Add opt-in `articulationPoints<T>(graph: Graph<T>): ReadonlySet<T>` and export it
from `index.ts`; preserve all existing Graph and algorithm APIs. Return exactly
those vertices whose removal increases the number of connected components of
this undirected graph. Empty graphs, isolated vertices, and one-edge graphs
have no articulation points. A self-loop never creates one. Edge weights,
including valid zero weights, do not change connectivity. Both adjacency-list
and adjacency-matrix representations must agree on membership. No result
iteration-order promise is made.

Labels are arbitrary values accepted by Graph's Map/Set node store. Use
Map/Set identity and SameValueZero equality throughout: distinct objects with
identical string/JSON representations stay distinct; `NaN` and `-0` follow
Graph's existing key semantics. A valid `null` or `undefined` label cannot be
used as a parent sentinel. Return an independent result set rather than a
Graph-owned node store.

Implement iterative undirected Tarjan low-link DFS with explicit frames that
hold a node's neighbor list and next-neighbor index. Visit each connected
component. Track discovery index, low-link value, parent by key presence, and
root child count. A nonroot vertex is an articulation point when a DFS child's
low-link is at least its discovery index; a root is one only with two or more
DFS children. Skip only the parent edge, not other visited neighbors. Bound
stack use independently of graph depth; target O(V+E) time for adjacency-list
storage and O(V²) time for matrix row scans, with O(V+E) auxiliary memory
from materialized neighbor lists. Do not serialize keys or
use `Graph.edges()` as an identity oracle.

## Verification and release boundary

Use direct unit tests for root/nonroot, disconnected/isolate, zero weight,
self-loop, deletion/re-add, equal-display distinct object labels, and valid
null/undefined labels in both representations. Test-owned adjacency/edge
models derive the vertex-deletion component count independently of low-link.
Enumerate all 1,024 simple-edge masks on five labels per representation,
plus bounded seeded replay histories and a replayable byte/seed fuzz entry.
Feed fabricated skipped/stale results to the same acceptance predicate and
execute a focused low-link/root-child mutant negative. Exercise a 12,000-node
list chain without recursion; keep matrix finite to avoid quadratic memory.

Run Node 22 and 24 package `BUILD` recipes, targeted TypeScript/coverage gates,
and an isolated installed-package NodeNext consumer checking membership and
object identity. `BUILD_windows` edits establish only recipe coverage unless
native Windows executes. Run scoped/global compiled doc-shard, CI-S20,
boundary and both corpus checks, and normal validated feature-only and
combined-main plans on a complete exact tree. Distinguish affected-package
planning from executed builds. The current main's human-language corpus guard
inherits an engram-docs comment-only false positive; if the separate reviewed
P0 fix is tested in an integration simulation, report its parent/tree and do
not call it an exact-stack pass or merge. SAT/SMT could encode finite graph
reachability and vertex removal, but no solver proof is claimed by finite
enumeration. Require independent exact-tree and CI-S19 history/security
review before warehouse upload. PR, hosted CI, merge and a second queue
request wait on the queued corpus fix.
