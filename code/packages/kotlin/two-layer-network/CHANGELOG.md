# Changelog — kotlin/two-layer-network

## [Unreleased]

### Changed
- Migrated unit tests off `kotlin.test` onto internal `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `expect`, TAP v14 output) and updated `BUILD` with the shared `jvm-test-bootstrap.lock`.
- Added `BUILD_windows`, `.gitignore`, `README.md`, and `CHANGELOG.md`.

## [0.1.0]

### Added
- Initial pure-Kotlin two-layer neural network (`forward`, `trainOneEpoch`, `xorWarmStartParameters`, `ActivationName`).
