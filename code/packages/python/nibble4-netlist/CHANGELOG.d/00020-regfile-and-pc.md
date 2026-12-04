## 0.2.0 - PF-046c part 2: register file and program counter

- `register_file`/`build_regfile_netlist`: R0-R15 with single and pair write
  (for FIM), 16:1 read mux tree. 271 cells (64 DFF_R, 128 MUX2).
- `program_counter`/`build_pc_netlist(width)`: load + increment PC where the
  incrementer carry-in doubles as hold. W=8: 31 cells (8 DFF_R); W=12: 47.
- Acceptance: 10,000-step seeded sequences vs `RegisterFile` (every register
  probed every 8th cycle) and `ProgramCounter` (W=12 exact, W=8 modulo 256).
