# Changelog

## Unreleased

- Migrated test suite off external `package:test` onto `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`).
- Updated `BUILD`, `BUILD_windows`, and `README.md` to run `dart pub get --offline`, `dart analyze --fatal-infos`, and `dart run test/graph_test.dart`.
- Added graph, node, and edge property bags with synchronized `weight` edge metadata.

## 0.1.0

- Added the initial Dart graph package with adjacency-list and adjacency-matrix representations.
- Added BFS, DFS, connectivity, cycle detection, shortest path, and minimum spanning tree algorithms.
