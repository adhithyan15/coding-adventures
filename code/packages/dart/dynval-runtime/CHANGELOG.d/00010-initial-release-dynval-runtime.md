## 0.1.0

- Initial Dart lane of the dynval-runtime identity: tagged
  values with exact displays, leaking heap objects, global
  interning, the full builtin catalogue, the dyn ABI, and
  the concrete language binding.
- Tests mirror the portable reference suite (180 tests), add
  34 edge tests, 5 seeded property tests over the in-lane
  `pbt` package, and a 2,000-iteration campaign over the
  in-lane `fuzz` package; 100% line coverage with all
  branches hit.
