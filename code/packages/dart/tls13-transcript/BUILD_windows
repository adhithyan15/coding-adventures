cd ../fuzz && dart pub get
cd ../pbt && dart pub get
cd ../test-bootstrap && dart pub get
cd ../sha256 && dart pub get
cd ../zeroize && dart pub get
cd ../sha384 && dart pub get
cd ../tls13-cipher-suite-policy && dart pub get
cd ../tls13-transcript && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
