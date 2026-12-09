## 0.1.0

- Initial Dart lane of the mccarthy-lisp-vm identity: the
  interpreter over IIR modules (const/call/apply/branches)
  with the fourteen-variant error type and exact texts.
- Tests mirror the reference suite (34 tests), add 31 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
