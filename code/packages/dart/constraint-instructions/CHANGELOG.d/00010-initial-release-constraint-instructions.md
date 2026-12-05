## 0.1.0

- Initial Dart lane of the constraint-instructions identity: the
  12-opcode IR with mnemonics and display, validated programs
  (scope balance, identifier safety), and the round-trip-exact
  text serialiser/parser with verbatim errors.
- Tests mirror the reference suite (55 tests, 1 skipped as
  unrepresentable input), add 16 edge tests, 5 seeded property
  tests over the in-lane `pbt` package, and a 2,000-iteration
  campaign over the in-lane `fuzz` package; 100% line coverage.
