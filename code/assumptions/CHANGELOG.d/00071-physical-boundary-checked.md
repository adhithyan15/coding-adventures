## Unreleased (proposal only)

### Changed
- `ingot4-ids.proposed.json`: the statements and discharge plans of `gate.single-clock-domain` and
  `gate.reset.async-controls-state-independent` now say what is checked per netlist (A5, #22228: `hw_proof::boundary`,
  `ingot4-proofs/receipts/boundary.txt`, rung `checked`) and what stays assumed. `gate.rom.latency-zero` records the demo
  board protocol (the board drives `clk` after presenting the byte) as its documented condition. It is not discharged:
  no firmware enforces it yet.
- `PROPOSED-ingot4-hardware-ids.md`: an addendum with the table of what each of the three ids rests on.

### Unchanged
- `catalogue-v1.json`, `buckets-v1.json`, `evidence-kinds.json` and `non-claims.json` are byte-identical. Every proposal
  entry is still `assumed` or `floor`; none is `discharged`.
