### Changed
- **The sweep runs every claim it can on every mutant** (`check_claims`): `comb-equiv`, `step-equiv`,
  `reset`, `invariant` and `bmc` (through the new `induct::check_transition`: every obligation solved,
  DRAT checked, counterexample replayed, no controls). A reset fault that a step claim stated under
  `Env = !rst` cannot see is now killed by the reset claim instead of being called equivalent.
  `refine` and the second form of `reset` cannot be run on a mutant: they are named (`skipped`), and
  while one is present no mutant is called equivalent (`unexplained` survivor).
- **`Score` keeps `Env`/`Inv`-only equivalents in the denominator**: `score = killed / (total -
  equivalent everywhere)`; new `Score::constrained` and `Score::live`. `SweepReport::passes()` now also
  fails on a constrained equivalent; the old gate is `survivor_free()`. Reports print `killed of total`.
- The module documentation, README and ING05 now say what "no survivor" is evidence of (that the
  claims hold and the solver finished) and where the information is (the kill count and the
  constrained-equivalent count). The equivalence is documented as one-step equality on the constrained
  points; the mutant need not keep `Inv` from reset (the invariant and reset claims say that).
- `LABEL_EQUIVALENT`: the label of an accepted equivalence, with "assumes the encoder and the checker".
- `Class::Killed` no longer promises a two-engine replay for a caller's check given to `sweep_with`.
- Constraint sets are deduplicated by the structural digest of the `Env` cone and the `Inv` conjunct
  set, not by id.
- `miter::check_graph_integrity`: the four graph checks of `Miter::build` (free variables, the
  netlist's prefix, node order, edges in range) as one function, now also used by the equivalence miter.

### Added
- `Work` in `SweepReport`: conflicts spent, comb/step `(claim, mutant)` pairs run, pairs also
  enumerated, reset/invariant/bmc pairs; `lines()` prints them.
- `SweepConfig::max_total_conflicts` (default `DEFAULT_MAX_TOTAL_CONFLICTS`, 2^24): an aggregate,
  deterministic budget over every solve of the sweep; once spent, each remaining mutant is an
  `undecided` survivor. Measured sweeps: real `vga-timing` about 32,000 conflicts, Ingot-4 ALU 15,800,
  `ripple-adder` w4 974.
- `check_claims` validates the limits (a limit above its ceiling is `HW01`), as `sweep` always did.
- Tests: reset faults killed by the reset claim, the invariant claim run, constrained equivalents not
  inflating the score (adder narrowed to one input point), the enumeration counts, the aggregate budget,
  constraint sets told apart by digest, limits validated.
