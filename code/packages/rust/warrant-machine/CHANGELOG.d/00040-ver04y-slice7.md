### Added (VER04y slice 7)

- `code/specs/hardware/ingot4-isa.warrant` and its receipt: the Ingot-4 micro-architecture
  refines the ISA machine at W = 12; the four rows are `checked`. BUILD runs `check` on it.
  The micro-architecture reads registers, subtracts and tests the `JCN` condition with its own
  models; the one-byte instruction arms of the two machines are the same text, so the claim
  says nothing about what they compute.
- `tests/ingot4.rs`: the receipt is re-derived; every next-state model and both `step`s lower
  within 48 levels (32 and 25); the ISA machine is lock-step with `ingot4_isa` (`tested`, and
  `exhaustive` on the ADD, SUB, F-row, JCN and FIM footprints); a wrongly rotated stack and a
  broken helper on either side are W0818.
