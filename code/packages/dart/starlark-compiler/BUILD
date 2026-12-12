dart pub get --offline
dart format --output=none --set-exit-if-changed lib test tool
dart analyze --fatal-infos
dart run test/starlark_compiler_test.dart
dart run test/starlark_compiler_conformance_test.dart
dart run coverage:test_with_coverage --test=tool/coverage_runner.dart --branch-coverage --function-coverage --fail-under=95
