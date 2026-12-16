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
