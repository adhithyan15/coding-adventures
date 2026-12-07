# Changelog

## Unreleased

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
