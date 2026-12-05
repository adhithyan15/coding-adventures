## 0.1.0

- Initial Dart lane of the constraint-engine identity: the
  engine entry point with SAT (CDCL), LIA (interval
  propagation plus elimination), and certified QF_BV
  (bit-blasting with DRAT proofs) tactics, with verbatim
  `Unknown` reasons and `Debug`-exact diagnostics.
- Tests mirror the full reference suite (107 tests, 1 skipped
  exactly like the reference `#[ignore]`), add 55 edge tests,
  5 seeded property tests over the in-lane `pbt` package, and
  a 2,000-iteration campaign over the in-lane `fuzz` package;
  100% line, branch, and function coverage (three documented
  exclusions: two budget-exhaustion arms provable only with
  minutes of solving, one unreachable zero guard).
