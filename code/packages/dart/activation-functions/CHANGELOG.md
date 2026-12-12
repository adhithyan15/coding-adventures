# Changelog — coding_adventures_activation_functions

## [Unreleased]

### Changed

- Port test suite from external `package:test` onto internal
  `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`, TAP v14),
  eliminating all external pub.dev dependencies.
- Update `BUILD` and add `BUILD_windows` to run `dart pub get --offline`,
  `dart format --output=none --set-exit-if-changed lib test`,
  `dart analyze --fatal-infos`, and `dart run test/activation_functions_test.dart`.

## 0.1.0 — 2026-07-11

### Added

- Initial release: pure-Dart port of the `activation-functions` reference
  package.
- Activations with matching derivatives: `linear`/`linearDerivative`,
  `sigmoid`/`sigmoidDerivative`, `relu`/`reluDerivative`,
  `leakyRelu`/`leakyReluDerivative`, `tanh`/`tanhDerivative`,
  `softplus`/`softplusDerivative`, plus the `leakyReluSlope` constant.
- Numerically stable `tanh` and `log1p` (absent from `dart:math`) and overflow
  guards on `sigmoid`/`softplus`, matching the Rust `f64` semantics.
- 17 unit tests asserting the crate's reference values, extreme-value
  saturation, and a tanh sweep against the exponential definition.
