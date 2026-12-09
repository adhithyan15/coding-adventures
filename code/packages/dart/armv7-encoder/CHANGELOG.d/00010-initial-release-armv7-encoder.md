## 0.1.0

- Initial Dart lane of the armv7-encoder identity: the `BX
  LR`/`BKPT` words, both `MOV` bases, capacity constants, and
  the two masking encode helpers.
- Tests mirror the reference suite (8 tests), add 9 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
