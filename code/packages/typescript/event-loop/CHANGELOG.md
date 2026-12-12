# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, added `BUILD_windows`, updated `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## [0.1.0] - 2026-03-25

### Added

- `ControlFlow` string enum (`Continue` / `Exit`) for handler return values
- `EventSource<E>` interface with non-blocking `poll(): E[]`
- `EventLoop<E>` generic class with three-phase loop (collect → dispatch → idle)
- `addSource()`, `onEvent()`, `run()`, `stop()` methods
- 10 vitest tests covering delivery, exit, stop, multiple handlers/sources, order preservation
