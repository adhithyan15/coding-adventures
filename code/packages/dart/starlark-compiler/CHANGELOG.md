# Changelog

## [Unreleased]

### Changed

- Port `test/starlark_compiler_test.dart` and
  `test/starlark_compiler_conformance_test.dart` from external `package:test`
  onto internal `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`,
  TAP v14).
- Add `tool/coverage_runner.dart` so `coverage:test_with_coverage` runs both
  test suites together against the 95% branch/function coverage gate.
- Update `BUILD` and `BUILD_windows` to run `dart pub get --offline`,
  `dart format --output=none --set-exit-if-changed lib test tool`,
  `dart analyze --fatal-infos`, both test scripts directly, and
  `coverage:test_with_coverage --test=tool/coverage_runner.dart`.

## 0.1.0

- Initial release of `coding_adventures_starlark_compiler`.
- Pure in-memory Dart implementation of the Starlark opcode provider and operator mappings.
- Complete support for 61 canonical opcodes, 12 categories, 34 operator mappings, and 195 byte holes.
- 100% compliance with Standing Rule #20 (centralized diagnostics, sealed exception hierarchy, payload blindness).
- STP01 conformance validation with 5-class security showcase, PRNG property tests, and mutation fuzzing.
