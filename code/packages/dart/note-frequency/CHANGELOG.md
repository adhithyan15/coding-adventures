# Changelog

## [Unreleased]

### Changed

- Migrated `test/note_frequency_test.dart` off external `package:test` onto `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`).
- Updated `BUILD` and `BUILD_windows` to run `dart pub get --offline`, `dart format --output=none --set-exit-if-changed test`, `dart analyze --fatal-infos`, and `dart run test/note_frequency_test.dart`.

## 0.1.0

- Added the initial note-to-frequency package.
- Added note parsing for natural notes plus single sharps and flats.
- Added equal-tempered frequency mapping anchored at `A4 = 440 Hz`.
- Added tests that lock down the shared parity vectors across language ports.
