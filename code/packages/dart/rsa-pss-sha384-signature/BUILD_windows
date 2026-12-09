cd ../pbt && dart pub get
cd ../test-bootstrap && dart pub get
cd ../der-tlv && dart pub get
cd ../der-asn1 && dart pub get
cd ../fuzz && dart pub get
cd ../rsa-pss-encoded-message-layout && dart pub get
cd ../zeroize && dart pub get
cd ../sha384 && dart pub get
cd ../rsa-pss-mgf1-sha384 && dart pub get
cd ../rsa-pss-sha384 && dart pub get
cd ../bignum-core && dart pub get
cd ../x509-algorithm-identifier && dart pub get
cd ../x509-subject-public-key-info && dart pub get
cd ../x509-rsa-public-key && dart pub get
cd ../rsa-public-operation && dart pub get
cd ../rsa-pss-sha384-signature && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
