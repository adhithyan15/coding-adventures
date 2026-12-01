# build-tool: deps=dart/test-bootstrap
dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart run test/binary_tree_test.dart
