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
