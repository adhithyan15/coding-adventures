# Changelog — busicom-calculator

## Unreleased

### Changed

- Migrated tests from Vitest (`vitest`, `@vitest/coverage-v8`, jsdom, Testing Library, `vitest.config.ts`)
  to `@coding-adventures/test-bootstrap` and Node's native test runner
  (`--experimental-transform-types`, `--test-coverage-lines=80`, coverage limited to `src/**`).
  The three pure-logic test files (ROM, ROM debug, TracingCPU) moved to `tests/` so the app's
  `tsc -b` and the Pages deploy build never type-check them. Tests 39 -> 39.
- Added `BUILD` and `BUILD_windows` (the program had none, so CI never ran its tests): they install and
  build test-bootstrap, chain-install transistors, logic-gates, arithmetic, clock and
  intel4004-gatelevel, then run `npm ci`, `npm test` and `npm run build`.
- Kept: Vite and `@vitejs/plugin-react` for dev server and bundling (`vite build`).
