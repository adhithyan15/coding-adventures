### Added

- `rust/warrant-machine` is a repository input consumer of
  `code/specs/hardware/ingot4-isa.warrant` and `.receipt`, so an edit to either file alone
  selects the crate that re-derives the receipt. Selecting `rust/warrant-bitblast` did not:
  input consumers bring their prerequisites, not their dependents.
