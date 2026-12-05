## 0.1.0

- Initial Dart lane of the drat-check identity: the trusted
  forward-DRAT kernel (`checkDrat`, `checkDratWithLimit`,
  `checkDratWithLimits`) with its own strict DIMACS reader
  (`parseFormula`, `parseProof`), the two-watched-literal checker
  core (`Database`, `isRup`/`isRat`, `runCheck`, `Outcome`), and
  verbatim acceptance/rejection reports (`Accepted`, `Rejection`).
- Tests mirror the reference suite (all 20 tests: literal codes,
  integer strictness, formula/proof readers, RUP/RAT examples,
  work-budget behavior, facade verdicts), add 15 edge tests, 5
  seeded property tests over the in-lane `pbt` package, and a
  2,000-iteration campaign over the in-lane `fuzz` package; 100%
  line coverage and all callable functions (the lone miss is the
  synthetic `StepKind` enum constructor).
