## [Unreleased] - flat Warrant claim binder guards

### Fixed

- Parsed claims with multiple binder refinements expose one `all` expression
  containing the guards in declaration order. The guards share one evaluation
  work budget, and sibling guards do not add expression depth.
