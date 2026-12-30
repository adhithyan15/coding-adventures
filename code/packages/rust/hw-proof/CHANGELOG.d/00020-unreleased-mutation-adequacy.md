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

### Changed (round two of A1, review findings)
- `inv-equal` asserts `Inv(s) OR Rst(i)` instead of `Inv(s)`, records the digest of the asserted predicate
  (`under=<id>,inv-digest=<hex>`), refuses an invariant that has no model, and `JustifyCtx` takes a slice of
  invariants (`invs`) tried in order. `Justification::InvEqual` is now `{ id, digest }`;
  `Justification::AbsEqual` also records `distinct` states and `resets`.
- Every `equivalent` line prints `rung exhaustive|checked|tested`.
- `TargetReport::table_digest` is over the sorted table lines (the spec said so).
- `product_check` and `exhaustive_check` compare the interfaces (inputs, state, outputs and next-state bits)
  before zipping, so a shorter mutant is an error and not a silently shorter comparison.
- `InvariantVacuity`: falsifiability is per conjunct (`conjuncts`), `passes()` requires a walk that moves
  (`MIN_WALK_DISTINCT`), and a clock with no draw inside the environment is skipped and counted
  (`walk_skipped`) instead of run on an excluded input. `lockstep` draws 64 times per clock and records
  `resets_applied` and `distinct_states`.
- `start_set` reports `clock-<k>` witnesses for a netlist claim (reported, never required).
### Added
- `labels::mutation_label`, `labels::is_full_mutation_label`: a sampled run is labelled "every sampled
  mutant (1 in N)", never "every single-site mutant".
- `Refinement::wrapped()` and `LABEL_REFINE_WRAPPED` for a refine claim whose machine is a client-built
  wrapper around a model; accepted by the receipt reader, not a basis for `gate.isa-equivalence`.
- Tests: a constant-true conjunct, a stuck walk, an invariant with no model, mismatched interfaces, the
  rung on the receipt, the sample label, the wrapped label, the clock witnesses.
### Changed (round three of A1, review findings)
- `Justification::InvEqual` is `{ id, inv, rst }` and prints `under=<id>,inv=<hex>,rst=<hex>`: the same
  per-predicate digests the invariant claim's own rows print in their `iface` field, so the two receipts
  match by eye (the digest of the miter that asserted the predicate is no longer printed).
- `product_check` replays the model of its "the invariant has a model" guard (formula and graph), like
  every other model in the crate.
- `TargetReport::specs` / `claims_field`: the `claims` field of the `mutation` line is `id@<spec digest>`
  for each claim when the report has the digests, so a weakened specification under an unchanged id changes
  the receipt. `ClaimDetector::spec_digest(net)` derives the digest the claim's rows print in `spec`
  (no proving).
- `invariant_vacuity`'s walk resets the machine after `WALK_STALL` (4) unchanged clocks and every
  `WALK_RESET_EVERY` (512) clocks (an input satisfying `Rst` and the environment) and counts them in
  `walk_resets`; `InvariantVacuity::passes_with_floor(floor)` lets a caller raise the floor of distinct
  states above `MIN_WALK_DISTINCT`.
