# graph

## Unreleased

- Add `ConcurrentGraph`, a monitor-protected owner with detached snapshots, snapshot iterators, and traversal, shortest-path, connectivity, and minimum-spanning-forest queries; graph properties are shallow-copied and calls do not compose into transactions
- Compile graph Java sources with `-Xlint:all -Werror`; declare serial IDs on the graph-specific exception types
- Add deterministic Kruskal minimum spanning forests through a narrow undirected weighted edge-source interface, with immutable selections and typed total-weight overflow

- Add deterministic Dijkstra shortest paths with explicit finite, disconnected, and overflow results; preserve maximum finite distances, insertion-order ties, and node lookup error precedence
- Require finite, nonnegative edge weights at both edge insertion overloads and the `weight` property update path; reject invalid weights before mutation

- Use structural canonical edge keys so node names containing NUL cannot alias edge properties
- Add lazy BFS and DFS iterator factories with deferred neighbor expansion
- Add graph, node, and edge property bags with synchronized `weight` edge metadata
- Migrate test suite from JUnit 5 to zero-dependency `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`) emitting TAP v14 output and wire `java/test-bootstrap` in `BUILD`, `BUILD_windows`, and `settings.gradle.kts`

## 0.1.0

- Add initial Java `graph` package
- Implement undirected graph storage plus shared traversal helpers
