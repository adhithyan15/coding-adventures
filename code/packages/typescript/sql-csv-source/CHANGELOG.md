# Changelog — @coding-adventures/sql-csv-source

All notable changes are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).

## [Unreleased]

### Changed

- **Breaking:** `CsvDataSource` no longer reads the filesystem. It takes an
  injected `CsvTableReader` (`readTable(tableName): string | undefined`) instead
  of a directory path; the application boundary supplies the real `node:fs`
  adapter (see README). `node:fs`/`node:path` imports are gone and
  `required_capabilities.json` now declares no capabilities. No other package in
  the repository used `CsvDataSource`.
- Migrate test suite from `vitest` / `@vitest/coverage-v8` to
  `@coding-adventures/test-bootstrap` and native `node --test
  --experimental-transform-types --experimental-test-coverage` (80% line
  threshold) with `tests/resolve-ts.mjs`; BUILD and BUILD_windows install and
  build test-bootstrap first, then run `npm run build` and `npm test`.
- Tests serve CSV text from an in-memory reader (the `tests/fixtures/*.csv`
  files are removed) and add three reader-collaboration tests (28 -> 31).

## [0.1.0] — 2026-03-25

### Added

- `CsvDataSource` — implements the `DataSource` interface from
  `@coding-adventures/sql-execution-engine`, backed by CSV files in a directory.
- `schema()` reads the first line of the CSV file directly (split on comma)
  to preserve column header order — Object.keys() order is preserved in V8
  but reading the header line directly is more explicit and safe.
- `scan()` uses `parseCSV` from `@coding-adventures/csv-parser` for full
  RFC 4180 support, then coerces each value with the `coerce()` helper.
- Type coercion: `""` → `null`, `"true"`/`"false"` → boolean,
  integer strings → `number`, float strings → `number`, else `string`.
- Uses `node:fs` `readFileSync` and `node:path` `join` for file I/O —
  standard Node.js built-ins with no additional runtime dependencies.
- Full test suite using real CSV fixture files, located via `import.meta.url`
  for ESM compatibility, covering all 7 end-to-end query scenarios.
