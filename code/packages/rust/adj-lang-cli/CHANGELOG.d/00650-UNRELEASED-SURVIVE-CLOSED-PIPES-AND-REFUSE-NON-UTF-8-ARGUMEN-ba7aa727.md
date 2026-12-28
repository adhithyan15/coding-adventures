## [Unreleased] - Survive closed pipes and refuse non-UTF-8 arguments

### Fixed

- `--help` and `--version` of `adj` and `adj-verify` into a closed pipe (for example `| head`) no
  longer panic with exit 101. The program exits quietly, using
  `cli_builder::write_output`.
- An argument that is not valid UTF-8 no longer panics the program. It is now
  an `invalid_utf8` parse error with a nonzero exit.

