## Unreleased - tests moved to cli-builder-test-cli

- The tests moved to `code/programs/typescript/cli-builder-test-cli`, so the
  planned test runner never tests its own dependencies.
- Vitest and `@vitest/coverage-v8` are gone, with `vitest.config.ts` and the
  `test` scripts. `BUILD` now builds and type-checks only.
