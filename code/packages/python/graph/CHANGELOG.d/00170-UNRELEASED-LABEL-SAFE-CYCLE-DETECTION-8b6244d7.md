## Unreleased — label-safe cycle detection

### Fixed
- `has_cycle` now detects a `None`-label self-loop and treats the same NaN
  object as its own DFS parent, consistently with Graph's hashable node keys.
  The iterative query preserves both representations and does not mutate the graph.
