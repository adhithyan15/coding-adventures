## 0.1.0

- Initial Dart lane of the macsyma-iir-compiler identity: v0
  lowering of Macsyma worksheets to IIR with the exact error
  vocabulary.
- Tests mirror the reference suite (31 tests), port the 21
  oracle entries, add 71 edge tests, 4 seeded property tests
  over the in-lane `pbt` package, and a 2,000-iteration campaign
  over the in-lane `fuzz` package; 100% line coverage with all
  branches hit.
