## Unreleased — help and version survive a closed pipe

### Fixed

- `--help` and `--version` of `adj` and `adj-verify` into a closed pipe (for example `| head`) no longer panics with exit 101.
  It exits quietly, using `cli_builder::write_output`.

