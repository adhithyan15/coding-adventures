## Unreleased — articulation points

### Added
- `articulation_points(graph)` returns an unordered frozenset of cut vertices
  for either undirected representation. It uses iterative low links, counts
  zero-weight edges as present, and does not classify self-loop-only vertices.
