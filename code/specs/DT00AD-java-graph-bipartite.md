# DT00AD: Java Graph bipartite query

## Source and priority

This P1 completeness item starts from `main@104df525845869d26a9fb5854dafe4d95692ba35` on `warehouse/java-graph-bipartite-main`. Its source pins are `Graph.java@82f78fdb`, `TraversalGraph.java@0ab74bca`, `Traversals.java@24149dd8`, `BUILD@c32a78e7`, and monolithic `CHANGELOG.md@3b2c2beb` (SHA-256 `6ea48da8b7234592d1164013a2539d982bdabe6fdcbf2869a47259002ff87d22`). No Java bipartite API or warehouse branch exists at this base. The queued Java edge-identity item remains separate.

## Public contract

Add an isolated `com.codingadventures.graph.Bipartite` utility with `public static boolean isBipartite(Graph graph)`. A non-null concrete `Graph` is the input; do not accept the generic `TraversalGraph` interface, which permits asymmetric custom neighbor relations. Do not change `Graph.java` or `Traversals.java`. Return `true` exactly when every connected component of the undirected graph admits a two-color assignment in which every edge joins different colors. An empty graph, isolated nodes, disconnected bipartite components, a zero-weight edge, and an even cycle are accepted. Any self-loop or odd cycle rejects the graph. The query does not mutate the graph or promise node order. Call `Graph.nodes()` once for roots and `Graph.neighbors(node)` once per visited node, using an iterative queue/color map. String labels include empty and non-ASCII strings; no null-label promise is made because `Graph.nodes()` and `Graph.neighbors()` return `List.copyOf`, which rejects null elements. Concurrent owner mutation is outside this ordinary Graph contract. With adjacency maps, traversal takes O(V+E) time and O(V) auxiliary space, excluding graph-owned list copies.

## Delivery ancestry

Commit this spec before code. Migrate the monolithic Java graph changelog into strict `CHANGELOG.d` shards in its own commit using the repository doc-shard tool. Prove the ignored rendered view reconstructs the tracked parent bytes exactly and run compiled scoped/global shard and CI-S20 checks before the feature. Add a new ranked feature shard only after migration. Keep shared doc-shard plans, ignore/attributes, and stale baseline edits narrow. Do not transplant queued edge-identity source or overwrite incoming main metadata.

## Independent acceptance

Use a test-owned undirected String-node/edge model with a brute-force two-color assignment oracle, independent of the production queue and Graph neighbor reads. Enumerate a finite small-node edge mask domain with both node registration orders and weights including zero, and compare the query to the oracle. Replay seeded node/edge mutations and a separate bounded byte-seed corpus with a selectable seed and step diagnostics. Feed fabricated skipped, stale-after-write, and extra-cycle outputs to the same acceptance predicate as the real result. Include direct empty, isolate, disconnected, self-loop, zero-weight, odd/even, deletion and re-add, empty-string and non-ASCII cases. Exercise a 12,000-node chain without recursion and execute a controlled source mutant that the independent oracle rejects.

Run the package's JDK 21 Gradle `BUILD`/`check` and JAR task, then an isolated copied-JAR consumer that imports the compiled utility without loading the source checkout. Run compiled scoped/global doc-shard checks, CI-S20, source-boundary and build-tool corpus gates, and the human-language corpus guard. Record the inherited engram-docs comment-only failure on the exact stack; a merge simulation with the independently reviewed P0 corpus fix is integration evidence only. Run normal validated feature-only and fresh-main combined plans and disclose optional-port selector effects. `BUILD_windows` is a recipe check unless native Windows executes. A finite two-color SAT encoding is feasible, but without an actual solver/certificate the finite and replay checks are bounded evidence only.

Require independent exact staged-tree and exact-SHA CI-S19/security review before warehouse upload, fresh remote verification, and a durable backlog SHA pin. Hold PR, hosted CI, merge and any second queue request while the P0 corpus request is pending.
