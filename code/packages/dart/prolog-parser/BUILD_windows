cd ../fuzz && dart pub get
cd ../pbt && dart pub get
cd ../test-bootstrap && dart pub get
cd ../grammar-tools && dart pub get
cd ../directed-graph && dart pub get
cd ../state-machine && dart pub get
cd ../lexer && dart pub get
cd ../bignum-core && dart pub get
cd ../logic-core && dart pub get
cd ../parser && dart pub get
cd ../prolog-lexer && dart pub get
cd ../prolog-parser && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
