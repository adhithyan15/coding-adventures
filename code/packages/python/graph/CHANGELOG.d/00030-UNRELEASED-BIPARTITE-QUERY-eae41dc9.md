## Unreleased — bipartite query

### Added
- `is_bipartite(graph)` checks every undirected component with an iterative
  two-color queue, counting zero-weight edges and rejecting self-loops and odd
  cycles in both representations.
