cd ../fuzz && dart pub get
cd ../pbt && dart pub get
cd ../constraint-core && dart pub get
cd ../lang-refined-types && dart pub get
cd ../interpreter-ir && dart pub get
cd ../drat-check && dart pub get
cd ../cdcl-sat && dart pub get
cd ../bit-blaster && dart pub get
cd ../constraint-instructions && dart pub get
cd ../constraint-engine && dart pub get
cd ../smt-lib-format && dart pub get
cd ../constraint-vm && dart pub get
cd ../lang-refinement-checker && dart pub get
cd ../iir-refinement-pass && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
