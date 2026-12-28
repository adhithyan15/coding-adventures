# Changelog

## Unreleased

- Added `NewConcurrentGraphChecked`, sharing `NewChecked` validation and its fixed representation error without echoing invalid input, while preserving the legacy concurrent constructor's fallback. Added parallel write/snapshot regression and constructor fuzz/consumer coverage.
- Added `NewChecked` with a fixed `ErrInvalidGraphRepr` sentinel for unsupported graph representation strings, without echoing unbounded input. Documented the unchanged empty-list default and unknown-string matrix fallback in `New` and `NewConcurrentGraph`; added table, fuzz, and external consumer checks.

- Added deterministic `MinimumSpanningForest` results with components and total weight, including isolates, disconnected and empty graphs; finite negative weights remain supported, while non-finite weights and non-finite intermediate totals are rejected.
- Added exhaustive four-node edge-subset oracle coverage and a dedicated native fuzz lane for minimum spanning forests.

- The five native fuzz passes in `BUILD` and `BUILD_windows` are now bounded
  by execution count (`-fuzztime=Nx`) instead of a 5 s clock. When a
  time-bounded fuzz run's deadline expired in the middle of an execution,
  Go's coordinator could report `context deadline exceeded` as a test failure,
  even though no input failed. This failed `FuzzCheckedEdgeMutationClasses`
  on macOS after 115,837 executions (#22497). Each count is at least the
  work one 5 s pass did on CI. The three fast targets use 120,000; macOS
  reported 114k to 117k. `FuzzConcurrentGraphModelHistories` uses 10,000;
  macOS reported 6,554. `FuzzEdgeIdentityModel` uses 30,000: macOS reported
  only 1,001, but the coordinator counts a worker's executions only when a
  batch finishes, so a timed run under-reports this target. Its measured
  throughput is about 30,000 executions in 5 s. The fuzz budget is unchanged
  or larger, and no deadline remains for it to lose to.

- Added `ConcurrentGraph`, an opt-in synchronized owner with detached read-only snapshots, independent edge cursors, and consistent behavior when handles are copied.
- Added bounded sequential-model histories, copied-handle reader/writer schedules, snapshot ownership checks, and a time-bounded concurrent graph fuzz target.
- Fixed edge metadata identity and adjacency-list edge deduplication for distinct Go string endpoint pairs containing embedded NUL bytes; added pair-model and snapshot regressions.

- Made `ShortestPath` reject graphs containing negative, NaN, or infinite edge weights before query shortcuts or Dijkstra traversal. Stored weights and minimum-spanning-tree behavior remain unchanged.
- Added an exhaustive four-node simple-path model property, a negative control, and a time-bounded native fuzz target to `BUILD` and `BUILD_windows`.
- Distinguished topologically reachable paths with no finite computed `float64` distance from truly unreachable targets; added a bounded overflow model property, fuzz target, and representation regressions.
- Added opt-in `AddEdgeChecked` and `SetEdgePropertyChecked` methods for finite non-negative weight validation while preserving legacy mutation behavior.

- Added graph, node, and edge property bags with canonical `weight` edge metadata.

## 0.1.0

- Added the initial undirected weighted graph package with adjacency-list and adjacency-matrix representations.
- Added BFS, DFS, connectivity, cycle detection, shortest path, and minimum spanning tree algorithms.
