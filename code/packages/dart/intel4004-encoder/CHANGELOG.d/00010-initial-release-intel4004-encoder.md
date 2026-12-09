## 0.1.0

- Initial Dart lane of the intel4004-encoder identity: ten
  opcodes, the halt loop, capacity constants, and ten
  masking encode helpers across every opcode family.
- Tests mirror the reference suite (11 tests), add 14 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
