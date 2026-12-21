# Changelog

## 0.1.0 (assurance epic #22223, slice A3: #22226)

- First version: `gen`, `record` and `check`, `votes.sh`, `receipts/abc-votes.txt`.
- A binary AIGER writer and a strict reader (`src/aiger.rs`); every file written is read back and simulated against the AIG
  it came from before it is hashed.
- 28 obligations of `ingot4-proofs/receipts/blocks.txt` (comb, step, reset, invariant base and step, under-invariant
  steps), each with a sabotage control: 56 AIGER files. `yosys-abc` 1.01: `iprove` and `dsat` agree with the in-repository
  solver on every file (28 unsat, 28 sat).
- `check` (CI, no ABC) fails on a stale hash, a changed verdict, any ABC/our disagreement, a reordered, missing or extra row
  and any byte difference.
