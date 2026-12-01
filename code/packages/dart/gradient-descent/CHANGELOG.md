# Changelog

## [Unreleased]

### Changed

- Migrate test suite off `package:test` onto `coding_adventures_test_bootstrap`
  (`dart run test/gradient_descent_test.dart`).

## 0.1.0

- Initial Dart port of ML02 `sgd` with unfused IEEE-754 binary64 updates,
  deterministic validation precedence, a 1,048,576-element pre-allocation
  ceiling, non-finite input and overflow refusal, and payload-blind errors.
