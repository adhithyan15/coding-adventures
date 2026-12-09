## 0.1.0

- Initial Dart lane of the mccarthy-lisp-iir-compiler identity:
  CST-walking McCarthy → IIR lowering with lambdas, labels,
  closures, capture analysis, and COND.
- Tests mirror the reference suite (42 unit + 21 cst-walk + 52
  e2e tests), add 25 edge tests, 4 seeded property tests over
  the in-lane `pbt` package, and a 2,000-iteration campaign
  over the in-lane `fuzz` package; 100% line coverage with all
  branches hit.
