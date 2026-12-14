cd ../fuzz && dart pub get
cd ../pbt && dart pub get
cd ../test-bootstrap && dart pub get
cd ../wasm-leb128 && dart pub get
cd ../wasm-types && dart pub get
cd ../wasm-opcodes && dart pub get
cd ../wasm-module-parser && dart pub get
cd ../wasm-wast-parser && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart run test/coverage_test.dart
dart run test/encoding_sweep_test.dart
dart run test/errors_test.dart
dart run test/fuzz_test.dart
dart run test/module_test.dart
dart run test/numeric_test.dart
dart run test/properties_test.dart
dart run test/script_test.dart
dart run test/tokenizer_test.dart
dart run coverage:test_with_coverage --test=test/coverage_test.dart --out=coverage/coverage --branch-coverage --function-coverage
dart run coverage:test_with_coverage --test=test/encoding_sweep_test.dart --out=coverage/encoding_sweep --branch-coverage --function-coverage
dart run coverage:test_with_coverage --test=test/errors_test.dart --out=coverage/errors --branch-coverage --function-coverage
dart run coverage:test_with_coverage --test=test/fuzz_test.dart --out=coverage/fuzz --branch-coverage --function-coverage
dart run coverage:test_with_coverage --test=test/module_test.dart --out=coverage/module --branch-coverage --function-coverage
dart run coverage:test_with_coverage --test=test/numeric_test.dart --out=coverage/numeric --branch-coverage --function-coverage
dart run coverage:test_with_coverage --test=test/properties_test.dart --out=coverage/properties --branch-coverage --function-coverage
dart run coverage:test_with_coverage --test=test/script_test.dart --out=coverage/script --branch-coverage --function-coverage
dart run coverage:test_with_coverage --test=test/tokenizer_test.dart --out=coverage/tokenizer --branch-coverage --function-coverage
dart run coverage:format_coverage --lcov --check-ignore --package=. -i coverage -o coverage/lcov.info --fail-under=95
