### Added

- `StreamDialect::completion_needs_busy` (default `false`): a dialect whose
  device always reports printing before completion can say so, and the engine
  then ignores a completion that had none.
