# Changelog

All notable changes to `ingot4x-isa` are recorded here.

## Unreleased

### Fixed

- The fuzz replay (`INGOT4X_FUZZ_CASE`) accepts a case that ends on a checked refusal (an
  undefined byte or a `0xFFF` two-byte refusal) without an agreed step; it still refuses a case
  with no checked work. Module docs and README updated to match (#21601).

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
- Refusals instead of silent narrowing, from the security review: a `TEST` level over 1,
  `rdata` over 15 and any state field wider than its register are `IsaError::OutOfRange`;
  `StepAig::support` refuses a node the graph does not have (`IsaError::ForeignEdge`);
  `PcModulo4096` folds only a `pc` up to `0x1001`, in `state` and in `Retired::pc_before`.
- Test hardening: the fuzz refuses an empty replay and more than 1,000,000 cases without
  `INGOT4X_FUZZ_UNBOUNDED=1`; the model's two-byte step at `0xFFF` is checked against the
  spec's rule; the mutation sweep and the directed defect programs assert exact kills.

### Known limitations

- `Defect` and the broken rules behind it are not `cfg`-gated: they are in every build of the
  library, as in the precedent `ingot4-isa`. Callers that want the healthy model pass `None`.
- `effect_certificate.json` carries the analyzer's label `proved`. That is the label of the
  repository's effect analyzer about declared effects (none here), not a proof about what the
  instructions compute; this crate's behaviour is only tested (see the README's Status).
