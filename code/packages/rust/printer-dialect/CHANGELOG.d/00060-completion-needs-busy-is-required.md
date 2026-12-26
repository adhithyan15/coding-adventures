### Changed

- Breaking: `StreamDialect::completion_needs_busy` has no default. `false` let
  an earlier job's "completed" confirm this one if a dialect forgot it.
