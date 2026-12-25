# Changelog

All notable changes to `@coding-adventures/tree-set-native` will be documented in this file.

## [Unreleased]

### Changed (test runner)

- Tests run on Node's own runner through `@coding-adventures/test-bootstrap` (spec B06b); `vitest` and `@vitest/coverage-v8` are gone. The native build is unchanged.
- `BUILD` now fails below 95% line or branch coverage of `index.js`, or if that file is missing from the coverage report.
- Added tests for `delete`/`discard`, `length`, `isEmpty`, `min`/`max` and `predecessor`/`successor`; line coverage was 84%.

## 0.1.0

- Added the Rust-backed native TreeSet addon for Node.js.

