### Added
- **The refine driver over a `TransitionSystem` (VER04y 7.2, slice 6a; #21621)**: new `system` module
  (`Transition`, `TransitionParts`, `TransitionSystem`, `NetlistSystem`, `Control`, `ControlScope`,
  `Form`, `Replay`, `SystemRules`, `SystemIdentity`), `prove_system`, `Claim::refine_of_system`.
  * Obligation (e): `A.inv(abs(s))` for a machine with an invariant (`Machine::has_inv`, `Machine::inv`).
  * The `init` row (`RowKind::Init`, label `LABEL_INIT_SYSTEM`) and `LABEL_REFINE_SYSTEM`; `warrant:<hex64>`
    system ids in rows. A reset-free system has no `Rst`, no `Inv` conjunct in this slice, and a per-clock
    non-vacuity witness.
  * `tests/system_toy.rs`: a hand-built system, `checked`, sabotage found W0818-shaped.
### Changed
- `Rst`, the second-form reset citation and the `Boundary`/`Inv` minima are rules of the netlist system.
  Every committed Ingot-4 receipt is byte-identical; there is no second Bad-builder.
### Fixed (review round 1)
- `Transition::from_parts` refuses duplicate port names (inputs, outputs, and across the two) and an output
  port that is not its slice of `o`: a second same-named output used to escape obligation (d).
- A system `refine` row read alone ranks `Tested` (`rung_of`); the audit binds it to its init row
  (`abs`, `boundary`, `bonly`, `inv`, `init`, `mach`, `ainv`).
- A reset-free claim may not ignore an output or state an `Env`. `warrant:` ids are accepted only on `init`
  and system `refine` rows. Both row ids and the identity are validated before the first proof.
- `iface` gains `ainv=` (only when the machine has `A.inv`) and `iinit=` (init row). Committed rows unchanged.
- A replay engine's answer is shape-checked; the notes say which engine replayed.
- `Transition::run` simulates the graph once per clock.
### Fixed (review round 2)
- `Replay::name` lets a system name its own engine in the report notes (the netlist says `hnl_flat::Machine`);
  the no-replay note says `Aig::simulate`.
- `Row::consistent` refuses an `env` (field or iface part) and a non-empty `ignored=` on a system refine row,
  and pins `iinit=` to init rows. `rung_of` now keys on `kind == Refine` (a refine row that cites no inv and no
  reset reads Tested alone); every committed netlist refine row already cited both, so no Ingot-4 rung moved.
- The duplicate-port scan uses a `HashSet`.
### Fixed (review round 3)
- LOW-1: the system labels are refused on every row that is not a system refine row (`LABEL_REFINE_SYSTEM`) or an
  init row (`LABEL_INIT_SYSTEM`), in `refine_story`, so no other kind can carry them.
- LOW-2: `system_id` accepts `warrant:` only; an init or system refine row with an `hnlf-sha256:` id is refused,
  and `prove_over` refuses a reset-free system with such an identity (HW10). No committed receipt byte changes.
- `Transition::init_at` checks the state length (Internal) instead of reaching the simulator's assertion.
- LOW-2, closed for `rungs`: the warrant-only id rule also lives in `Row::consistent`, which the audit behind
  `rungs` runs, so a hand-built pair of system rows naming an `hnlf-sha256:` netlist ranks Tested (it ranked
  Checked when only `render` checked the id). A regression test pins both rows at Tested.
