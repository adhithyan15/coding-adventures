# Changelog

## [Unreleased]

### Changed

- Port test suite from external `package:test` onto internal
  `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`, TAP v14),
  eliminating external pub.dev dependencies.
- Update `BUILD` and `BUILD_windows` to run `dart pub get --offline`,
  `dart format --output=none --set-exit-if-changed test`,
  `dart analyze --fatal-infos`, and `dart run test/wasm_types_test.dart`.

## 0.1.0

- Initial Dart port of the core WASM type structures.
