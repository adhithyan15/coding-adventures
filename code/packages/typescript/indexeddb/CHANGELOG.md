# Changelog

## [0.3.1] - Unreleased

### Changed

- **Breaking:** `IndexedDBStorage` now takes the browser's IndexedDB factory as a
  required second constructor argument (`new IndexedDBStorage(config, globalThis.indexedDB)`)
  instead of reading the ambient `indexedDB` global. The new `IndexedDBFactory`
  type (`Pick<IDBFactory, "open">`) is exported from `browser.ts`. No other
  package in the repository constructed `IndexedDBStorage`.
- Migrate test suite from `vitest` / `@vitest/coverage-v8` to
  `@coding-adventures/test-bootstrap` and native `node --test
  --experimental-transform-types --experimental-test-coverage` (80% line
  threshold) with `tests/resolve-ts.mjs`; BUILD and BUILD_windows install and
  build test-bootstrap first, then run `npm run build` and `npm test`.

### Added

- `src/__tests__/fake-indexeddb.ts`, an in-memory `IDBFactory` fake with failure
  injection, and `src/__tests__/indexeddb-storage.test.ts`: the shared KVStorage
  contract suite now also runs against `IndexedDBStorage`, plus store/index
  creation, version upgrade, renamed-store migration and error-path tests.
  Tests go from 10 to 29 and line coverage of `indexeddb-storage.ts` from 18% to ~99%
  (the vitest BUILD never ran with `--coverage`, so the old 80% threshold was
  not enforced).

### Added

- **Browser-safe CRUD entrypoint** — `src/browser.ts` exports the IndexedDB and
  lightweight memory backends plus their structural types without resolving the
  SQL-capable `@coding-adventures/storage` dependency graph. Browser programs can
  now build from a clean checkout using only this package's declared file link.

## [0.3.0] - 2026-03-31

### Changed

- **Types re-exported from `@coding-adventures/storage`** — `StorageRecord`,
  `StorageConfig`, `StoreSchema`, `IndexSchema` now live in the storage package.
  This package re-exports them for backward compatibility.
- **MemoryStorage re-exported from `@coding-adventures/storage`** — the
  canonical implementation now lives in the storage package and supports the
  full `Storage` interface (CRUD + SQL querying + transactions).

### Added

- Re-exports `Storage`, `QueryResult`, `SqlValue` types from
  `@coding-adventures/storage`
- `KVStorage` interface kept as backward-compatible CRUD-only alias

### Dependencies

- Added `@coding-adventures/storage` as a dependency

## [0.2.0] - 2026-03-28

### Added

- **`StoreSchema.renamedFrom`** (`src/types.ts`) — optional field that triggers
  an automatic cursor-based migration in `IndexedDBStorage.onupgradeneeded`.
  When a store declares `renamedFrom: "old-name"`:
  1. The new store is created as normal (Phase 1, synchronous).
  2. If the old store still exists in the DB, a cursor opens on it, every
     record is `put` into the new store, and once the cursor is exhausted
     the old store is deleted — all within the versionchange transaction.
  Migration is idempotent: after the first successful upgrade the old store
  no longer exists, so the guard `objectStoreNames.contains(renamedFrom)`
  returns false and no migration runs on subsequent opens.

## [0.1.0] - Unreleased

### Added

- `KVStorage` interface — the contract for all storage backends
- `IndexedDBStorage` — Promise wrapper around the raw browser IndexedDB API
  with literate-programming documentation of every IndexedDB concept
- `MemoryStorage` — in-memory Map-of-Maps for tests and fallback
- `StoreSchema` and `IndexSchema` types for declarative schema definition
- Shared test suite (`storage.shared.ts`) that validates any KVStorage implementation
- 10 unit tests against MemoryStorage covering put, get, getAll, delete, overwrite,
  cross-store isolation, and nested object preservation
