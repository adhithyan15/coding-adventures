# Changelog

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
- Tests: P1 exhaustive over all 2^20 `(op, a, b)` against the ISA model (count asserted); lane
  step against the ISA `lane_step` on 154,880 vectors (108,800 random with a fixed seed, plus
  directed vectors for every byte x go x mask state and every byte x edge-operand pair); each
  sabotage asserted to fail on the stated fields and bytes; a 166-mutant ALU sweep (no
  survivor) and a 365-mutant lane-plus-front sweep whose 10 survivors are exactly its 10
  dead cells; locked cell and flip-flop counts; hostile-input tests.
- The `cell_counts` example prints the ALU and lane counts.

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
