# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, `BUILD_windows`, `README.md`, `package.json`, and `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## 0.1.0 — 2026-03-21

### Added
- `Pipe` class: circular buffer-backed unidirectional byte stream with reader/writer reference counting, EOF detection, and BrokenPipeError.
- `MessageQueue` class: FIFO queue of typed messages with capacity limits, oversized message rejection, and type-filtered receive.
- `SharedMemoryRegion` class: named byte region with PID-based attach/detach, offset-based read/write, and bounds checking.
- `IPCManager` class: kernel-level coordinator for creating, retrieving, closing, and destroying pipes, message queues, and shared memory regions.
- `BrokenPipeError` and `IPCError` custom error types.
- Comprehensive test suite covering all three IPC mechanisms and the manager (90%+ coverage target).
