cd ../pbt && dart pub get
cd ../test-bootstrap && dart pub get
cd ../document-ast && dart pub get
cd ../fuzz && dart pub get
cd ../gfm-parser && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
