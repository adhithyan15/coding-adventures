## Unreleased

### Changed

- Migrated tests from Vitest (`vitest`, `@vitest/coverage-v8`, `vitest.config.ts`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`--experimental-transform-types`, `--test-coverage-lines=80`, coverage scoped to `src/**`).
  Tests 3 -> 9; line coverage 27.7% (threshold was configured but not enforced) -> 99%.
  `tests/resolve-ts.mjs` is program-local and also resolves the extensionless relative imports used by the
  in-repo CommonJS-style dependencies.
- Host services inverted: `loadEnergyEfficiencyRows(source: CsvSource)` and
  `runEnergyEfficiencyDemo(source, log)` take narrow `CsvSource` / `LineWriter` ports. `src/index.ts` no
  longer touches `node:fs`, `console`, `__dirname` or `require.main`; the file-backed source lives in
  `src/file-csv-source.ts` and the entry point (`src/main.ts`, used by `npm start`) wires fs and stdout.
  API change: `loadEnergyEfficiencyRows` and `runEnergyEfficiencyDemo` now require their ports.
- Imports of the in-repo dependencies use the package names instead of `/src/index` subpaths.
- BUILD runs `npm test`; added `BUILD_windows`.

