# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Added

- Make C++ `shortest_path` reject negative and non-finite stored edge weights
  graph-wide before endpoint checks, matching the Rust profile.
- Add `shortest_path_with_overflow`, preserving finite-route selection while
  distinguishing connected queries whose every binary64 path sum overflows
  from missing or disconnected endpoints.

- Add deterministic iterative `eulerian_trail(const Graph&)`, with edge-ID
  Hierholzer traversal, loop and isolate semantics, and an optional node route.
  Verify existence against bounded edge-sequence and degree/connectivity oracles.
- Add `two_edge_connected_components(const Graph&)`, returning sorted node
  partitions after all bridges are removed, with isolates and loops covered.
- Add iterative `biconnected_components(const Graph&)` vertex-block partitioning
  with an edge stack; articulation vertices may occur in multiple blocks.
- Add deterministic Stoer–Wagner `edge_connectivity(const Graph&)` for global
  unit-edge cuts, ignoring loops and weights and returning zero when disconnected.
- Add deterministic node-split max-flow `vertex_connectivity(const Graph&)` for
  global unit-vertex separators, with explicit complete/disconnected semantics.
- Add `minimum_spanning_forest`, returning a deterministic minimum forest's
  edges, connected components, and finite total weight. It supports disconnected
  graphs and isolates, ignores loops, accepts negative finite weights, and
  reports invalid weights or total overflow with dedicated `ErrorKind` values.
- Add an exhaustive four-node edge-subset oracle, seeded graph mutation checks,
  and boundary regressions; preserve the existing connected-only tree API.
- Add lazy C++17 `bfs_range` and `dfs_range` APIs in `graph_iterators.hpp`.
  Range creation validates the start and copies the complete `Graph` value,
  including property maps; traversal output advances lazily with independent,
  repeatable cursors. Later graph edits are invisible, and the source need not
  outlive the range. Factory capture/storage are proportional to the copied
  graph value; the matrix itself contributes O(V²) copy work and storage, with
  property payloads adding their own copy cost. Concurrent mutation during
  capture is unsupported.
- Add `bridges(const Graph&)`, returning sorted canonical endpoint pairs for
  cut edges across disconnected components. Self-loops are excluded; parallel
  edges are not representable by `Graph`. The iterative low-link walk avoids
  recursion-depth dependence.
- Add `articulation_points(const Graph&)`, returning sorted cut vertices under
  original-component-count removal semantics. The iterative low-link walk
  handles disconnected graphs, isolated vertices, loops, and long paths.
- Add `is_bipartite(const Graph&)`, an iterative whole-graph two-coloring query
  that returns false for self-loops or same-color edges and ignores weights.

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
