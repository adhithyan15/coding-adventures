## 0.1.0

- Initial Dart lane of the intel8008-encoder identity: the five
  opcodes, capacity constants, and the MVI/JMP/CAL helpers with
  14-bit address masking.
- Tests mirror the reference suite (9 tests), add 9 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
