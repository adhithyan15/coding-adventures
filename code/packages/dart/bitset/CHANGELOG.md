# Changelog — coding_adventures_bitset

## [Unreleased]

### Changed

- Port test suite from external `package:test` onto internal
  `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`, TAP v14),
  eliminating all external pub.dev dependencies.
- Update `BUILD`, add `BUILD_windows`, and update `README.md` to run
  `dart pub get --offline`, `dart format --output=none --set-exit-if-changed lib test`,
  `dart analyze --fatal-infos`, and `dart run test/bitset_test.dart`.

## 0.1.0 — 2026-07-11

### Added

- Initial pure-Dart Bitset implementation using masked 64-bit `BigInt` words.
- Auto-growing single-bit operations and immutable bulk bitwise operations.
- Arbitrary-width integer and binary-string conversion.
- Cross-language contract tests, multi-word algebra checks, and a 10,000-bit
  sparse-iteration stress test.
