cd ../fuzz && dart pub get
cd ../pbt && dart pub get
cd ../tls13-cipher-suite-policy && dart pub get
cd ../tls13-cipher-suite-offer && dart pub get
cd ../tls13-extension-block && dart pub get
cd ../tls13-client-hello-message && dart pub get
cd ../tls13-extension-context-policy && dart pub get
cd ../tls13-server-hello-message && dart pub get
cd ../tls13-named-group-policy && dart pub get
cd ../tls13-key-share && dart pub get
cd ../tls13-supported-groups && dart pub get
cd ../tls13-key-share-retry && dart pub get
cd ../tls13-server-hello-selection && dart pub get
cd ../tls13-supported-versions && dart pub get
cd ../tls13-server-hello-version-selection && dart pub get
cd ../tls13-server-hello-retry-selection && dart pub get
cd ../test-bootstrap && dart pub get
cd ../sha256 && dart pub get
cd ../zeroize && dart pub get
cd ../sha384 && dart pub get
cd ../tls13-transcript && dart pub get
cd ../tls13-retry-transcript-binding && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
