## Unreleased — articulation points query

- Added iterative `articulation_points` for both graph representations,
  returning owned cut-vertex labels. Zero-weight edges are present; self-loops
  and isolated vertices do not create cut vertices.
