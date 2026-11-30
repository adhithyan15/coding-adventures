# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed
- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, `BUILD_windows`, and `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## [0.1.0] - 2026-03-22

### Added
- `Message` class with immutable design, binary wire format, factory methods
- `Channel` class with append-only log, binary persistence, crash recovery
- `Actor` class with mailbox, behavior functions, state management
- `ActorSystem` runtime with lifecycle management, message delivery, dead letters
- Comprehensive test suite with 58 test cases targeting 80%+ coverage
