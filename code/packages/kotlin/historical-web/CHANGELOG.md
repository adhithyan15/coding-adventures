# Changelog — kotlin/historical-web

## [Unreleased]

### Changed

- Migrated tests from JUnit 5 / kotlin.test to test-bootstrap (L0 runner); wired BUILD, BUILD_windows and settings.gradle.kts.

### Added

- Added an independent Kotlin/JVM implementation of the HWEB00 HTTP/0.9
  in-memory byte codec and archived HTML Tags 1992 parser.
- Added typed error categories and byte/code-unit diagnostic offsets, plus a
  defensive flat HTML arena with immutable indexed access.
- Added package documentation comparing the archived grammar with XML and
  modern WHATWG-oriented HTML implementations.
