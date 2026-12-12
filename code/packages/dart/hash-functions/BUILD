dart pub get
dart run tool/generate_fixture_snapshot.dart
dart format --output=none --set-exit-if-changed lib test tool
dart analyze --fatal-infos
dart run test/fixture_snapshot_integrity_test.dart
dart run test/fixture_snapshot_node_test.dart
dart run test/property_mutation_test.dart
dart run test/public_api_conformance_test.dart
dart run test/snapshot_codec_test.dart
dart run test/snapshot_generator_test.dart
dart run coverage:test_with_coverage --test=tool/coverage_runner.dart --out=.dart_tool/coverage --branch-coverage
dart run tool/check_coverage.dart --lcov=.dart_tool/coverage/lcov.info
dart compile js -o .dart_tool/node_tests.js tool/node_runner.dart
node .dart_tool/node_tests.js
dart run tool/mutation_check.dart
