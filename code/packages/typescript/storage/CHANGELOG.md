# Changelog

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`); removed
  `vitest.config.ts`. Test count unchanged (32 tests).
- BUILD and BUILD_windows now run `npm run build` (tsc, clean) and `npm test`.
- Moved `src/__tests__/memory-storage.test.ts` to `tests/` so `tsc` (which includes `src`) no longer compiles test code; `.rejects.toThrow` and `toContainEqual` (absent from test-bootstrap) replaced by local `expectRejects` / `expectContainsEqual` helpers with equivalent assertions.

## [0.1.0] - Unreleased

### Added
- `Storage` interface with four capabilities: connection, CRUD, SQL querying, transactions
- `MemoryStorage` implementation — in-memory Map-of-Maps with full Storage support
- Supporting types: `StorageConfig`, `StoreSchema`, `IndexSchema`, `StorageRecord`
- SQL query support via `sql-execution-engine` DataSource bridge
- Transaction support via snapshot-and-restore pattern
- Re-exports `QueryResult` and `SqlValue` from `sql-execution-engine`
- Comprehensive test suite covering CRUD, querying, and transaction rollback
