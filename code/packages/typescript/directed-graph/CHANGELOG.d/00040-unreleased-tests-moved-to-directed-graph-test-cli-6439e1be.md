## Unreleased - tests moved to directed-graph-test-cli

- The tests moved to `code/programs/typescript/directed-graph-test-cli`, so the
  planned test runner never tests its own dependencies.
- `BUILD` now only builds and type-checks; the `test` scripts,
  `tsconfig.test.json` and the `test-bootstrap` dev dependency are gone.
