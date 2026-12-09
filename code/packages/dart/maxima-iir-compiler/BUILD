cd ../pbt && dart pub get
cd ../fuzz && dart pub get
cd ../interpreter-ir && dart pub get
cd ../macsyma-iir-compiler && dart pub get
cd ../dynval-runtime && dart pub get
cd ../macsyma-vm && dart pub get
cd ../maxima-iir-compiler && dart pub get
dart format --output=none --set-exit-if-changed lib test
dart analyze --fatal-infos
dart test
# No coverage gate: this lane is a pure re-export with zero executable
# lines, so coverage collection is vacuous (empty report). The
# re-export contract is verified by the test suite (entry-point and
# error identity, equivalence property, divergence fuzz) and the
# 2x1000 differential against the Rust reference instead.
