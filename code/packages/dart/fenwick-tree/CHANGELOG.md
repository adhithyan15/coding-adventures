# Changelog

## Unreleased

- Migrate unit tests and `tool/mutation_check.dart` off `package:test` onto `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`, TAP v14 output).

## 0.1.0

- Add the DT06 Fenwick tree with linear construction, one-based signed sums,
  atomic updates, portable scalar and L1 bounds, and binary-lifting kth search.
- Add stable fixture error identifiers and explicit signed-frequency rejection.
- Consume all 19 shared cases, exhaust bounded signed-update and nonnegative
  kth domains against independent flat-array loops, and test focused numeric
  endpoints and power-of-two crossings.
- Add nine executed production mutation controls and native Dart BUILD fronts
  for Unix and Windows, plus the pure runtime capability declaration.
