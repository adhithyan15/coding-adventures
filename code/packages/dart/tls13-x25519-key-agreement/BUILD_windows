cd ../fuzz && dart pub get
cd ../pbt && dart pub get
cd ../tls13-named-group-policy && dart pub get
cd ../x25519 && dart pub get
cd ../zeroize && dart pub get
cd ../tls13-x25519-key-agreement && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
