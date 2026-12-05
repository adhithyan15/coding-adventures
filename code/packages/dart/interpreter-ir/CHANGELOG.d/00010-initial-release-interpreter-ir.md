## 0.1.0

- Initial Dart lane of the interpreter-ir identity: operands
  and instructions with profiling, functions with inferred
  tiers, feedback slots, source locations, exports/imports,
  opcode predicates, the standard op registry with name rules,
  module validation with string ceilings, trap kinds, and the
  versioned binary serialiser with verbatim errors.
- Tests mirror the full reference suite (149 tests), add 32 edge
  tests, 5 seeded property tests over the in-lane `pbt`
  package, and a 2,000-iteration campaign over the in-lane
  `fuzz` package; 100% line, branch, and function coverage.
