# build-tool: deps=dart/test-bootstrap
dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart run test/atbash_cipher_test.dart
dart run test/generated_classical_cipher_fixture_test.dart
dart run coverage:test_with_coverage --test=test/atbash_cipher_test.dart --branch-coverage --function-coverage --fail-under=90
