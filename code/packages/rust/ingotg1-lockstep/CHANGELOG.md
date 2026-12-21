# Changelog

## Unreleased

### Review round 2 (G1-08)

- The mirror fetches `ir` from the unrotated image (`image.slot((t + 1) mod 16)`); the netlist's
  ROM stays `rom_image()`, so the rotation is computed in two places.
- `corpus::opcode_tour` (every byte in a 16-byte shader with no `END`; `MOV`, `SUB`, `SHL`,
  `RDS LANE` and the reserved range run in no golden) and `corpus::reset_entry` (the eight
  goldens entered by releasing reset with no `load_state`, executing the start-up exception);
  `Scenario::from_reset`, `Batch::from_reset`. `corpus::sweep_batches` is the sweep's stimulus.
- A dirty start also scrambles the colour registers, `hs`, `vs`, `grp`, `frm`, `hold_a`,
  `hold_s` (drawn after the array, so existing dirty arrays are unchanged).
- `Batch::validate` refuses more than `MAX_CLOCKS` (16,384) clocks and mixed reset/loaded entries.
- `classify::noop_indices`: no-ops over the whole plan; `tests/sweep.rs` asserts none is killed,
  pins 5446 / 38 / 5408 / 5360 and (260, 5094, 6), and keys the survivor tables on (cell, fault).
- Honest-status wording: "four descriptions" holds for the lane state only; one shared decode
  table; the timing probe is exhaustive over beam positions at one tick (not "the timing
  space"); the kill rate is of single-cell output faults; only `build_top(4, 8)`.
- Fixes: hold windows sorted in `mixed`, the vacuous assert in its test, `examples/sweep_report`
  runs the same stimulus as the test, "three frame counters" in the docs.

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
  or identical to the healthy chip on every state of two probes (the timing probe: one tick from
  each of the 420,000 beam positions at three fixed variants; the decode probe: sampled).
- Sweep result: 5,446 mutants = 38 no-op edits + 5,408 faults; 5,360 faults killed (99.11%; raw
  98.42%); 86 survivors, every one explained (38 constant no-op, 32 dead logic in 8 cells, 16
  equivalent on every probe state). `tests/sweep.rs` holds the table of reasons.
- Tests: lock-step on 384 acceptance scenarios, past-`END`, mixed and hold batches; the report
  for a dropped reset, a pin-only fault and a wrong next state; refusals; a sample sweep; teeth
  tests (dirty start and live code after `END` each kill mutants the plain runs miss); the full
  sweep as an `#[ignore]`d release test run by BUILD.
- BUILD, BUILD_windows, `required_capabilities.json` (no capabilities) and a committed effect
  certificate.
