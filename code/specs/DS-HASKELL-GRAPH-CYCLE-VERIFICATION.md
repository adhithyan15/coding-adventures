# Haskell Graph undirected cycle query and verification

Issue: #24517. Base: `main@c1929fc4d83ce06c3659d2fad00028ac75413497`.
Parent: `warehouse/haskell-graph-zero-weight-main-24510-58ad454f@867f6443123e584aa5f39c801360589c35d578dc`.
Parent Graph.hs blob: `9510fc7c4bc544e9cf39a5ed107e87c2d9cdf91b`;
GraphSpec.hs blob: `041a0d01501d5ce0ffad72cc5d2fd7ea8fc6221a`.
The reviewed bipartite branch `warehouse/haskell-graph-bipartite-parent-867f-24513@00a714e1693c2c558ccee221dca858ef037c9555`
is a sibling and is not carried by this branch.

## Contract

Export one pure `hasCycle :: Graph -> Bool` query for the one existing opaque
undirected adjacency-map representation. A cycle is a closed walk containing
at least one edge and no repeated vertices except the start/end; a self-loop
is a cycle. Trees, paths, isolates and the empty graph return `False`. A
triangle, an even cycle, a loop or a cyclic disconnected component returns
`True`. Zero- and negative-weight edges count as edges. Vertex identity is
the exact `String`, including empty, Unicode and case-distinct labels.
Graph, node and edge property bags do not influence the answer, and the query
does not mutate or expose adjacency. There is no new size parameter or index
to reject; existing missing-node `Either` behavior stays intact.

Visit every component with an explicit queue carrying each node's parent and
an explicit visited set. When visiting a neighbor, skip only the reverse
edge to that node's parent. An already visited other neighbor proves a cycle;
mark newly queued vertices immediately, so each is queued once. A self-loop
therefore detects a cycle, including at zero weight. Inspect O(V+E)
adjacency entries with O(log V) map/set operations and O(V) queue/visited
entries. Use strict state/tail iteration for a deep path, and stop on the
first detected cycle.

## Verification plan

Add a direct regression first and retain the expected missing-export failure
against the parent source. Test empty, isolated, disconnected, tree/path,
triangle, square, loops, zero/negative weights, exact labels, immutable
properties, and removal/re-addition. Own a canonical edge set in the test;
compare the public query with an independent union-find cycle oracle across
every loop-inclusive presence mask on zero through four named vertices
(1,099 graphs). Replay fixed seeded mutations with adds, overwrites, removals
and loops, asserting after every step; reject a fabricated wrong result with
the same comparator. Exercise a 12,000-edge path for traversal stack depth.
If a SAT solver is available, use a finite induced-subset edge-count cycle
characterization as a cross-check of the test oracle, not a proof of Graph.hs.

Run package `BUILD`, `BUILD_windows` Cabal command on Linux, outside-source
Cabal consumer and measured HPC coverage with SHA-verified task-local
GHC/Cabal. Linux execution of `BUILD_windows` is not native Windows evidence.
Run full doc-shard, CI-S20, source-input boundary, corpus and normal Go plan
gates, and inspect optional selected jobs. Require independent exact-source
and security review before CI-S19 warehouse push. The sibling can be
warehoused now but cannot be queued until zero-weight parent merges and this
branch is restacked on the parent's squash. Preserve sibling independence.

## Executed evidence

Pending implementation and exact-source gates.
