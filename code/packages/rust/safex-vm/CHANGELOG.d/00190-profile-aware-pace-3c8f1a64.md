### Fixed

- The hostile suite's pace watch failed under plain `cargo test` (opt-level 0):
  its budgets were calibrated at opt-level 2. A `std`-only `build.rs` now tells
  the suite how it was built, and an unoptimised build is allowed eight times
  as long. The BUILD profile's allowance is unchanged.
- `split` and `replace` that end in `OutputBytes` are now paced by what the
  same searches charge, not as zero units held to the two-second floor alone.
- The suite, the README and SAFEX21 no longer say pace covers every matching
  call. `compile`, the 21-budget sweep, the all-maximum `replace` and
  `forgetful()` are not paced.
