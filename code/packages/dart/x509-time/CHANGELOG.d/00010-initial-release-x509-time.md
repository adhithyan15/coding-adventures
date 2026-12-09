## 0.1.0

- Initial Dart lane of the x509-time identity: exact RFC
  5280 UTCTime/GeneralizedTime decoding with the 1950/2050
  tag-selection rule, Gregorian calendar, and ten
  payload-free errors.
- Tests mirror the reference suite (12 tests), add 13 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
