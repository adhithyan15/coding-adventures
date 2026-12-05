## [Unreleased]

### Changed

- Migrated unit and corpus conformance tests off JUnit 5 onto internal `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14 output) with offline Gradle build and shared lock in `BUILD`.
