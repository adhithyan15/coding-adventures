## Unreleased — HLT, and what HALT_LOOP really does

* Add `HLT_OPCODE` (`0x01`) and `encode_hlt()`, the simulators' halt.
* Correct the `HALT_LOOP` docs: `JUN 0x000` is a self-loop only at ROM
  address 0, and no simulator treats it as a halt (#23041).
