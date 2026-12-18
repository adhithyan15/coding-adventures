### Added
- **The sweep harness (ING05 K4)**: the new `sweep` module. `sweep`, `sweep_with`, `check_claims`,
  `equivalent_under`, `equivalence_certificate`, `SweepConfig`, `SweepReport` (`score` by catalogue
  name, `scores`, `survivors`, `passes`, `lines`), `Class` (`Killed`, `Equivalent`, `Survivor`),
  `Scope` (`Everywhere`, `UnderEnvInv`), `Certificate`.
  * Every single-cell edit of the catalogue (plus the reset-network edit) is run through the
    `comb-equiv` and `step-equiv` claims; a mutant is killed (replayed counterexample), or equivalent
    to the original under the claims' own `Env` and `Inv` (a mutant-vs-original miter, UNSAT, DRAT
    accepted by `drat-check`), or a survivor, which fails the gate. A sweep with no mutant, no
    sweepable claim, a claim that fails on the unmutated netlist, or a vacuous constraint is an `Err`,
    never a clean sweep.
  * Where a claim is within `SweepConfig::enum_work_cap` (2^20 work units), the enumeration is
    cross-checked against SAT on every mutant (a disagreement is `HW08`, a survivor, not a pass).
  * `Mutation::name()`: the catalogue name a score is reported by.
- Tests `tests/sweep.rs`: a planted equivalent mutant with a certificate re-checked by `drat-check`, a
  mutant equivalent only under `Inv` (killed without it), a planted live mutant failing the gate,
  refusals, and the forbidden-word check on the report.

### Changed
- `prove::check_shape` and `prove::check_nonvacuity` are `pub(crate)` (the sweep reuses them). No
  receipt byte changes.
