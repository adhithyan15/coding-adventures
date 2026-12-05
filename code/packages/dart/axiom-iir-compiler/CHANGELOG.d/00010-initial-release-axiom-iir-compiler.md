## 0.1.0

- Initial Dart lane of the axiom-iir-compiler identity: v0
  lowering of Axiom expressions to IIR with the exact error
  vocabulary.
- Tests mirror the reference suite (30 tests), port the 19
  oracle entries plus 9 printer pins, add 25 edge tests, 3
  seeded property tests over the in-lane `pbt` package, and a
  2,000-iteration campaign over the in-lane `fuzz` package;
  100% line coverage with all branches hit.
