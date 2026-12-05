# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, added `BUILD_windows`, updated `package.json` and `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## [0.1.0] - 2026-04-18

### Added

- Implemented shared `Header`, `HttpVersion`, `BodyKind`, `RequestHead`, and `ResponseHead` types
- Added helper functions for case-insensitive header lookup plus `Content-Length` and `Content-Type`
- Added unit tests covering version parsing, header lookup, content helpers, and semantic head helpers
