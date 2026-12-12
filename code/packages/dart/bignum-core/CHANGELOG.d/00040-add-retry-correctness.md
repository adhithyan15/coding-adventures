## 0.1.1

- Security review round 3: fixed silent wrong arithmetic in
  `BigDouble` addition/subtraction on narrow-window cancellation
  (e.g. `1106.0 - 1056.0` at 1 bit returned `0` instead of `50`).
  `add` now retries with a geometrically widening window until
  the rounding is provably determined (exact, directed, or
  tie-adjacency-checked), failing closed past an 8M-bit window
  budget. The reference shares the underlying false invariant;
  an upstream report is owed.
- New `test/float_add_differential_test.dart`: 3,000 randomized
  cases against an exact-rational oracle plus a 300-case
  hardware-`double` cross-check of the oracle itself.
