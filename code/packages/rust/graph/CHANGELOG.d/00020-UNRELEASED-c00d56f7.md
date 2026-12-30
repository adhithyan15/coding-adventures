## Unreleased

- Added `try_shortest_path` to reject stored negative and nonfinite weights before
  search; legacy `shortest_path` returns an empty path for invalid-weight graphs.
- Kept invalid-weight error endpoints in lexical order for both graph representations.
- Added deterministic property, replayable fuzz-engine, and bounded SAT checks for
  weighted shortest paths.

- Added graph, node, and edge property bags with canonical `weight` edge metadata.

