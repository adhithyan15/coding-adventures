# Changelog

## [Unreleased]

### Changed

- Ported test suite from external `package:test` onto internal
  `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`, TAP v14),
  eliminating all external pub.dev dependencies.
- Updated `BUILD` and `BUILD_windows` to run `dart pub get --offline` and
  `dart run test/binary_tree_test.dart`.

## [0.1.0] - 2026-10-28

### Added

- Added immutable identity-based binary-tree nodes and trees.
- Added tagged missing/value slots, including present nullable payloads.
- Added iterative traversal, identity access, size, height, and shape queries.
- Added canonical sparse projections with orphan, sharing, and resource checks.
- Added native format, analysis, test, Windows, documentation, and capability fronts.
