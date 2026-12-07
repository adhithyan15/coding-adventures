# Changelog

## Unreleased

### Fixed (security review of the first slice)

- `mutation_sweep` now runs the healthy design against the reference first and returns
  `LockstepError::BaselineDiverged { step }` (no mutant run) if it already diverges; before,
  a wrong healthy design made every mutant "killed".
- `GateMutable::active_mutation()` (new required method) lets the sweep verify that `reset()`
  keeps the active mutation (`LockstepError::MutationLostOnReset`); the contract is documented.
- `MAX_MUTANTS = 100_000` and `LockstepError::TooManyMutants`, tested on both sides.
- `Oracle` docs: an adapter must derive its mnemonic from its own fetched byte.

### Added

- Initial slice of #20807 (Ingot epic #20816): the `Oracle` trait, the PF46 section 10.1
  trace normaliser, the bounded N-way `run_lockstep` runner with first-divergence report
  (step, disagreeing oracles, field diff, last-5 ring buffer), and the `GateMutable` /
  `mutation_sweep` hook for the future Ingot-4 netlist adapter (#20797).
- `SimulatorOracle` and `GateLevelOracle` adapters behind the `simulator` and `gatelevel`
  cargo features (the core has no dependencies).
- Hard bounds: 4 KiB programs, step bound in 1..=1,000,000, 2..=8 oracles.
- Tests: unit (mock oracles), mutation control, hostile inputs, hostile oracles, seeded
  differential fuzz, G3 integration over the golden corpus, OBSERVED pins.
- `required_capabilities.json` (empty), generated `src/capabilities.rs`, effect certificate,
  BUILD and BUILD_windows with the capability analyzer lines.
