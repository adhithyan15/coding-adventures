# Changelog — coding_adventures_two_layer_network

## [Unreleased]

### Changed

- Port test suite from external `package:test` onto internal
  `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`, TAP v14),
  eliminating external pub.dev dependencies.
- Update `BUILD` and add `BUILD_windows`, `.gitignore`, `README.md`, and
  `CHANGELOG.md`; remove tracked `pubspec.lock`.

## 0.1.0

- Initial pure Dart two-layer neural network primitives (`forward`,
  `trainOneEpoch`, `xorWarmStartParameters`).
