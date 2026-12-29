## [Unreleased] - the TypeScript test step runs the locked Vitest (#24135)

### Fixed

- `ts_library` and `ts_binary` test with `node node_modules/vitest/vitest.mjs run --coverage`
  instead of `npm exec --offline -- vitest run --coverage`, which ran whatever
  `vitest` the npm cache held when the lockfile installed none.
