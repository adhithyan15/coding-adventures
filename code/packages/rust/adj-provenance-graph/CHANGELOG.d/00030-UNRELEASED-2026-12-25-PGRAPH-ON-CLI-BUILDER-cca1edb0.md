## [Unreleased] - 2026-12-25

`pgraph`'s command line moved to the repository's `cli-builder`. No
behaviour changes: flags, exit statuses, output and messages are the same
bytes.

### Changed

- The commands, their flags and the value placeholders are declared in
  `src/bin/pgraph/pgraph.json`, a cli-builder spec. The usage text is rendered
  from it, and `cli-builder` parses every accepted command line
  (`src/bin/pgraph/cli.rs`). A strict admission pass in front keeps the
  narrower grammar and the old messages; the module explains why.
- New dependency: the repository crate `cli-builder`. It brings no
  third-party crate the workspace did not already use.

### Added

- Golden tests in `tests/cli.rs` and `tests/control.rs`, written and passing
  against the old parser first: exact stdout, stderr and exit status for every
  subcommand, usage error, I/O error and the control build's warnings.

