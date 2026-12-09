cd ../pbt && dart pub get
cd ../fuzz && dart pub get
cd ../intel-4004-assembler && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
