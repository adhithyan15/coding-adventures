### Added (VER04y slice 7)

- `code/specs/hardware/ingot4-isa.warrant` and its receipt: the Ingot-4 micro-architecture
  refines the ISA machine at W = 12; the four rows are `checked`. BUILD runs `check` on it.
- `tests/ingot4.rs`: the receipt is re-derived; every next-state model and both `step`s lower
  within 48 levels (both `step`s: 32); the ISA machine is lock-step with `ingot4_isa`
  (tested); a wrongly rotated stack is W0818.
