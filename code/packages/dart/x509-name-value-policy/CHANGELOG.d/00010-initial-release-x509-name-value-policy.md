## 0.1.0

- Initial Dart lane of the x509-name-value-policy identity:
  validated OID-to-rule binding with preflighted,
  fail-closed name comparison.
- Tests mirror the reference suite (9 tests), add 9 edge
  tests, 3 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
