cd ../csv-parser && dart pub get
cd ../sql-execution-engine && dart pub get
cd ../sql-csv-source && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
rm -rf coverage
