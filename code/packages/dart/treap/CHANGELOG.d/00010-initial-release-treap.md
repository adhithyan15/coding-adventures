## 0.1.0

- Initial Dart lane of the treap identity: the persistent
  ordered set (`Treap` with insert, delete, search, split,
  merge, and order statistics; the ten free functions; exact
  rotations with strict and non-strict tie-breaks; the global
  xorshift priority generator; full `Debug` mirrors with
  normalized `f64` spellings), ported rung-for-rung with
  `Ord` as a `Comparable` bound.
- Tests mirror the reference suite (2 tests, plus 6 shape and
  value/Debug mirrors) and add 29 edge tests, 4 seeded
  property tests, a doc test, and a 600-iteration seeded fuzz
  campaign; 190/190 lines and 104/106 branches covered (2
  unreachable-by-proof rotation guards), 61/61 funcs.
  Twin drivers agree byte-for-byte with the Rust release on
  870 hostile op scripts (2030 trees: shapes, full Debugs,
  and all 11 query kinds, NaN/infinities included).
