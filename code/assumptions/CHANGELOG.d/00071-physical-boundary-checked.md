## Unreleased (proposal only)

### Changed
- `ingot4-ids.proposed.json`: the statements and discharge plans of `gate.single-clock-domain` and
  `gate.reset.async-controls-state-independent` now say what is checked per netlist (A5, #22228: `hw_proof::boundary`,
  `ingot4-proofs/receipts/boundary.txt`, structural-checked) and what stays assumed. The asynchronous-control rule is exact: each R/S
  pin is the reset input itself, a constant, or a chain of single-input BUF/NOT cells ending at one of those (a reconvergent
  function such as `AND(rst, NOT rst)` is refused). `gate.rom.latency-zero` records the demo board protocol (the board drives `clk`
  after presenting the byte) in its statement, and that it also assumes the hand-written wrapper (not in this repository) passes
  `rom_addr`/`rom_data` through unregistered. It stays a floor with `discharge_plan: null`; no firmware enforces it yet.
- New proposal entry `tcb.hw-proof.boundary-check-correct` (`trust`, `assumed`, bucket c, not a floor): the boundary rows are
  structural-checked, meaning a total deterministic decision by our own uncertified checker with no certificate and no independent
  checker. Its discharge plan is an independent second implementation or a Yosys/ABC vote.
- `PROPOSED-ingot4-hardware-ids.md`: an addendum with the table of what each of the three ids rests on.

### Unchanged
- `catalogue-v1.json`, `buckets-v1.json`, `evidence-kinds.json` and `non-claims.json` are byte-identical. Every proposal
  entry is still `assumed` or `floor`; none is `discharged`.
