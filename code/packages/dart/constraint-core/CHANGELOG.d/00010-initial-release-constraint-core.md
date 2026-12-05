## 0.1.0

- Initial Dart lane of the constraint-core identity: the
  24-variant predicate AST with simplifying smart constructors,
  NNF/CNF/simplify/free-vars/depth passes, sorts, logics,
  theories, GCD-normalized rationals, and typed sort inference
  with verbatim errors.
- Tests mirror the reference suite (47 tests plus the doctest),
  add 26 edge tests, 6 seeded property tests over the in-lane
  `pbt` package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line coverage and all callable functions.
