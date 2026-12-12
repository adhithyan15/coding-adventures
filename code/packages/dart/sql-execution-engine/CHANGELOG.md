# Changelog

## [Unreleased]

### Changed

- Port test suite from external `package:test` onto internal
  `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`, TAP v14),
  eliminating external pub.dev dependencies.
- Update `BUILD`, `BUILD_windows`, and `.gitignore` to run
  `dart pub get --offline`, `dart format --output=none --set-exit-if-changed test`,
  `dart analyze --fatal-infos`, and `dart run test/sql_execution_engine_test.dart`.

## 0.1.0

- Add the Dart SELECT execution engine for mini-sqlite data sources.
