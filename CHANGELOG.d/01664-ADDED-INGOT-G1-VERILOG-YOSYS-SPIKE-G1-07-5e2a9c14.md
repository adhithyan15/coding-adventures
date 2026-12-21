### Added

- `code/programs/rust/ingotg1-verilog-votes`: slice G1-07 of `code/specs/GPU00-ingot-g1.md` (issue #21670), the Verilog and Yosys spike of Ingot-G1, built like `hnl-verilog-votes`: `hnl-verilog` Verilog for `build_top(4, 8)` and `build_top(2, 8)`, Verilator `-Wall` lint against a derived allowed-warnings list, Yosys `stat` (generic and cmos-mapped), equivalence with the synthesised netlist with two negative controls, `BUF` survival (O12), committed receipts that `check` verifies without any external tool.
- Measured: G1 is 229 flops and about 3,986 gate-equivalents (transistor model), G1-2L 139 flops and about 2,324; the spec's estimate was about 7% high. The `lane_id` and `x` `BUF`s do not survive synthesis. The tile-size decision (open question O1) stays with the owner; the input is in the program README and in spec section 11.

### Changed

- `code/specs/GPU00-ingot-g1.md` section 6 carries the measured figures in place of the estimate; the `ingotg1-netlist` README gains an "After synthesis" table.
