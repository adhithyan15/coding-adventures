## Unreleased — bridge query

### Added
- `bridges(graph)` returns immutable unordered endpoint sets for undirected
  edges whose removal increases component count. An iterative low-link walk
  handles deep adjacency-list paths without recursion. Both representations
  include zero-weight edges and exclude self-loops from the result.

