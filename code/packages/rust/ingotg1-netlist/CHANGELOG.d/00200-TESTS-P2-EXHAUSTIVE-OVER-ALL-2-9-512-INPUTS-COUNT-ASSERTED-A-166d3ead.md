- Tests: P2 exhaustive over all 2^9 = 512 inputs (count asserted) and a rebuild of
  `Instr` from the netlist for every byte; sabotage controls (flipped decode bit, every line
  flipped, `go` ignored, reserved byte promoted to `MSET`) and a 39-mutant single-cell sweep
  with no survivor; a clocked comparison with the ISA model (64 x 400 cycles with resets);
  hostile-input tests. Library line coverage 99% under `cargo tarpaulin`.
