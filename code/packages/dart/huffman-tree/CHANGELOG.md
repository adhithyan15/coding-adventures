# Changelog

## [Unreleased]

### Changed

- Migrated `test/huffman_tree_test.dart` off external `package:test` onto `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`).
- Updated `BUILD` and added `BUILD_windows` to run `dart pub get --offline`, `dart analyze --fatal-infos`, and `dart run test/huffman_tree_test.dart`.

## [0.1.0] - 2026-04-18

### Added

- Added the DT27 Huffman tree implementation for Dart.
- Added deterministic tie-breaking, walk-based codes, canonical codes, and bit-string decoding.
- Added validation-heavy tests for single-symbol, canonical, and tie-breaking edge cases.
