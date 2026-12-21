# Changelog

## 0.1.0

GPU00 slice G1-09 (#21672): the Ingot-G1 chip client of the hardware-proof engine.

- Obligations P1 (lane ALU), P2 (decoder), P3 (lane step against `lane_step`), P4 (mask rules M1 to
  M4), P6b (the three pieces of `ig1_lead`) and P8 (reset of the 229-flop chip, and the pins of its
  reset image), as `receipts/blocks.txt` and `receipts/top.txt`; the evidence manifest
  `evidence/hw-claims.json` (15 claim rows).
- `src/cutnet.rs`: cut a flat netlist at chosen nets, used for the `ig1_lead` pieces and the
  tied-off reset image.
- `src/sabotage.rs`: the named sabotages of GPU00 section 7.2; `tests/sabotage.rs` requires each to
  be rejected with a replaying counterexample, and documents two mask faults that are equivalent
  mutants in the decoded pipeline.
- P10 (hostile ROM) as `tests/hostile.rs` (rung `tested`).
- Every G1 module is emitted as sequential in the evidence manifest (the reader's
  combinational list names only Ingot-4 blocks); the combinational rows list three assumption ids
  they do not rest on, which is the safe direction.
