cd ../fuzz && dart pub get
cd ../pbt && dart pub get
cd ../test-bootstrap && dart pub get
cd ../wasm-leb128 && dart pub get
cd ../wasm-types && dart pub get
cd ../wasm-opcodes && dart pub get
cd ../wasm-module-parser && dart pub get
cd ../wasm-wast-parser && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
