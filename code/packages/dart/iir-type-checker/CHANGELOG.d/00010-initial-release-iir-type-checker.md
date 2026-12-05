## 0.1.0

- Initial Dart lane of the iir-type-checker identity:
  three-way typing tiers with exact percent displays,
  annotation validation (invalid hints, operand mismatches,
  non-bool branch conditions), fixed-point SSA type
  inference, and the combined infer-and-check pipeline.
- Tests mirror the full reference suite (43 tests), add 34
  edge tests, 5 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage with all branches hit.
