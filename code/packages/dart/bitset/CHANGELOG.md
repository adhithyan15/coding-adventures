# Changelog — coding_adventures_bitset

## [Unreleased]

### Changed

- Migrate test suite off `package:test` onto `coding_adventures_test_bootstrap`
  (`dart run test/bitset_test.dart`).

## 0.1.0 — 2026-07-11

### Added

- Initial pure-Dart Bitset implementation using masked 64-bit `BigInt` words.
- Auto-growing single-bit operations and immutable bulk bitwise operations.
- Arbitrary-width integer and binary-string conversion.
- Cross-language contract tests, multi-word algebra checks, and a 10,000-bit
  sparse-iteration stress test.
