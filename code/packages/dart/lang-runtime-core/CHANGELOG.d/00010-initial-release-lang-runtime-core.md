## 0.1.0

- Initial Dart lane of the lang-runtime-core identity: the
  language binding contract, intern/cache/deopt/visitor
  infrastructure, heap headers, and shared dispatch errors.
- Tests mirror the portable reference suite (62 tests), add
  19 edge tests, 5 seeded property tests over the in-lane
  `pbt` package, and a 2,000-iteration campaign over the
  in-lane `fuzz` package; 100% line coverage with all
  branches hit.
