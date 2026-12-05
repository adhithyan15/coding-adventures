# Changelog

## [Unreleased]

### Changed

- Migrated test suites (`test/hostile_headers_test.dart`, `test/lzw_test.dart`) off external `package:test` onto `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`).
- Updated `BUILD` and `README.md`, and added `BUILD_windows`, to run `dart pub get --offline`, `dart format --output=none --set-exit-if-changed test`, `dart analyze --fatal-infos`, and `dart run` on both test files.

### Security

- No code change: declared length is bounded by maxOriginalLength and decode enforces it. Not run locally.
- Added test/hostile_headers_test.dart: hostile headers must be rejected with FormatException (never allocate or loop from the claim), plus round trips over every byte string of length <= 2 and a seeded random sample. NOT RUN locally (no Dart SDK in the review environment).

## 0.1.0

- Added the initial Dart implementation of the CMP03 LZW compression package.
- Added logical-code `encodeCodes` and `decodeCodes` APIs with tricky-token support.
- Added packed-wire `packCodes` and `unpackCodes` helpers for LSB-first CMP03 bit streams.
- Added one-shot `compress` and `decompress` helpers plus strict malformed-input validation.
- Added a configurable decompressed-size cap so hostile headers cannot force unbounded output allocation.
