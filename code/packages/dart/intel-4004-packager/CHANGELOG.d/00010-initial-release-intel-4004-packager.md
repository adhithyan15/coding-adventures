## 0.1.0

- Initial Dart lane of the intel-4004-packager identity:
  Intel HEX encode and gap-filling decode for 4004
  binaries.
- Tests mirror the reference suite (1 test), add 13 edge
  tests, 4 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
