## UNRELEASED - 2026-12-26 - sim/llvm agrees with the Nib ledger by class

- `tests/nib_conformance/sim_llvm.rs` runs each run row's LLVM IR on
  `llvm-ir-machine` and compares by class with the committed `llvm` cell: 392
  rows agree (369 pass), 34 are load-rejected (#21475, #21476, #22212) and 4
  disagree (#21480). Every list and count is exact.
