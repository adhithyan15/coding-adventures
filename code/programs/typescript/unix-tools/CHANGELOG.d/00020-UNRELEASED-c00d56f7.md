## Unreleased

- Every tool parses with `src/unix-parser.ts`, which admits 131072 arguments
  and 2 MiB of them in all. `@coding-adventures/cli-builder` now limits a
  command line to 4096 arguments by default, which a shell glob easily passes.
  `BUILD` runs the test for this.
- `BUILD` no longer installs `test-bootstrap`: `directed-graph` stopped
  naming it as a dev dependency, so it is no longer a prerequisite and the
  build tool rejected the reference as undeclared.

