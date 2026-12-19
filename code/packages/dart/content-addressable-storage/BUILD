cd ../sha256 && dart pub get
cd ../content-addressable-storage && dart pub get
dart test
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
