- Added tests for gaps a mutation review found: the `Debug` elision marker on
  an empty element at the limit, linear scaling with width and depth (8x the
  input, bound 32, with a quadratic negative control, in
  `tests/scaling_test.rs`), and escaping of control and bidi characters in
  `{:?}` (VER15a rust.cwe-674, cwe-400, cwe-407, cwe-117).
