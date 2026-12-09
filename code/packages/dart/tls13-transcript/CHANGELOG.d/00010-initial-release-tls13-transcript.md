## 0.1.0

- Initial Dart lane of the tls13-transcript identity:
  fixed-memory dual-hash transcript state until suite
  selection, then one retained hash (promote after
  `dart-tls13-cipher-suite-policy`; unblocks the
  finished-transcript-binding chain).
- Tests mirror the reference suite (8 tests), add 5 edge
  tests, 2 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
