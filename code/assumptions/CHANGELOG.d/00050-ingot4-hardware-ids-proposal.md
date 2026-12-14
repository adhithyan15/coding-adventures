## Unreleased (proposal only)

### Added
- `ingot4-ids.proposed.json`: a **proposed**, unsigned registration of the nine ids VER18 section 9.2
  names (`gate.clocking.bounded-cycles-per-instruction`, `gate.reset.single-clock`,
  `gate.isa-model.rust-not-warrant`, `gate.isa-model.matches-oracles`, `gate.rom.latency-zero`,
  `gate.reset.async-controls-state-independent`, `gate.single-clock-domain`,
  `tcb.hnl.from-netlist-correct`, `tcb.hw-proof.control-faithful`), each with a proposed bucket (#20808).
  Requires the owner's signature on `buckets-v1.json` before it can take effect.
- `PROPOSED-ingot4-hardware-ids.md`: what the owner signs, and how
  `ca-assurance-report --check-hw-claims` treats these ids (open and unsigned, never discharged).

### Unchanged
- `catalogue-v1.json`, `buckets-v1.json`, `evidence-kinds.json` and `non-claims.json` are byte-identical.
  No report's catalogue pin changes.
