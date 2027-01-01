# Haskell Graph bipartite query and verification

Issue: #24513. Base: `main@c1929fc4d83ce06c3659d2fad00028ac75413497`.
Parent: `warehouse/haskell-graph-zero-weight-main-24510-58ad454f@867f6443123e584aa5f39c801360589c35d578dc`.
The parent Graph.hs blob is `9510fc7c4bc544e9cf39a5ed107e87c2d9cdf91b`;
its GraphSpec.hs blob is `041a0d01501d5ce0ffad72cc5d2fd7ea8fc6221a`.

## Contract

Export one pure query, `isBipartite :: Graph -> Bool`, for the existing one
undirected adjacency-map representation. A graph is bipartite exactly when a
two-color assignment exists for every vertex and each edge joins unlike
colors. The empty graph, isolated vertices, trees, and even cycles return
`True`; an odd cycle or any self-loop returns `False`, including in a
disconnected component. A zero- or negative-weight edge still counts as an
edge, and edge/node/graph property bags have no bearing on the answer.
String labels are exact identities, including empty strings, Unicode and
case distinctions. The query neither changes the graph nor exposes the
private adjacency map. There is no new index or size parameter to reject;
the existing graph APIs retain their missing-node `Either` behavior.

Traverse each uncolored connected component with a queue and an explicit
color map. A neighbor of the current vertex receives the opposite color;
an already colored neighbor with the same color disproves bipartiteness.
Each vertex is queued once, and each adjacency entry is inspected once.
The queue and color map use O(V) auxiliary entries; adjacency scans perform
O(V+E) visits with O(log V) map operations. Use strict state/tail iteration
to avoid traversal stack growth proportional to a deep path. Stop as soon
as a conflicting edge is found.

## Verification plan

First add a direct regression against the parent source and retain its
expected missing-export failure. Add direct cases for empty, isolated,
disconnected, even and odd cycles, loops, zero/negative weights, exact labels,
property immutability, removal and re-addition. Build a test-owned canonical
edge-set oracle independent of production traversal and enumerate every
loop-inclusive presence mask on zero through four named vertices (1,099
graphs), checking an exhaustive two-color assignment search. Replay fixed
seed mutation histories with adds/overwrites/removes/loops and a fabricated
wrong result rejected by the same comparator. Record exact seeds and steps;
test a deep path that would expose recursive stack growth. If a SAT solver is
available, cross-check the finite oracle only, with an explicit proof limit.

Run the package's `BUILD` and `BUILD_windows` Cabal command sequences with a
SHA-verified task-local GHC/Cabal, plus an outside-source Cabal consumer and
measured library coverage. Running `BUILD_windows` on Linux does not prove
native Windows behavior. Add one ranked feature changelog shard and a README
example. Gate the release tree with doc-shard, CI-S20, source-input boundary,
corpus and the normal Go planner; inspect selected optional gates before
publication. Require independent exact-source and security review before
CI-S19 warehouse push. The child may be warehoused now but must not be
queued until the parent PR merges and the child is restacked on its squash.

## Executed evidence

Pending implementation and exact-source gates.
