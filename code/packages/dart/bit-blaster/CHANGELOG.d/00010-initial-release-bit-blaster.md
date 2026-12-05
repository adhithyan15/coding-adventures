## 0.1.0

- Initial Dart lane of the bit-blaster identity: and-inverter
  graphs (`Aig`, `Edge`, structural hashing, 64-way simulation),
  incremental Tseitin encoding (`Tseitin`, `ClauseSink` with solver
  and CNF adapters), and the QF_BV bit-vector operations (`BitVec`,
  arithmetic, shifts, comparisons, division, `ite`, extracts) over
  the cdcl-sat lane.
- Tests mirror the reference suite (14 unit tests, 22 integration
  tests incl. kernel-certified miters, plus the crate doc example),
  add 14 edge tests, 5 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane `fuzz`
  package; 100% line coverage.
