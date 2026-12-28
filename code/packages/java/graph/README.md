# graph

Native Java implementation of the graph package.

This package provides:

- `Graph` for undirected weighted graphs; edge weights must be finite and nonnegative (zero and `Double.MAX_VALUE` are accepted)
- graph, node, and edge property bags for metadata
- `Traversals` for reusable BFS/DFS helpers
- `ShortestPaths` for deterministic Dijkstra queries with finite, disconnected, and overflow outcomes
- `MinimumSpanningForest` for deterministic Kruskal forests over `UndirectedWeightedGraph`, including disconnected and isolated components and explicit sum overflow status
- graph-specific error types

`ConcurrentGraph` is an opt-in synchronized owner for callers sharing a graph
between threads. Each call is atomic, but a sequence of calls is not a
transaction. Its `snapshot()` result is a detached mutable `Graph`; owner
algorithms take the same kind of atomic detached copy and compute outside the
monitor. Node, edge, and neighbor iterators read immutable list snapshots.
Topology and property maps are copied, but arbitrary property values are
shallow references and remain the caller's synchronization responsibility.

`Traversals.breadthFirstIterator` and `depthFirstIterator` validate the start
node when called and return independent lazy iterators. `hasNext()` may expand
the previously returned node to prepare the next value, so sequential graph
changes made before that expansion are visible. Stable graphs retain eager
traversal order. The iterators are live views and make no thread-safety claim.

The opt-in staged JAR consumer can be run with
`bash verification/run-iterator-jar-consumer.sh`. It compiles and runs a
consumer outside the checkout using the locally built JAR only; it checks
class code-source provenance and exercises traversal, ingress, and shortest
path behavior without publishing the package.

The synchronized-owner consumer can be run with
`bash verification/run-concurrent-jar-consumer.sh`. It verifies owner and
snapshot-algorithm class provenance from a staged JAR, independently of the
checkout class path.
