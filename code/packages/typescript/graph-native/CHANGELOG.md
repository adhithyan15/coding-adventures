# Changelog

## [Unreleased]

### Changed (test runner)

- Tests run on Node's own runner through `@coding-adventures/test-bootstrap` (spec B06b); `vitest` and `@vitest/coverage-v8` are gone. The native build is unchanged.
- `BUILD` now fails below 95% line or branch coverage of `index.js`, or if that file is missing from the coverage report.
- Added tests for the method forms of the algorithms, `nodes()` and `toString()`.

## 0.1.0

- Add the Rust-backed TypeScript `graph-native` package for DT00 graph.
