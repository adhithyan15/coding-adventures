# graph

## Unreleased

- Migrated test suite from JUnit 5 / `kotlin.test` to zero-dependency `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `expect`) emitting TAP v14 output.
- Wired `kotlin/test-bootstrap` in `BUILD`, `BUILD_windows`, and `settings.gradle.kts`, and ignored `.kotlin/` in `.gitignore`.
- Add graph, node, and edge property bags with synchronized `weight` edge metadata

## 0.1.0

- Add initial Kotlin `graph` package
- Implement undirected graph storage plus shared traversal helpers
