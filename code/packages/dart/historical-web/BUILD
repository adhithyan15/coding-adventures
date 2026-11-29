# build-tool: deps = dart/pbt,dart/fuzz
cd ../pbt && dart pub get
cd ../fuzz && dart pub get
cd ../historical-web && dart pub get
dart test
dart format --output=none --set-exit-if-changed lib test bin
dart analyze --fatal-infos
dart run coverage:test_with_coverage --fail-under=95
