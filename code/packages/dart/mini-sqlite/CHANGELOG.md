# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Migrated `test/mini_sqlite_test.dart` off external `package:test` onto `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`).
- Updated `BUILD` and `BUILD_windows` to run `dart pub get --offline`, `dart format --output=none --set-exit-if-changed test`, `dart analyze --fatal-infos`, and `dart run test/mini_sqlite_test.dart`.

## [0.1.0] - 2026-05-02

- Added a Level 0 in-memory mini-sqlite facade for Dart.
