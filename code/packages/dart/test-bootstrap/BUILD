# needs-toolchain: python
dart pub get
dart test
dart format --output=none --set-exit-if-changed lib bin test
dart analyze --fatal-infos
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
dart run bin/self_corpus_runner.dart
python3 ../../../scripts/warrant_negctl.py -- dart run bin/self_corpus_runner.dart --sabotage always-pass
