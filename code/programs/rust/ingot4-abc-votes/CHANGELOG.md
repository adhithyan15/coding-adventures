# Changelog

## 0.1.1 (assurance epic #22223, slice A3 review round 2)

- The export guard is exact: `aiger::verify` compares every decoded gate with the operand pair of the AIG node it was
  written from and every gate's simulated value with that node's value, not only the single output (a miter's output is 0
  on every input, so the old comparison compared 0 with 0). A test plants output-preserving slips in the decoder miter
  and requires each to be refused.
- `receipt::parse` validates the tool line with the banner grammar; `check`'s success line says what the committed
  receipt records; the wording of what `check` shows no longer claims more than it does.
- `check` re-runs the control search and requires the receipt's control to be the first sabotage it finds.
- `aiger::parse` refuses hostile headers (capacity and sum overflow, a leading `+`, a gate count beyond the file or 32
  bits).
- `control_vote` skips only "no verdict" and `obligation_aigs` refusals; an export that does not round-trip is an error.
- `record` requires each log to echo the command line for its own file and engine.
- `votes.sh`: POSIX-only directory check (fails loudly), and ABC runs from an empty directory so no `abc.rc` is sourced.
- The committed receipt is byte-identical (rerun with `yosys-abc` 1.01: 56 votes agree).

## 0.1.0 (assurance epic #22223, slice A3: #22226)

- First version: `gen`, `record` and `check`, `votes.sh`, `receipts/abc-votes.txt`.
- A binary AIGER writer and a strict reader (`src/aiger.rs`); every file written is read back and simulated against the AIG
  it came from before it is hashed.
- 28 obligations of `ingot4-proofs/receipts/blocks.txt` (comb, step, reset, invariant base and step, under-invariant
  steps), each with a sabotage control: 56 AIGER files. `yosys-abc` 1.01: `iprove` and `dsat` agree with the in-repository
  solver on every file (28 unsat, 28 sat).
- `check` (CI, no ABC) fails on a stale hash, a changed verdict, any ABC/our disagreement, a reordered, missing or extra row
  and any byte difference.
