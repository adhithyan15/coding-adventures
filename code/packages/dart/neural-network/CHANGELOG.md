# Changelog

All notable changes to this package are documented in this file.

## [Unreleased]

### Changed

- Migrated `test/neural_network_test.dart` off external `package:test` onto `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`).
- Updated `BUILD` and `BUILD_windows` to run `dart pub get --offline`, `dart format --output=none --set-exit-if-changed test`, `dart analyze --fatal-infos`, and `dart run test/neural_network_test.dart`.
- Added `.gitignore` and removed tracked `pubspec.lock`.

## 0.1.0

- Initial Dart implementation of graph-native neural network primitives.
