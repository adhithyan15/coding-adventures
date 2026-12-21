# Changelog

## Unreleased

### Added

- New crate (Ingot-G1 lock-step harness, GPU00 slice **G1-08**,
  `code/specs/GPU00-ingot-g1.md` sections 7 and 9): the G1-local per-clock 4-lane lock-step.
  `cpu-lockstep` does not fit (Ingot-4-shaped `Oracle`/`ArchState`, one instruction per step);
  its first-divergence report and mutation hook are reused as shapes only.
- `beam`: spec 4.1 and 4.6 restated independently of the netlist (`t`, `g`, `y`, `f`, `active`,
  sync windows, the pre-roll and the frame tick with the hold synchroniser).
- `mirror`: `Field` names the 229 flops of `build_top(4, 8)` by meaning; `Mirror` is one
  scenario's whole chip, stepped by the ISA model on the concrete domain (64 scenarios per call)
  and, separately, by the plain interpreter, which must agree after every clock.
- `scenario`, `corpus`: scenarios (shader, start beam, dirty seed, hold) in batches of up to 64;
  acceptance (S1..S6, T1, T2 x `f` {0, 1, 2, 127, 128, 255} x lines {0, 1, 100, 479}, clean and
  dirty), past-`END` (live code after `END`), directed timing carries, hold and random programs.
- `reference`: `Reference::build` (model = plain interpreter on every field, model = closed form
  on every clean pixel) and `Reference::check`: scramble all 229 flops and assert reset, then
  compare every flop and `uo_out`, `uio_out`, `uio_oe` on every clock; `Divergence` reports clock,
  phase, kind, scenario, GPU lane, field, expected and got with their sides, beam and slot.
- `mutation`: the single-cell fault plan (5,446 mutants of the flattened chip), `apply`,
  `with_mutation` (restores on error), `live_cells`, `sweep`, `SweepReport`.
- `classify`: survivors explained as constant no-op (constant folding), dead logic (structural),
  or equivalent on the exhaustive timing probe (420,000 beam positions) and the decode probe.
- Sweep result: 5,446 mutants = 38 no-op edits + 5,408 faults; 5,360 faults killed (99.11%; raw
  98.42%); 86 survivors, every one explained (38 constant no-op, 32 dead logic in 8 cells, 16
  equivalent on every probe state). `tests/sweep.rs` holds the table of reasons.
- Tests: lock-step on 384 acceptance scenarios, past-`END`, mixed and hold batches; the report
  for a dropped reset, a pin-only fault and a wrong next state; refusals; a sample sweep; teeth
  tests (dirty start and live code after `END` each kill mutants the plain runs miss); the full
  sweep as an `#[ignore]`d release test run by BUILD.
- BUILD, BUILD_windows, `required_capabilities.json` (no capabilities) and a committed effect
  certificate.
