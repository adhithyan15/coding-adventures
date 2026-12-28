# Changelog

## Unreleased

### Added
- `minimum_spanning_forest` returns deterministic, validated forest edges,
  components including isolated nodes, and a finite total weight. The existing
  `minimum_spanning_tree` remains connected-only; both algorithms preflight
  observable weights before Kruskal selection.

### Fixed
- Adjacency matrices now store edge presence separately from weights, preserving
  zero-weight edges through lookup, enumeration, neighbors, updates, and removal.
- Matrix edge enumeration includes self-loops once and uses canonical endpoint
  ordering consistent with adjacency lists.

### Changed
- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_graph.py`).
- `shortest_path` now validates every stored edge weight before choosing a
  search strategy or taking the same-node shortcut. Negative, non-finite, and
  non-binary64-representable weights raise `ValueError` when retained by the
  graph and passed to the algorithm; graph storage and finite-negative MST
  behavior are preserved.

- Canonical and Windows BUILD fronts now recreate a pinned Python 3.13
  package-local environment and run Ruff, formatting, strict MyPy, and pytest
  through its explicit interpreter.
- Type syntax and tests were brought through the newly enforced quality gates
  without changing graph behavior or package metadata.

### Added
- Opt-in `ConcurrentGraph` with a single-lock owner, copied scalar inputs, and
  exact backing-state detached snapshots for both representations.
- Graph, node, and edge property bags with canonical `weight` edge metadata.

## 0.1.0 — 2026-04-08

### Added
- `Graph[T]` class with adjacency-list and adjacency-matrix representations
- Node and edge operations: `add_node`, `remove_node`, `has_node`, `nodes`, `add_edge`, `remove_edge`, `has_edge`, `edges`, `edge_weight`
- Neighborhood queries: `neighbors`, `neighbors_weighted`, `degree`
- Pure-function algorithms: `bfs`, `dfs`, `is_connected`, `connected_components`, `has_cycle`, `shortest_path`, `minimum_spanning_tree`
- `GraphRepr` enum for selecting internal representation at construction time
- Comprehensive test suite with 95%+ coverage
