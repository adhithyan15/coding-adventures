dart pub get --offline
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart run test/trie_test.dart
dart run coverage:test_with_coverage --test=test/trie_test.dart --branch-coverage --function-coverage --fail-under=90
