dart pub get --offline
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart run test/skip_list_test.dart
dart run coverage:test_with_coverage --test=test/skip_list_test.dart --branch-coverage --function-coverage --fail-under=95
