cd ../test-bootstrap && dart pub get
cd ../pbt && dart pub get
cd ../fuzz && dart pub get
cd ../knxnet-ip && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart run test/knxnet_ip_test.dart
dart run test/properties_test.dart
dart run test/fuzz_test.dart
dart run coverage:test_with_coverage --test=test/knxnet_ip_test.dart --out=coverage/knxnet_ip --branch-coverage --function-coverage
dart run coverage:test_with_coverage --test=test/properties_test.dart --out=coverage/properties --branch-coverage --function-coverage
dart run coverage:test_with_coverage --test=test/fuzz_test.dart --out=coverage/fuzz --branch-coverage --function-coverage
dart run coverage:format_coverage --lcov --check-ignore --package=. -i coverage -o coverage/lcov.info --fail-under=95
