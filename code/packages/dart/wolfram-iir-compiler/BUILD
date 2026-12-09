cd ../pbt && dart pub get
cd ../fuzz && dart pub get
cd ../wolfram-parser && dart pub get
cd ../interpreter-ir && dart pub get
cd ../symbolic-ir && dart pub get
cd ../dynval-runtime && dart pub get
cd ../wolfram-vm && dart pub get
cd ../wolfram-iir-compiler && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
