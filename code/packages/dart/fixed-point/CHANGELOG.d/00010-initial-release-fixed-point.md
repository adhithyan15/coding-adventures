## 0.1.0

- Initial Dart lane of the fixed-point identity:
  deterministic Q16.16 arithmetic with exact, saturating,
  and conversion operations under four rounding modes.
- Tests replay the versioned 39-vector JSON corpus with an
  independent oracle (3 tests), add 8 edge tests, 3 seeded
  property tests over the in-lane `pbt` package, and a
  2,000-iteration campaign over the in-lane `fuzz` package;
  100% line coverage with all branches hit.
