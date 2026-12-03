## 0.1.0 - PF-046c part 1: builder, ALU, accumulator and carry

- `NetlistBuilder`: assembler for flat HNL netlists (gate helpers, write-enable
  registers, zero-cost output ports by wire renaming).
- `alu`/`build_alu_netlist`: 4-bit ALU (ADD, SUB, IAC, CMA, TCS) from the same
  half-adder / full-adder / ripple recipe as `arithmetic`. 55 cells.
- `build_acc_carry_netlist`: ACC (4) + CY (1) with write enable. 5 DFF_R + 5 MUX2.
- Acceptance: ALU exhaustive over all 16x16x2 inputs per op against
  `intel4004_gatelevel.GateALU` (TCS against the gate-level CPU); ACC/CY
  10,000-step seeded random sequence against the oracle `Accumulator`/`CarryFlag`.
