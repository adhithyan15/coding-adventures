# Changelog

All notable changes to this project will be documented in this file.

## Unreleased

- Every tool parses with `src/unix-parser.ts`, which admits 131072 arguments
  and 2 MiB of them in all. `@coding-adventures/cli-builder` now limits a
  command line to 4096 arguments by default, which a shell glob easily passes.
  `BUILD` runs the test for this.
- `BUILD` no longer installs `test-bootstrap`: `directed-graph` stopped
  naming it as a dev dependency, so it is no longer a prerequisite and the
  build tool rejected the reference as undeclared.

## [1.0.0] - 2026-03-21

### Added

- Initial release as `unix-tools`, restructured from the standalone `pwd` package.
- `pwd` tool: prints the absolute pathname of the current working directory.
  - Supports `-L`/`--logical` (default) and `-P`/`--physical` modes.
  - Uses CLI Builder for declarative argument parsing via `pwd.json`.
