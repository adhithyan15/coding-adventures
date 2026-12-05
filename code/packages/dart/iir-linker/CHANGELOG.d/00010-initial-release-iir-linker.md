## 0.1.0

- Initial Dart lane of the iir-linker identity: import/export
  resolution with type checking, module/entry/reference
  validation, collision renaming with suffix fallback, and
  merging with full function-reference rewriting.
- Tests mirror the full runnable reference suite (54 tests),
  add 21 edge tests, 5 seeded property tests over the
  in-lane `pbt` package, and a 2,000-iteration campaign over
  the in-lane `fuzz` package; 100% line coverage with all
  branches hit.
