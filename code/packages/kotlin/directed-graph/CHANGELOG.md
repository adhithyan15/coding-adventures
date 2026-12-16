# Changelog

## [Unreleased]

### Changed

- Migrated tests from kotlin.test/JUnit 5 to `kotlin/test-bootstrap` (L0 runner via `runTests`); wired `BUILD`/`BUILD_windows`/`settings.gradle.kts`.

## 0.1.0

- Add initial Kotlin `directed-graph` package
- Implement directed and labeled directed graphs with traversal utilities
- Reuse shared traversal helpers from the Kotlin `graph` package
