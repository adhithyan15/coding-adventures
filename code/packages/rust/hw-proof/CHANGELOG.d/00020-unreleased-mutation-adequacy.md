### Added
- **Mutation adequacy and vacuity (VER18 7.6, assurance epic #22223, slice A1 #22224)**: three new
  modules and the driver pieces they need. Generic: no chip is named.
  * `mutant`: single-site mutants of a flat netlist with stable ids `<site>/<operator>` (`c17/in1-invert`,
    `f3/drop-reset`, `oy[0]/const1`), `mutants`, `apply_mutant`. 15 operators (dual and complement kind,
    mux swap, pin invert and constants, `D` invert, drop reset or set, tie of a flop `D` or an output bit).
  * `adequacy`: the cheapest-first driver. `ClaimDetector` runs a claim against a mutant, tier 1 by
    enumeration (or a seeded 64-word sample), tier 2 by the solver (`light_transition`, `light_refine`:
    the claim's own obligations without proof, controls or DRAT). A kill is replayed on the independent
    cycle model or by `counterexample`; a budget timeout is `Unknown`, never a kill. `judge_mutant`,
    `justify` (forms `dead`, `exhaustive`, `sat-equal`, `inv-equal`, `abs-equal`), `TargetReport`
    (counts, table digest, per-claim kills, render), `sample`.
  * `vacuity`: `invariant_vacuity` (satisfiable, falsifiable, reset satisfiable, reset image holds,
    seeded walk with distinct-state count), `start_set` (the witnesses of a refine claim), `lockstep`
    (original against mutant on the cycle model, every output and flop each clock, don't-care flops
    counted and tolerated).
  * Three labels (`LABEL_MUTATION`, `LABEL_MUTATION_TESTED`, `LABEL_VACUITY`), none with a forbidden word.
  * `Role::name` and `refine_prove::{light_refine, start_set}`, `induct::light_transition`.
- `tests/adequacy.rs` (17 tests): kills, equivalents of every form, a gap that is not relabelled,
  `abs-equal` against a reachable difference, every operator on a netlist with every gate family,
  sampled and solver kills, undecidable detectors as `Unknown`, vacuity of live, tautological, impossible
  and wrong invariants, a toy CPU refinement under mutation.
### Fixed
- `justify`: a difference found by the exhaustive comparison no longer ends the search: the invariant and
  lockstep forms are still tried (it mattered only for netlists small enough to enumerate that also carry
  an invariant).
