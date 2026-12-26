## Unreleased — inject standard input into the CLI

### Changed

- `cli.main()` takes an optional `stdin` stream; tests pass one instead of replacing `sys.stdin` (CI-S16, #22857).

