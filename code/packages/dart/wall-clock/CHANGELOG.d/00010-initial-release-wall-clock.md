## 0.1.0

- Initial Dart lane of the wall-clock identity: the `Instant`
  epoch-seconds type, the `Clock` interface, fixed/advancing
  deterministic clocks, and the host-reading system clock.
- Tests mirror the reference suite (8 tests), add 11 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
