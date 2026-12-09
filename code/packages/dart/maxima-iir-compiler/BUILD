cd ../fuzz && dart pub get
cd ../pbt && dart pub get
cd ../lang-runtime-core && dart pub get
cd ../dynval-runtime && dart pub get
cd ../constraint-core && dart pub get
cd ../lang-refined-types && dart pub get
cd ../interpreter-ir && dart pub get
cd ../test-bootstrap && dart pub get
cd ../grammar-tools && dart pub get
cd ../directed-graph && dart pub get
cd ../state-machine && dart pub get
cd ../lexer && dart pub get
cd ../macsyma-lexer && dart pub get
cd ../parser && dart pub get
cd ../macsyma-parser && dart pub get
cd ../macsyma-vm && dart pub get
cd ../symbolic-ir && dart pub get
cd ../macsyma-iir-compiler && dart pub get
cd ../maxima-iir-compiler && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
