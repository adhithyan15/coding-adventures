# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Added

- Add `bfs_range` and `dfs_range` lazy output traversal APIs with a detached
  complete-Graph snapshot and independently repeatable cursors.

- Add standalone iterative `articulation_points(const Graph&)` returning
  sorted cut vertices across all connected components.

- Add standalone iterative `is_bipartite(const Graph&)` over all components,
  with explicit loop rejection and weight-independent two-coloring.

- Add deterministic iterative `eulerian_trail(const Graph&)` with edge-ID
  traversal, loop/isolate semantics, and an optional node route.

- Add standalone `two_edge_connected_components(const Graph&)` returning
  sorted components after filtering all bridges, including isolates.

- Add standalone iterative `bridges(const Graph&)` returning sorted canonical
  endpoints whose removal increases the connected-component count.

- Add standalone `biconnected_components(const Graph&)` returning sorted
  vertex-biconnected edge blocks, including bridge and singleton blocks.

- Add deterministic Stoer–Wagner `edge_connectivity(const Graph&)` for global
  unit-edge cuts, ignoring loops and weights and returning zero if disconnected.

- Add deterministic node-split max-flow `vertex_connectivity(const Graph&)`
  for global unit-vertex separators, with explicit complete/disconnected cases.

- Validate all stored edge weights as finite and nonnegative before C++
  `shortest_path` endpoint shortcuts.
- Add `shortest_path_with_overflow` to distinguish connected queries whose
  every binary64 route sum overflows from missing or disconnected endpoints.

- Add `minimum_spanning_forest`, returning a deterministic minimum forest's
  edges, connected components, and finite total weight. It supports disconnected
  graphs and isolates, ignores loops, accepts negative finite weights, and
  reports invalid weights or total overflow with dedicated `ErrorKind` values.
- Add an exhaustive four-node edge-subset oracle, seeded graph mutation checks,
  and boundary regressions; preserve the existing connected-only tree API.

## [0.1.0] - 2026-07-13

### Added

- Pure ISO C++17, header-only port of the Rust `graph` crate in namespace
  `ca::graph`: an undirected weighted graph over string-named nodes, with
  heterogeneous property bags on the graph / nodes / edges and the standard
  algorithms.
- **Both representations** (`Repr::AdjacencyList` and `Repr::AdjacencyMatrix`)
  implemented faithfully, backed by `std::map` / `std::set` for the same ordered
  semantics as Rust's `BTreeMap` / `BTreeSet`.
- `Graph` methods (nodes/edges/neighbors, property getters & setters) plus the
  free-function algorithms `bfs`, `dfs`, `is_connected`, `connected_components`,
  `has_cycle`, `shortest_path` (BFS for unit weights, else Dijkstra), and
  `minimum_spanning_tree` (Kruskal + union-find).
- Idiomatic C++ surface: exceptions (`Error : std::runtime_error` carrying an
  `ErrorKind`) where the Rust crate returns `Result`, `std::optional`-based edge
  cells, and a faithful `total_cmp` (Rust `f64::total_cmp`) for deterministic
  edge ordering. Verified clean under ASan + UBSan.
- 64 checks (mirroring the crate's unit tests across both representations) run
  under every ISO C++ compiler via the shared `iso-harness`.
