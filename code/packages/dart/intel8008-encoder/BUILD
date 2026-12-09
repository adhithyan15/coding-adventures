cd ../pbt && dart pub get
cd ../fuzz && dart pub get
cd ../intel8008-encoder && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
