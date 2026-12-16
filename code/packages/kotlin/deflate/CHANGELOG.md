# Changelog

## [Unreleased]

### Changed

- Migrated tests from kotlin.test/JUnit 5 to `kotlin/test-bootstrap` (L0 runner via `runTests`); wired `BUILD`/`BUILD_windows`/`settings.gradle.kts`.

## 0.1.0 - 2026-08-26

- Add interoperable fixed and dynamic raw-DEFLATE compression.
- Add strict stored/fixed/dynamic decompression with bomb limits and trailing-data rejection.
