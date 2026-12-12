# build-tool: deps=dart/test-bootstrap
dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart run test/der_tlv_test.dart
dart run coverage:test_with_coverage --test=test/der_tlv_test.dart --branch-coverage --function-coverage --fail-under=90
