# Changelog — two-layer-network (Java)

## [Unreleased]

### Changed
- Port unit tests off JUnit 5 onto internal `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14), remove `mavenCentral()` for offline builds, and add `BUILD_windows`, `.gitignore`, and `README.md`.

## [0.1.0]

### Added
- Initial pure-Java two-layer neural network (`TwoLayerNetwork`) with `xorWarmStartParameters()`, `forward(...)`, and `trainOneEpoch(...)`.
