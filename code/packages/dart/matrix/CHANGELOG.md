# Changelog

## [Unreleased]

### Added

- `Matrix.solve`: Gaussian elimination with partial pivoting, mirroring
  `matrix::solve` (same error texts, same singularity epsilon).

### Changed

- Migrated `test/matrix_test.dart` off external `package:test` onto `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`).
- Updated `BUILD`, `BUILD_windows`, and `README.md` to run `dart pub get --offline`, `dart format --output=none --set-exit-if-changed test`, `dart analyze --fatal-infos`, and `dart run test/matrix_test.dart`.

## 0.1.0 - 2026-08-02

- Add an immutable Dart implementation of the ML03 matrix contracts.
- Cover construction, arithmetic, reductions, element-wise math, shape
  operations, slicing, and exact or tolerant comparison.
