## [Unreleased] - 2026-12-25

`pgraph`'s command line moved to the repository's `cli-builder` and now behaves
as `cli-builder` does. Nothing was released, so the old behaviour was not kept.

### Changed

- The commands, their flags and the value placeholders are declared in
  `src/bin/pgraph/pgraph.json`, a cli-builder spec. `cli-builder` parses the
  command line and writes the help and usage-error text
  (`src/bin/pgraph/cli.rs`); the hand-written parser and usage string are gone.
- `--help` and `-h` work at the top level and on every command. `--version` is
  new. `--flag=value` is accepted. An empty flag value is refused.
- Usage errors are cli-builder's numbered `parse errors:` list, all mistakes at
  once. A line with no command prints a one-line pointer to `--help` instead of
  the usage text on stdout.
- Errors found while running no longer append the usage text.
- Unchanged: exit statuses (0, 1, 2), every command's output, the `batch`
  protocol and the control build's warning and refusals.
- New dependency: the repository crate `cli-builder`. It brings no
  third-party crate the workspace did not already use.

### Added

- Golden tests in `tests/cli.rs` and `tests/control.rs`: exact stdout, stderr
  and exit status for help, version, every subcommand, usage errors, I/O errors
  and the control build.

