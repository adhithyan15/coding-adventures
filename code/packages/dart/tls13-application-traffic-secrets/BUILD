cd ../fuzz && dart pub get
cd ../pbt && dart pub get
cd ../blake2b && dart pub get
cd ../ct-compare && dart pub get
cd ../test-bootstrap && dart pub get
cd ../md5 && dart pub get
cd ../sha1 && dart pub get
cd ../sha256 && dart pub get
cd ../zeroize && dart pub get
cd ../sha384 && dart pub get
cd ../sha512 && dart pub get
cd ../hmac && dart pub get
cd ../hkdf && dart pub get
cd ../tls13-cipher-suite-policy && dart pub get
cd ../tls13-hkdf-label && dart pub get
cd ../tls13-key-schedule && dart pub get
cd ../tls13-transcript && dart pub get
cd ../tls13-application-traffic-secrets && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
