### Added nibble4-netlist: register file and PC builders (PF-046c part 2)

- Register file (271 cells, 64 DFF_R) and parametric PC (31 cells at W=8, 47 at
  W=12) generated as HNL and checked against the `intel4004-gatelevel`
  `RegisterFile` and `ProgramCounter` over 10,000-step seeded sequences.
