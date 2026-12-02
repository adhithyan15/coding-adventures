# Changelog

## [Unreleased]

### Changed

- Port test suite from external `package:test` onto internal
  `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`, TAP v14),
  eliminating external pub.dev dependencies.
- Update `BUILD` and `BUILD_windows` to run `dart pub get --offline`,
  `dart format --output=none --set-exit-if-changed test`,
  `dart analyze --fatal-infos`, and `dart run test/sql_backend_test.dart`.
- Remove unused private `_serializeKey` helper and `dart:convert` import from
  `lib/src/sql_backend.dart` so `dart analyze --fatal-infos` passes cleanly.

## 0.1.0

- Add the Dart sql-backend package with the portable backend contract and in-memory reference implementation.
