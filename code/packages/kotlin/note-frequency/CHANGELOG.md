# Changelog

## [Unreleased]

### Changed

- Migrated the test suite off JUnit 5 and `kotlin.test` onto `kotlin/test-bootstrap` (TF01g Level 0 runner + TAP v14 output).
- Added `BUILD_windows` for Windows CI build-front parity.

## 0.1.0

- Added the initial note-to-frequency package.
- Added note parsing for natural notes plus single sharps and flats.
- Added equal-tempered frequency mapping anchored at `A4 = 440 Hz`.
- Added tests that lock down the shared parity vectors across language ports.
