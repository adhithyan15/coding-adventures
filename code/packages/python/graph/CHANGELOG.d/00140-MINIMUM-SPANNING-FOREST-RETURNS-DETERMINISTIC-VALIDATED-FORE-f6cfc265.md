- `minimum_spanning_forest` returns deterministic, validated forest edges,
  components including isolated nodes, and a finite total weight. The existing
  `minimum_spanning_tree` remains connected-only; both algorithms preflight
  observable weights before Kruskal selection.

### Fixed
