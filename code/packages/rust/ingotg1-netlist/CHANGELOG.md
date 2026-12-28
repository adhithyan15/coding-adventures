# Changelog

## 0.1.1

- **Security fix (#23056).** `decoder_module`, `front_module`, `lane_module`, `lane_alu_module`, `mask_module` and `lead_module` now go
  through `NetlistBuilder::define_once`.  A module already under a name they use is reused only if
  it is the circuit they would have built; before, any body under that name was silently
  instantiated, and now it is `BuildError::ModuleExists`.  Netlists of genuine builds are unchanged.

## Unreleased

### Added

- New crate (Ingot-G1 netlist, `code/specs/GPU00-ingot-g1.md`), first block: slice **G1-02**,
  `ig1_mask`, the chip-local mask unit: `moff`, forcing at slot 0, `CMPEQ`/`CMPLT` as AND,
  `MSET`, `MNOT` from `m_eff`, `done_eff` and the write-enable gating of register and `OUT`
  writes. Inline functions (`done_gate`, `done_next`, `lane_mask`, `mask`) and the module
  `ig1_mask`. 13 cells (4 shared + 9 per lane).
- `MaskFault`: eight deliberate mistakes (replace-not-AND, `MNOT` on raw `m`, `done` never
  cleared, slot-0 `END` ignored, no forcing, mask-ignoring write, freeze-ignoring mask
  update, freeze-ignoring write enable) used as sabotage controls.
- Tests: the unit is checked exhaustively over all 2^10 inputs (the enumerated count is asserted):
  192 vectors against `ingotg1-isa`, 832 against a plain restatement of its mux priority, every `MaskFault` is rejected, and a single-cell mutation
  sweep leaves no survivor.
- BUILD, BUILD_windows, `required_capabilities.json` (no capabilities) and a committed effect
  certificate.
- Slice **G1-05**, the shader decoder `ig1_decoder`, **generated from the ISA table**: each
  control line is a predicate over `ingotg1_isa::opcodes::Instr`, evaluated on all 256 bytes
  and minimised (Quine-McCluskey, greedy cover) into gates; the destination-register field
  positions are derived from the ISA decoder too. 39 cells (the spec estimated about 70).
  `go = NOT done_eff` gates every state-changing line.
- `ig1_front`: the 8-bit `ir` capture register, the `done` flop and the decoder (52 cells,
  9 flip-flops).
- Tests: P2 exhaustive over all 2^9 = 512 inputs (count asserted) and a rebuild of
  `Instr` from the netlist for every byte; sabotage controls (flipped decode bit, every line
  flipped, `go` ignored, reserved byte promoted to `MSET`) and a 39-mutant single-cell sweep
  with no survivor; a clocked comparison with the ISA model (64 x 400 cycles with resets);
  hostile-input tests. Library line coverage 99% under `cargo tarpaulin`.
- Slice **G1-06**, the whole chip: `build_top(lanes, w)` (module `tt_um_ingot_g1`, the Tiny
  Tapeout ports of spec section 5), `ig1_lead` (the glue on the generic `vga-timing` brick:
  slot strobes, the 16-clock lead of `g`, `X` per lane, `Y`, `F`, `grp`, `frm`, the `hold`
  synchroniser; `lead`, `lead_module`, `LeadCfg`) and `TopGpu` (the simulation harness: up to 64
  external ROM images, one per simulator lane; `release`, `tick`, `pins`, `colour`, `syncs`,
  `seek`). 1,849 cells and 229 flip-flops at (4, 8); 1,079 and 139 at (2, 8).
- Tests: S1..S6, T1, T2 against the closed form and the ISA model on the netlist; the
  glue at every reachable `(h, v)` and a single-cell fault sweep; pins, reset, hold, twin and
  4-bit instance.
- Dependencies added: `hnl-bricks-io` (the brick), and `hardware-vm` and `gate-netlist-format`
  move from dev-dependencies to dependencies (`TopGpu` is part of the library).
- G1-06 review round: raw-image tests for the `start` wire into `ig1_front` (live code after
  `END`; `END` in slot 15), the `y >> 2` and three `LANE` shaders (so `y[7:6]` and every
  `lane_id` bit can show), a natural full-frame run from reset (`full_frame_*`, `#[ignore]`d in
  debug and run in release by BUILD and BUILD_windows) with its smoke twin, the shader-switch
  contract test, `TopGpu::set_rom` and range checks in `TopGpu::seek`. `ig1_lead` drops three
  dead carry-out cells (1,846 cells at (4, 8)). Spec: the shader-switch contract (section 5), the
  start-up exception (4.6, with how proofs exclude it), the measured glue size, open questions
  O11 and O12.
- `ingotg1-isa` is now a runtime dependency (the decoder is generated from its table).

- Slice **G1-04**, the lane datapath: `ig1_lane_alu` (width-parametric, one shared adder with
  `sub = op[1]`, ten `MUX2` per result bit; 167 cells at `W = 8`, 84 at `W = 4`) and `ig1_lane`
  (`lane`, `lane_module`, `LaneCfg`, `LaneCtl`, `LaneInputs`; register file via
  `hnl_bricks_mem::regfile`, the `RDS` mux, compare to `cond`, `c` and `d`, and the G1-02
  `lane_mask`; 363 cells and 45 flip-flops at `W = 8`). `lane_id` is a free input port;
  `lane_id_const` ties it for one lane. Dependencies added: `hnl-bricks-comb`, `hnl-bricks-mem`
  (the spec's `datapath` blocks moved there).
- `AluFault` (`AddCarryIn`, `SwapShifts`, `SignedLt`) and `LaneFault` (`OutReadsRd`,
  `DisplayLoadsOldC`, `RdsSwapsXy`, `CondInverted`, plus ALU and mask faults) as sabotage
  controls.
- Tests: P1 exhaustive over all 2^20 `(op, a, b)` against the ISA model (count asserted, and
  every point visited exactly once via a bitset); lane step tested against `ingotg1_isa::lane_step`
  run directly on `hw_proof::Concrete` (dev-dependency, oracle only) on 154,880 vectors
  (108,800 random with a fixed seed, plus directed vectors for every byte x go x mask state and
  every byte x edge-operand pair), with `x` and `lane_id` drawn independently over all 8 bits;
  each sabotage asserted to fail on the stated fields and bytes; a 166-mutant ALU sweep (no
  survivor) and a 365-mutant lane-plus-front sweep whose 10 survivors are asserted equal to
  its 10 dead cells (backward cone, decoder cells of the unconsumed lines); locked cell and
  flip-flop counts; hostile-input tests.
- The `cell_counts` example prints the ALU and lane counts.

### Fixed in review (G1-04 round 1)

- `lane_id` is now driven as a free input: the lane vectors run `lane_step` directly with `x`
  and `lane_id` independent (the earlier `array_step` vectors tied `lane = k`, `x = 4g + k`, and
  a lane wired to `x[1:0]` passed). New sabotage controls `LaneIdFromX` and `LaneIdHighZero`,
  rejected on the four `RDS LANE` bytes and the registers only.
- The unary ALU codes are documented correctly: the lane emits 12..15 (`op = {h_unary, ir[6],
  ...}`), never 8..11. New `LaneOut::op` tap and a test asserting the exact code for all 256
  bytes. `the_alu_op_codes_are_what_the_lane_builds` now asserts it.
- The 365-mutant sweep asserts `total == 365`, `dead == 10`, survivors == dead set, and that
  every dead cell feeds only the unconsumed decoder lines; `dead_cells` documents its backward
  cone exactly.
- Evidence words: simulation is "tested"; "checked" is the SAT/DRAT rung and is not claimed.
- New tests: the lane at `W = 4` and `W = 6` with the real decoder and `done_gate`, a
  multi-cycle program from reset, reset of all flops, P1 distinctness bitset, `cond` at
  `W = 4/6`, `lanes` in {2, 4} only (also in `lane_id_const` and `lane_module`), module name
  carrying the lane count, budget bounds against the real counts, `ForcingMissing` exact failing
  fields. The control-line contract of `lane` is documented. GPU00 sections 3.2a, 3.4 and 6.2
  updated (op encoding, brick crate paths, measured counts).

### Fixed in review

- The legal/illegal split of the mask check is 192 / 832 (not 768 / 256); docs and test names
  corrected. Added `WriteIgnoresFreeze` and documented that `MaskIgnoresFreeze` is observable
  only standalone.
- New `tests/test_compose.rs`: decoder + done gate + mask unit against `ingotg1-isa`
  (exhaustive over 2^12), with four wrong-decoder vacuity checks.
- Sabotage assertions now match the exact failing port; kills count only genuine output
  mismatches; the front-end `done` sabotage targets the single OR2 that drives the `done`
  flop; a 43-mutant front-end sweep was added.
- `DECODER_CELLS` (= 39) replaces an over-reserved budget of 160; the boundary is tested.
- Documentation: the `we` line is `OR2(NOT b5, NOT b6)` (equivalent to NAND), and the cover
  loop is described as it is.
