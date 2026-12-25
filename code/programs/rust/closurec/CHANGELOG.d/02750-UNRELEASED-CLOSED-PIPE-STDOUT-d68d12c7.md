## Unreleased — a closed stdout pipe no longer panics

### Fixed

- Help, version and compiled output written to stdout into a closed pipe (for example `| head`) no longer panics with exit 101.
  It exits quietly, using `cli_builder::write_output`.

### Changed

- Every boolean flag in `cli.spec.json` sets `accepts_boolean_value`, so
  `--flag=true` and `--flag=false` keep working as Closure Compiler users
  expect.

