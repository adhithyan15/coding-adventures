### Added nibble4-netlist: return stack and decoder builders (PF-046c part 3)

- 3-level return stack (78 cells at W=8, 110 at W=12) and the 16-opcode
  decoder (43 cells) generated as HNL; decoder exhaustive over 256 bytes,
  stack equivalent to `HardwareStack` over 10,000 seeded steps.
