# Changelog

## [Unreleased]

### Changed

- Migrated test suite from JUnit 5 to zero-dependency `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`) emitting TAP v14 output.
- Wired `java/test-bootstrap` in `BUILD`, `BUILD_windows`, and `settings.gradle.kts`.

## 0.1.0

- Add initial Java `directed-graph` package
- Implement directed and labeled directed graphs with traversal utilities
- Reuse shared traversal helpers from the Java `graph` package
