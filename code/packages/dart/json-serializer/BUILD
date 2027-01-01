cd ../grammar-tools && dart pub get
cd ../lexer && dart pub get
cd ../parser && dart pub get
cd ../json-lexer && dart pub get
cd ../json-parser && dart pub get
cd ../json-value && dart pub get
cd ../json-serializer && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
rm -rf coverage
