# Changelog

## Unreleased

- Migrated all six test suites off external `package:test` onto `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`).
- Added `tool/coverage_runner.dart` and `tool/node_runner.dart`, updated `tool/mutation_check.dart` to run VM and Node bootstrap tests, and updated `BUILD` and `BUILD_windows`.

## 0.1.0

- Implement the DT17 byte hashes, strict UTF-8 conveniences, strategy wrappers,
  and deterministic explicit-sample analysis helpers.
- Add VM and Node shared-fixture validation with exact JavaScript-safe integer
  arithmetic and source mutation controls.
