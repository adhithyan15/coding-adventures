## 0.1.0

- Initial Dart lane of the logic-core identity: `Term` (atoms, exact
  numbers, strings, variables, compounds), `LogicVar`, `Substitution`,
  and first-order `unify` with the occurs-check, over the in-lane
  `bignum-core` decimals.
- Tests mirror the reference suite (all 18 tests) and add the float
  display battery, pairwise error/value checks, seeded property tests,
  and a hostile fuzz campaign; 100% line and function coverage.
