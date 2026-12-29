## [Unreleased] - the TypeScript test step runs the locked Vitest (#24135)

### Fixed

- `ts_binary` renders `npm ci --quiet` and
  `node node_modules/vitest/vitest.mjs run --coverage` instead of
  `npm install --silent` and `npx vitest run --coverage`, which could change
  the lockfile and could run or download an unpinned `vitest`.
