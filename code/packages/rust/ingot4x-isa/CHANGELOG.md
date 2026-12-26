# Changelog

All notable changes to `ingot4x-isa` are recorded here.

## 0.1.0

First release (ING04 slice K1, issue #21601).

### Added

- `Isa::step` over `hw_proof::BvDomain`: the 46 instructions plus `HLT`, at PC widths 8 to 12,
  with the `cbus4` request (`Io`), lengths, clock counts and a tag on every step.
- `Isa::fetch_addresses`, including the `FIN` data address.
- Concrete (64-lane) and symbolic (AIG) forms, with a structural support query.
- A lock-step RAM and port environment (`env`), not a reference model.
- `IsaOracle` for `cpu-lockstep` with extended state, `TEST_PIN_NOT_ASSERTED`, and
  `PcModulo4096`.
- `Defect`: the 16 broken rules of the spec's sensitivity controls.
- Directed coverage of all 240 defined bytes against both 4004 oracles, the state-randomised
  differential fuzz, and unit checks of the rules no oracle can vote on.
