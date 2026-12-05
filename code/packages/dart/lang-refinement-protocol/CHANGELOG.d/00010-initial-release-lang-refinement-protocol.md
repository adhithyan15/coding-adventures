## 0.1.0

- Initial Dart lane of the lang-refinement-protocol identity:
  the generic three-method bridge, call-site obligation
  checking in lenient and strict modes with exact
  diagnostics, and true/false-branch narrowing with
  negation.
- Tests mirror the full reference suite (14 tests, including
  the mock bridge), add 10 edge tests, 5 seeded property
  tests over the in-lane `pbt` package, and a 2,000-iteration
  campaign over the in-lane `fuzz` package; 100% line
  coverage with all branches hit.
