## Unreleased

- Migrated all five test suites (`combinational_test.dart`, `gates_exhaustive_test.dart`, `gates_test.dart`, `hardening_test.dart`, `sequential_test.dart`) off external `package:test` onto `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`).
- Added `tool/coverage_runner.dart` for `coverage:test_with_coverage`, `.gitignore`, and `BUILD_windows`, and updated `BUILD` and `README.md`.
- Removed tracked `pubspec.lock`.
