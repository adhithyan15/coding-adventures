## 0.1.0

- Initial Dart lane of the iir-refinement-pass identity:
  constant-propagation maps with eviction, call-site and
  return-site obligation checking in lenient and strict modes,
  and compile errors with counter-examples in the exact
  `error[E0042]` display format.
- Tests mirror the full reference suite (32 tests), add 16 edge
  tests, 5 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
