# Changelog — hdd-simulator

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=95 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, `BUILD_windows`, `package.json`, and `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## 0.1.0

- Add fixed v1 HDD geometry, zero-filled sectors, and LBA translation.
- Model synchronous sector I/O with exact seek, rotational wait, and transfer
  ticks, exposing immutable timing and deep snapshots.
- Copy Uint8Array data at read/write boundaries and reject invalid inputs
  without state changes.
- Consume shared cross-language vectors and add exhaustive and seeded tests.
