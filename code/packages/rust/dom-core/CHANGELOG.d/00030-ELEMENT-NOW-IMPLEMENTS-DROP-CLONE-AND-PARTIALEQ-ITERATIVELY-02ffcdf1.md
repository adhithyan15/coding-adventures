- `Element` now implements `Drop`, `Clone` and `PartialEq` iteratively, and
  `Debug` prints the derived format only to `MAX_DEBUG_DEPTH` (128) levels, so
  no whole-tree operation recurses once per level of nesting (BR04 audit,
  #22451). Before this, a 200,000-level element chain aborted the process with
  a stack overflow on drop or clone (CWE-674). Because `Element` implements
  `Drop`, a caller can no longer move a field out of an owned `Element` by
  destructuring it; use `std::mem::take`. Added the claim-by-claim API suite
  (`tests/api_test.rs`) and the hostile-shape suite (`tests/deep_tree_test.rs`).
