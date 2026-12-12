# Changelog — kotlin/single-layer-network

## [Unreleased]

### Changed
- Migrated unit tests off `kotlin.test` / JUnit 5 onto internal `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14 output) with shared `.build-locks/jvm-test-bootstrap.lock` in `BUILD`.
- Added `BUILD_windows`, `.gitignore`, `README.md`, and `CHANGELOG.md`.
