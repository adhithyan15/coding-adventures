cd ../pbt && dart pub get
cd ../test-bootstrap && dart pub get
cd ../der-tlv && dart pub get
cd ../der-asn1 && dart pub get
cd ../fuzz && dart pub get
cd ../x509-directory-string && dart pub get
cd ../x509-name && dart pub get
cd ../x509-name-comparison && dart pub get
cd ../x509-name-value-policy && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
