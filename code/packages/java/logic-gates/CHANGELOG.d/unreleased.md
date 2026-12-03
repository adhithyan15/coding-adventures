## [Unreleased]

### Changed
- Migrated unit and exhaustive test suites from JUnit 5 to zero-dependency `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`) emitting TAP v14 output while preserving the 95% JaCoCo line coverage gate, and wired `java/test-bootstrap` in `BUILD`, `BUILD_windows`, and `settings.gradle.kts`.
