# Changelog

## Unreleased (G1-10 fix round)

- **P5 is inductive now.** The six colour flops are `Split` (free per copy, still not compared)
  instead of held equal; the colour next-state reads every lane, so equality of the colour flops
  was not an inductive hypothesis. The real chip stays UNSAT on all four miters (still collapsed).
  New sabotage controls `NiFault::ColourIntoDone` (SAT on all four miters, also P5s (b)) and
  `NiFault::ColourIntoLane0` (SAT on lane 0's miter only). Module doc, README and GPU00 (P5 row,
  7.3 item 3) updated, including which P5s clauses the multi-step argument relies on.
- **P6d's spec side no longer imports the pin map.** `timing_spec::SPEC_UO_COLOUR_BIT` is written
  out from GPU00 section 5 and used by P6d and by `Roles::of`; a test asserts it equals
  `ingotg1_netlist::UO_COLOUR_BIT`.
- Tarpaulin: the wrong-`hold`-pin test runs one pin (5) instead of three; the README gives the
  coverage command. Scratch directories are unique, made with `create_dir` and removed by a drop guard.
- B2 is a compile-time assertion (`SLOTS` of the netlist and of the ISA, and 16); the runtime check
  stays. Divergence from GPU00 7.6 recorded in the spec. `start` is documented as found by pattern.
  `budget_cut` returns an error, not a panic, for a narrow `uio_out`.
- `structure.txt`: the P5 line is read from `receipts/top.txt` (method and clause counts), the `f`
  line is read off the frame-counter flops at clocks 0, 420,000, 840,000 and the end.
- Documented: lane-0-only reads of `uio_out`/`uio_oe`, `uio_oe` not in the trace hash, the other
  `uio_in` bits always 0, the colour gate's only row being the `tested` P6d, the manifest's P5 rows
  leaning on P5s.

## Unreleased (G1-10, #21673: non-interference P5, budget P7, pins P6d)

- **P5**: four two-copy miters `gate/ingotg1/top/lane{i}-noninterference` over the flat chip
  (`noninterference::miter`): lane i's state and all shared state equal, the other three lanes
  free, lane i's 45 flops and the 43 non-display shared flops compared. All four UNSAT on the real
  chip (collapsed miters: the copies hash to the same net; documented in the README). The spec
  (GPU00 P5, 7.3) now says which flops are compared.
- **P5s**: `noninterference::check_structure` (kind `structural`): lane reads, closure of the shared
  side, display shape, readers of lane flops. The display select is also a function claim,
  `top/display-b{0..5}` (miter + 64-case enumeration), because a reversed select has the graph
  of the right one.
- **P7**: `top/budget` (miter + 1024-case enumeration) on a cut of the real chip, B1 and B2 in the
  structure record.
- **P6d**: `timing_spec::run`, 841,600 clocks, every pin every clock, closed-form colours,
  `hold` low in frame 0 and high from frame 1. Rung `tested`.
- `receipts/structure.txt` and `gen-structure` / `check-structure` for the claims that are not engine
  rows; `receipts/top.txt` gains 18 rows (existing rows unchanged), `evidence/hw-claims.json` has
  39 claim rows (was 21).
- New sabotage carriers: `sabotage::TopPlan` (brick, display select, hold pin, hs polarity),
  `NiFault`, `WiringFault::WriteEnableFromPreviousLaneMoff`, and `flatedit` (edits of a flat netlist).
- Review findings: a display select on `h[1:0]` is a P5s (c) violation and refused by the display cut,
  on `{h[2], h[3]}` rejected by the display rows and P6d; the `hold` pin read from the wrong `uio_in`
  bit is rejected by P6d at the third frame.

## Unreleased (G1-09 review round)

- **Polish (re-review MINOR-A/B/C and nits).** The lane rows of `receipts/top.txt` hold the hash of
  the cut, not of the chip; the README and GPU00 7.8 now say so, and that the cut-to-chip link
  exists because `gen-top` and `check-top` cut the lanes from the same `top` they hash for the
  reset row. New test `the_committed_lane_rows_hold_the_hashes_of_cuts_of_the_chip_built_now`
  rebuilds the chip and the four cuts and compares them with the committed `top/reset` and lane rows,
  so a changed chip with stale receipts fails. `cli::run` now goes through `run_built`, which takes
  the build result, so a refused build is tested end to end (HW10, exit 1); every build error, plain
  or structural, is reported as HW10 (exit 1, the conservative direction). GPU00 7.8 no longer
  lists the removed `lane-step` and `lane-mask` ids, and 4.6 states the `ig1_lead` count once
  (114 + 12 + 2 = 128). Doc nits in `cli.rs`, `lib.rs`, `pipe_spec.rs`, `lead_spec.rs`.

- **P3 and P4 are now made on cuts of the real chip.** They were made on `ig1_pipe`, a hand-wired
  copy of `build_top`'s instance wiring, so a fault planted in `build_top` (the `mset` and `mnot`
  lines crossed, lane `k` given another lane's `x`, a `lane_id` constant off by one) passed `gen`
  and `gen-top`. They are now the rows `gate/ingotg1/top/lane{k}-step` and `-mask`, k = 0..3, in
  `receipts/top.txt` and `evidence/hw-claims.json` (now 21 claim rows): the same `LaneStepSpec` and `MaskSpec`, run on
  a cut of the real top (`blocks::lane_cut`: 9 front and 45 lane flops kept, `u_vga_h`, `u_vga_v`
  and `u_lead_f` free; 420 to 435 cells, 54 flops) through `top_spec::LaneOnTop`. The two
  `ig1_pipe` rows left `receipts/blocks.txt`; the harness stays as the carrier of the lane's own
  fault hooks.
- `sabotage::top_wiring_with` (an exact re-typing of `build_top`, equal to the real chip when
  unfaulted) and `tests/wiring.rs`: each of the three wiring faults, planted at each lane, is
  rejected by both claims on that lane with a replaying counterexample, and the other lanes pass.
- New named controls: `LeadFault::FIgnoresHold` (rejected by the f-counter claim), `FrmRespectsHold`
  and `GrpFromStart` (refused by the structural checks of `LeadCuts::of`).
- The strobes rows are documented as near-definitional (0 cells, 4 flops) in `lead_spec.rs` and the
  README; what they contribute is listed.
- `tests/sabotage.rs` finds `rst_n` in the AIG inputs by the port list (bit 16), not by bit 3.
- A netlist that a structural check refuses is an `HW10` finding, exit 1, not "cannot build", exit 2.
- Dangling doc references fixed (`tests/cuts.rs`, `specs.rs`, `sabotage.rs`). New dependency:
  the in-repository `hnl-bricks-io` (the timing brick, for the wiring rebuild).
- GPU00: 7.2 P3/P4 rows, 7.3 step 1 and 7.8 describe the chip cuts; the G1-09 note's cell counts
  are the flat counts with their arithmetic (1,607 + 229 + 10 = 1,846; 114 + 12 + 2 = 128), and
  the statement about unreachable counters is `h` in one clock, `v` at the next line end.

## 0.1.0

GPU00 slice G1-09 (#21672): the Ingot-G1 chip client of the hardware-proof engine.

- Obligations P1 (lane ALU), P2 (decoder), P3 (lane step against `lane_step`), P4 (mask rules M1 to
  M4), P6b (the three pieces of `ig1_lead`) and P8 (reset of the 229-flop chip, and the pins of its
  reset image), as `receipts/blocks.txt` and `receipts/top.txt`; the evidence manifest
  `evidence/hw-claims.json` (15 claim rows).
- `src/cutnet.rs`: cut a flat netlist at chosen nets, used for the `ig1_lead` pieces and the
  tied-off reset image.
- `src/sabotage.rs`: the named sabotages of GPU00 section 7.2; `tests/sabotage.rs` requires each to
  be rejected with a replaying counterexample, and documents two mask faults that are equivalent
  mutants in the decoded pipeline.
- P10 (hostile ROM) as `tests/hostile.rs` (rung `tested`).
- Every G1 module is emitted as sequential in the evidence manifest (the reader's
  combinational list names only Ingot-4 blocks); the combinational rows list three assumption ids
  they do not rest on, which is the safe direction.
