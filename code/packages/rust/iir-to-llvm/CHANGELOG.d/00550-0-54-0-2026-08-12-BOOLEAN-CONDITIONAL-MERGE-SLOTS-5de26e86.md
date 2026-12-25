## 0.54.0 - 2026-08-12 - boolean conditional merge slots

- `mov : bool` now propagates a comparison source's sidecar `i1` value, and a
  promoted boolean destination stores that value into its `i1` slot. This fixes
  invalid `store i1 <zext-i64>` IR for branch-selected boolean expressions,
  including conditional predicates inside ALGOL `for ... while` loops.

