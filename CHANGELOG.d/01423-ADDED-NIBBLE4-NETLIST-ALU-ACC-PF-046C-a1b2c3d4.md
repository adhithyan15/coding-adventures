### Added nibble4-netlist: ALU and accumulator/carry netlist builders (PF-046c part 1)

- New package `python/nibble4-netlist` generates HNL netlists for Nibble-4
  blocks from the same gate recipes as `intel4004-gatelevel`. The 4-bit ALU
  (ADD/SUB/IAC/CMA/TCS, 55 cells) is exhaustively equivalent to `GateALU`
  (TCS to the gate-level CPU); ACC+CY (5 DFF_R + 5 MUX2) matches the oracle
  over a 10,000-cycle seeded sequence, all run on `HnlSimulator`.
