## Unreleased — inject the warning stream

### Changed

- `VMCore` takes an optional `stderr` stream for unhandled `warn` lines; tests pass one instead of replacing `sys.stderr` (CI-S16, #22857).

