## 0.1.0

- Initial Dart lane of the form-urlencoded identity:
  bounded validation and serialization of ordered
  UTF-8 form fields into caller-owned storage.
- Tests mirror the reference suite (8 tests), add 14 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
