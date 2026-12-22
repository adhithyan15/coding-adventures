# Changelog

## Unreleased

### Added

- Assurance slice A7 part 1 (issue #22230, epic #22223): independent validation of the Ingot-4
  ISA model for the claim `gate.isa-model.matches-oracles`.  Rung of evidence: **tested**.
- Hand-written conformance vectors from the PF46 instruction table, in
  `code/specs/data/ingot4/isa-vectors/*.txt` (each cites its spec section), with a parser and a
  runner that execute each vector on the `ingot4-isa` model, `intel4004-simulator`,
  `intel4004-gatelevel` and the Ingot-4 netlist (state injected directly, or built by a short
  ROM prologue for the netlist) and report every disagreement with the expected state.
- Spec-derived property tests (`tests/spec_properties.rs`): exhaustive sweeps of the rules PF46 and
  PF46d state, with expected values computed in the test from the spec's formulas, not from the
  model.
- `spec_table`: parses the 21-opcode list out of PF46 4.2 and 4.3 so that "every opcode has a
  vector" is computed from the spec, not from the model's decoder.
- The test of the test: the vectors fail for every one of the 29 `ingot4_isa::Defect`s.

### Findings

- No disagreement: every vector and property holds on the model, both 4004 oracles (inside their
  domain) and the netlist.
- Open spec question: PF46 6.4 does not say which slot a pop reads when the pointer is 3
  (unreachable from reset); `ISA-ingot4-step-model.md` 3.1 says slot 1.  Recorded in
  `stack.txt` (`STACK.sp3-pop`).
