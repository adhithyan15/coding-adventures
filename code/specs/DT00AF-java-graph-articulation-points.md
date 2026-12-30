# DT00AF: Java Graph articulation points

## Source and priority

This P1 completeness item starts at `main@cd25f1c959038d253d99e8a5962073ce7cfae4cd`
on `warehouse/java-graph-articulation-main`. The ordinary
`Graph.java@82f78fdb` exposes undirected adjacency through `nodes()`
and `neighbors(node)`; `Traversals.java@24149dd8` has no cut-vertex
query. `BUILD@c32a78e7` and `BUILD_windows@4860fde6` run the
JDK21 Gradle package tests. The tracked monolithic graph changelog is
`CHANGELOG.md@3b2c2beb`, SHA-256
`6ea48da8b7234592d1164013a2539d982bdabe6fdcbf2869a47259002ff87d22`.
No Java articulation warehouse ref exists at this base.

## Public contract

Add isolated `ArticulationPoints.java` with
`public static Set<String> articulationPoints(Graph graph)`. Keep
`Graph.java`, `TraversalGraph.java` and `Traversals.java` unchanged:
the concrete Graph's undirected edge contract is required, whereas an
arbitrary TraversalGraph may be asymmetric. Reject a null Graph with
`NullPointerException`. The Graph's safe public read API uses nonnull
String labels because `nodes()` and `neighbors()` return
`List.copyOf`; empty and non-ASCII strings are valid. Return an
unmodifiable, independent, unordered set of vertices whose removal
increases the number of connected components. Empty graphs, isolates,
one-edge components and self-loops alone have no cut vertices. Edge
weights, including zero, do not change connectivity. Disconnected
components are all considered. The query does not mutate the graph or
promise result iteration order.

Implement iterative undirected Tarjan low-link DFS. A frame owns its
node, parent, detached neighbors, next-neighbor index and DFS child
count. Discovery/low maps use node keys, and the stack visits all
roots. Skip the unique parent edge; update low-link on other visited
neighbors. A nonroot parent is a cut vertex when a child's low-link is
at least the parent's discovery index; a root is a cut vertex only
with at least two DFS children. Call `Graph.nodes()` once for roots
and `Graph.neighbors(node)` once per visited node, after marking it.
The graph is simple and undirected, so O(V+E) time and O(V+E)
auxiliary neighbor/frame storage are expected. Do not derive node
identity or the independent oracle from `Graph.edges()` or its
historical edge-key serialization.

## Ancestry and independent acceptance

Commit this spec before source. Separately migrate the monolithic
Java graph changelog to ranked `CHANGELOG.d` shards, proving its
ignored rendered view equals tracked parent bytes, with scoped/global
compiled shard and CI-S20 checks. Add a new ranked feature shard after
the migration; preserve current-main shared metadata.

Use direct unit tests for root and nonroot rules, disconnected and
isolated nodes, empty/non-ASCII labels, zero-weight edges, self-loop,
deletion and re-addition, and graph nonmutation. A test-owned unordered
edge model independently counts components before/after each candidate
vertex deletion; enumerate all 1,024 simple-edge masks on five nodes
for both registration orders. Replay deterministic seeded node/edge
mutation histories and a separate bounded byte corpus with selectable
seed and step diagnostics. Feed fabricated skipped/stale results to
the same acceptance predicate as real results. Run a 12,000-node path
without recursive stack use and execute a focused low-link/root-rule
mutant that the independent model rejects. Build a JDK21 JAR and run
a copied-JAR consumer from outside the source checkout.

Run official JDK21 `BUILD` / Gradle test/check, compiled
scoped/global doc-shard, CI-S20, source boundary and both corpus gates,
plus normal validated feature-only and fresh-main combined plans.
The exact stack inherits the engram-docs human-corpus comment-only
failure; a disposable merge with the independently reviewed P0 fix
may show integration behavior but is not an exact-stack pass or merge.
`BUILD_windows` is recipe evidence unless native Windows runs. A
finite reachability/vertex-deletion SAT encoding is feasible, but no
solver proof or certificate is claimed from finite and replay tests.
Require independent exact staged-tree and exact-SHA CI-S19/security
review, warehouse remote verification and durable backlog SHA pin.
Hold PR, hosted CI, merge and a second queue request while the P0
corpus release request remains pending.
