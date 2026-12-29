## [Unreleased] - generated TypeScript BUILD runs the locked Vitest (#24248)

### Fixed

- The generated TypeScript `BUILD` runs
  `node node_modules/vitest/vitest.mjs run --coverage` instead of
  `npx vitest run --coverage`, so it cannot run or download a Vitest that the
  lockfile does not pin.
