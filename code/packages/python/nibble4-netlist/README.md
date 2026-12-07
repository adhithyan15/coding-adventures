# nibble4-netlist

Generators that emit **HNL netlists** (see `gate-netlist-format`) for the blocks
of the Nibble-4 CPU (spec `PF46-nibble-4-cpu.md`). The builders follow the same
gate recipes as `intel4004-gatelevel`, so each block can be run on
`hardware_vm.HnlSimulator` and compared with its oracle counterpart.

```
logic gates -> adders -> ALU -> [ these builders ] -> flat netlist -> HnlSimulator
```

## Blocks

| Block | Builder | Oracle | Cells |
|---|---|---|---|
| 4-bit ALU (ADD, SUB, IAC, CMA, TCS) | `build_alu_netlist` | `GateALU` | 55 |
| Accumulator + carry | `build_acc_carry_netlist` | `Accumulator`, `CarryFlag` | 10 (5 DFF_R) |
| Register file R0-R15 (single + pair write) | `build_regfile_netlist` | `RegisterFile` | 271 (64 DFF_R) |
| Program counter (W=8 TT, W=12) | `build_pc_netlist` | `ProgramCounter` | 4W-1: 31 (W=8), 47 (W=12) |
| Return stack, 3 x W (W=8 / W=12) | `build_stack_netlist` | `HardwareStack` | 78 / 110 |
| Decoder (16 opcodes, unimplemented = NOP) | `build_decoder_netlist` | `decode` | 43 |

Block functions such as `alu(builder, ...)` append into an existing
`NetlistBuilder`, so the top-level CPU (PF-046d) composes them into one flat
module; `build_*_netlist` wrap them as stand-alone modules for testing.

## Usage

```python
from hardware_vm import HnlSimulator
from nibble4_netlist import OP_SUB, build_alu_netlist

sim = HnlSimulator(build_alu_netlist())
sim.set_input("op", OP_SUB); sim.set_input("a", 5); sim.set_input("b", 3)
sim.set_input("cy", 0)
print(sim.read("y"), sim.read("cout"))   # 2 1  (5-3, no borrow)
```

## Verification

ALU: every `(op, a, b, cy)` combination vs `GateALU`. Sequential blocks:
seeded random sequences of at least 10,000 clocks compared every cycle.
`hardware-vm` and `intel4004-gatelevel` are test-time dependencies only.
