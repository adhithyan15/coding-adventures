cd ../fuzz && dart pub get
cd ../pbt && dart pub get
cd ../lang-runtime-core && dart pub get
cd ../dynval-runtime && dart pub get
cd ../constraint-core && dart pub get
cd ../lang-refined-types && dart pub get
cd ../interpreter-ir && dart pub get
cd ../mccarthy-lisp-vm && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
