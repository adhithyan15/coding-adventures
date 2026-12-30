## Unreleased — NaN self-loop edge removal

### Fixed
- Adjacency-list `remove_edge` now removes a self-loop whose endpoint is the
  same NaN object without partially deleting its stored edge or retaining its
  properties for a later re-add. Missing edges still raise before mutation.
