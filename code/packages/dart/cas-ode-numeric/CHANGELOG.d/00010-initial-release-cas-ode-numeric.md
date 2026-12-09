## 0.1.0

- Initial Dart lane of the cas-ode-numeric identity: the
  fixed-step RK4 solver, numeric-literal reader, default
  state names, and the four-variant error type.
- Tests mirror the reference suite (10 tests), add 11 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
