### Add the PF46 Nibble-4 CPU specification (PF-046a)

- Added `code/specs/PF46-nibble-4-cpu.md`: a spec-only description of our own
  4-bit CPU (working name "Nibble-4", name provisional) that executes a
  4004-compatible instruction subset measured from the Nib compiler's output
  (14 opcodes, plus `NOP` and `CLC` as free riders).
- Records the memory/I-O architecture decision for Tiny Tapeout (external ROM
  recommended), the block diagram, the block-to-gate-recipe mapping, the
  three-way lock-step verification plan with golden programs, the critical path
  (no executable flip-flop or HNL executor yet), the FPGA and Tiny Tapeout
  paths, and work items PF-046b..j.
- Documents Nib backend defects found while surveying (missing `CLC` before
  `ADD`, non-terminating `for` loops, inverted `==`); none are fixed here.
