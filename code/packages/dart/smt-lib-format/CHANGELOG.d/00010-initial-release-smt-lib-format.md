## 0.1.0

- Initial Dart lane of the smt-lib-format identity: the strict
  SMT-LIB v2 reader (commands, sorts, terms with verbatim
  errors, depth cap) and writer (one command per line) over
  constraint-instructions programs, with documented `Iff`,
  rational, and `BitVec` divergences bridged.
- Tests mirror the reference suite (44 tests, 2 skipped as
  unrepresentable input), add 42 edge tests, 5 seeded property
  tests over the in-lane `pbt` package, and a 2,000-iteration
  campaign over the in-lane `fuzz` package; 100% line, branch,
  and function coverage.
