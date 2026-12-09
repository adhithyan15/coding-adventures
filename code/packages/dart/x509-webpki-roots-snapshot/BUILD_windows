cd ../fuzz && dart pub get
cd ../pbt && dart pub get
cd ../test-bootstrap && dart pub get
cd ../sha256 && dart pub get
cd ../x509-webpki-roots-snapshot && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
