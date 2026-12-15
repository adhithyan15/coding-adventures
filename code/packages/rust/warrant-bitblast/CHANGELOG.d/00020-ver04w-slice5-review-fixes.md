# Slice 5 review fixes

- `to_bits<N>(x)` accepts only an unsuffixed integer literal (optionally negated and
  parenthesised); suffixed literals are W0812. The old `Fixed` arm negated in `i128`
  while the evaluator wraps, so `to_bits<16>(-(-128i8))` gave 128 against 65408.
- `lower` builds a model table once and caches signatures (was a scan per call).
- Tests: recursion and a 65-model chain stopped by the depth counter at default limits;
  random models now call helper models; a control that a default-body mutant is seen
  only through the primitives wrapper; typed-literal rows; the vacuous signature test
  now asserts the front end accepts its input; the fan-out bound is 2 s.
- BUILD: tarpaulin with `--timeout 900 --fail-under 95`, scoped to this crate's `src/`;
  a `cargo tree` line pins that `hw-proof` is never a dependency.
