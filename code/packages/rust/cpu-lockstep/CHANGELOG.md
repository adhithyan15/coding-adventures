# Changelog

## Unreleased

### Changed (LANG106 compiler-IR freeze)

- `nib-compiler` is no longer a dev-dependency.  The LANG106 gate (#21104)
  forbids new dependents of the frozen compiler-IR route, which `nib-compiler`
  reaches.  `tests/integration_golden.rs` now runs the committed golden images
  (the `"image"` field of each `expect.json`, which `ingot4-golden check` keeps
  equal to the `.hex` file) instead of compiling the `.nib` sources; every test
  keeps its assertion.  That the committed images are what the compiler emits
  is checked in `nib-compiler/tests/ingot4_golden_images.rs`.

### Fixed (pre-push security review)

- `mutation_sweep` bounds its total work. `MAX_MUTANTS` and `MAX_STEP_BOUND` each
  limited one factor, but their product allowed 10^11 steps. The new `MAX_SWEEP_STEPS`
  (10^8, about three times a full Ingot-4 sweep) caps `(mutants + 1) * max_steps`,
  baseline included, checked with `checked_mul`. Anything larger is refused before any
  oracle runs, with `LockstepError::SweepTooLarge`.
  Tests: `the_total_work_bound_is_exact` and
  `hostile_the_largest_mutant_count_at_the_largest_step_bound_is_refused`.
- Oracle error text in reports is now cleaned with a printable-ASCII whitelist
  (`' '..='~'`). Before, only control characters were removed, so U+202E (right-to-left
  override), U+2028/U+2029 (line and paragraph separators), U+200B, U+2060 and U+FEFF
  passed through.
  Test: `hostile_unicode_format_characters_never_reach_a_report`.
- The second review found two more paths: oracle names and mutation labels also come from
  the adapter and went into reports unchanged. Every name and label is now cleaned once on
  entry (`run_lockstep`'s name list, the sweep's `State` errors, `MutationOutcome.label`).
  This replaces the OBSERVED test that recorded names being carried verbatim.
  Tests: `hostile_oracle_names_are_sanitised_and_the_diff_is_still_produced`,
  `hostile_mutation_labels_are_sanitised_and_capped`, `hostile_mutant_names_in_errors_are_sanitised`,
  `hostile_mutant_name_in_a_failed_restore_is_sanitised` (the restore-after-sweep error path).
- Every new test was checked by reverting its fix: each test fails without it.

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
