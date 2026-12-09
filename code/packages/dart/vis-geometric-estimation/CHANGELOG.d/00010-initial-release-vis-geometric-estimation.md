## 0.1.0

- Initial Dart lane of the vis-geometric-estimation identity:
  exact affine and DLT-homography estimation over the matrix
  lane's solver, with the two-variant error type.
- Tests mirror the reference suite (12 tests), add 10 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
