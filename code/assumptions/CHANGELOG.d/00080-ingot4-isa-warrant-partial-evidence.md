## Unreleased (proposal only)

### Changed
- `ingot4-ids.proposed.json`: the `discharge_plan` of `gate.isa-model.rust-not-warrant` records partial
  evidence (#22229 slice 1): the Warrant ISA machine and the Rust model agree on every input at `W = 12`,
  rung `checked`, under the stated trust base (lowering, wiring reader, Tseitin encoding and checkers trusted; `init` and `inv` only tested; netlist not bound). The status stays `assumed` and nothing is discharged.
- `PROPOSED-ingot4-hardware-ids.md`: an addendum lists what is done and what is open.

### Unchanged
- `catalogue-v1.json`, `buckets-v1.json`, `evidence-kinds.json` and `non-claims.json` are byte-identical.
