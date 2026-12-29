## [Unreleased] - the TypeScript test step runs the locked Vitest (#24135)

### Fixed

- `ts_library` and `ts_binary` now generate `npm ci --quiet` and
  `node node_modules/vitest/vitest.mjs run --coverage`, the same as the Go
  build tool, instead of `npm install` and `npx vitest`, which could run or
  download a `vitest` that no lockfile pins.
- `test_runner = "node"` now runs the package's `build` and `test:coverage`
  scripts, as in the Go build tool.
- `starlark_evaluator.rs` is not declared as a module of this crate, so these
  commands and their test are not compiled yet.
