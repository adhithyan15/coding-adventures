## [Unreleased] - the TypeScript test step runs the locked Vitest (#24135)

### Fixed

- `ts_library` renders `node node_modules/vitest/vitest.mjs run --coverage`
  for its test step instead of `npm exec --offline -- vitest run --coverage`.
  A package whose lockfile installs no Vitest now fails.
