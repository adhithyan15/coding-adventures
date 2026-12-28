# graph

## Unreleased

- Use structural canonical edge keys so node names containing NUL cannot alias edge properties
- Add lazy BFS and DFS iterator factories with deferred neighbor expansion
- Add graph, node, and edge property bags with synchronized `weight` edge metadata
- Migrate test suite from JUnit 5 to zero-dependency `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`) emitting TAP v14 output and wire `java/test-bootstrap` in `BUILD`, `BUILD_windows`, and `settings.gradle.kts`

## 0.1.0

- Add initial Java `graph` package
- Implement undirected graph storage plus shared traversal helpers
