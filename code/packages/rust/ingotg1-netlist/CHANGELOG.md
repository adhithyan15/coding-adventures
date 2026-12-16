# Changelog

## Unreleased

### Added

- New crate (Ingot-G1 netlist, `code/specs/GPU00-ingot-g1.md`), first block: slice **G1-02**,
  `ig1_mask`, the chip-local mask unit: `moff`, forcing at slot 0, `CMPEQ`/`CMPLT` as AND,
  `MSET`, `MNOT` from `m_eff`, `done_eff` and the write-enable gating of register and `OUT`
  writes. Inline functions (`done_gate`, `done_next`, `lane_mask`, `mask`) and the module
  `ig1_mask`. 13 cells (4 shared + 9 per lane).
- `MaskFault`: seven deliberate mistakes (replace-not-AND, `MNOT` on raw `m`, `done` never
  cleared, slot-0 `END` ignored, no forcing, mask-ignoring write, freeze-ignoring mask
  update) used as sabotage controls.
- Tests: the unit is checked exhaustively over all 2^10 inputs against `ingotg1-isa` (the
  enumerated count is asserted), every `MaskFault` is rejected, and a single-cell mutation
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
