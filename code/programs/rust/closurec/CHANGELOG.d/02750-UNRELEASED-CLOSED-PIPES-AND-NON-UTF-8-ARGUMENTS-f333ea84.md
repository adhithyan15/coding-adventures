## Unreleased — closed pipes and non-UTF-8 arguments

### Fixed

- Help, version and compiled output written to stdout into a closed pipe (for
  example `| head`) no longer panic with exit 101. The program exits quietly,
  using `cli_builder::write_output`.
- An argument that is not valid UTF-8 no longer panics the program. It is now
  an `invalid_utf8` parse error with a nonzero exit.

### Changed

- Every boolean flag in `cli.spec.json` sets `accepts_boolean_value`, so
  `--flag=true` and `--flag=false` keep working as Closure Compiler users
  expect.

