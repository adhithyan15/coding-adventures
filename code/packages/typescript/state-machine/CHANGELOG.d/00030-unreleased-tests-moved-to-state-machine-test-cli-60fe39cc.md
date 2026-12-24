## Unreleased - tests moved to state-machine-test-cli

- The tests moved to `code/programs/typescript/state-machine-test-cli`, so the
  planned test runner never tests its own dependencies.
- `BUILD` now only builds and type-checks; the `test` scripts and the
  `test-bootstrap` dev dependency are gone.
