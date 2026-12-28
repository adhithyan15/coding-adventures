## Unreleased (proposal only)

### Changed
- `ingot4-ids.proposed.json`, `PROPOSED-ingot4-hardware-ids.md`: the `discharge_plan` of
  `tcb.hnl.from-netlist-correct` now records partial evidence from slice A4 (#22227): an independent
  per-netlist output check of the flattener (`hnl-flat-check`, run by `ingot4-proofs check-flatten`) at
  rung tested, and an external Yosys vote (`hnl-flat-votes`) that raises no rung. Round 2 states the
  limits: only the two CPU tops have hierarchy, the `dbg_cut` netlists are recomputed from the checked
  tops, and the checker shares the specification text and `from_name` with the flattener.

### Unchanged
- The id stays `assumed`, bucket c, unsigned. The `dbg_cut` netlists are not covered.
- `catalogue-v1.json`, `buckets-v1.json`, `evidence-kinds.json` and `non-claims.json` are byte-identical.
