dart pub get
dart format --output=none --set-exit-if-changed lib test tool
dart analyze --fatal-infos
dart run test/combinational_test.dart
dart run test/gates_exhaustive_test.dart
dart run test/gates_test.dart
dart run test/hardening_test.dart
dart run test/sequential_test.dart
dart run coverage:test_with_coverage --test=tool/coverage_runner.dart --branch-coverage --function-coverage --fail-under=95
