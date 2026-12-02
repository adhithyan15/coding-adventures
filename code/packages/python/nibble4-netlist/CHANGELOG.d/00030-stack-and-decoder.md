## 0.3.0 - PF-046c part 3: return stack and decoder

- `return_stack`/`build_stack_netlist(width)`: 3 x W slots, mod-3 pointer built
  from one-hot decode (no adder), combinational `top`. 78 cells at W=8
  (26 DFF_R), 110 at W=12.
- `decoder_block`/`build_decoder_netlist`: 16 one-hot opcodes (14 measured +
  NOP + CLC), unimplemented bytes decode as NOP, plus `two_byte`, `alu_op`,
  `use_alu`. 43 cells (one is an output-alias BUF).
- Fix: `NetlistBuilder.finish` now rewrites the BUF input of a fan-out output
  alias to the renamed wire (found by the decoder's `alu_op[2]`/`tcs` pair).
- Acceptance: decoder exhaustive over all 256 bytes vs `decode`; stack 10,000
  seeded push/pop steps (overflowing the 3 levels) vs `HardwareStack`, W=8 and 12.
