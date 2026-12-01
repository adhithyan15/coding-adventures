# Changelog

## [Unreleased]

- Migrated unit tests from JUnit 5 to `java/test-bootstrap` (`com.codingadventures:test-bootstrap:0.5.0`) emitting TAP v14 via `L0Runner`, removing external test dependencies for offline builds.
- Added `BUILD_windows` for Windows parity.

## 0.1.0

- Added the initial note-to-frequency package.
- Added note parsing for natural notes plus single sharps and flats.
- Added equal-tempered frequency mapping anchored at `A4 = 440 Hz`.
- Added tests that lock down the shared parity vectors across language ports.
