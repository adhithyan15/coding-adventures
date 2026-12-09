cd ../fuzz && dart pub get
cd ../pbt && dart pub get
cd ../test-bootstrap && dart pub get
cd ../sha256 && dart pub get
cd ../correlation-vector && dart pub get
cd ../grammar-tools && dart pub get
cd ../javascript-tokens && dart pub get
cd ../javascript-ast && dart pub get
cd ../directed-graph && dart pub get
cd ../state-machine && dart pub get
cd ../lexer && dart pub get
cd ../javascript-lexer && dart pub get
cd ../parser && dart pub get
cd ../javascript-parser && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
