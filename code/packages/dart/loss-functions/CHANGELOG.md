# Changelog

## Unreleased

- Migrated `test/loss_functions_test.dart` off external `package:test` onto `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`).
- Updated `BUILD`, `BUILD_windows`, and `README.md` to run `dart pub get --offline`, `dart analyze --fatal-infos`, and `dart run test/loss_functions_test.dart`.

## 0.1.0 - 2026-08-02

- Add Dart implementations of MSE, MAE, binary cross-entropy, and categorical
  cross-entropy.
- Add analytical derivatives and cross-entropy stability clamping.
