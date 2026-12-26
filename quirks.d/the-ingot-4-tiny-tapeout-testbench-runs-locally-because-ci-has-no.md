---
package: rust/ingot4-tt-package
lane: rust
rung: infra
status: mitigated
---

# The Ingot-4 Tiny Tapeout testbench runs locally because CI has no Icarus Verilog, Verilator or Yosys, and CI checks the generated package instead

`code/programs/rust/ingot4-tt-package/package/test/tb.v` is a Verilog testbench
that needs Icarus Verilog (`cd package/test && make`); the lint and the
synthesis count need Verilator and Yosys. The CI image has none of them, so
those runs are done locally and their outcomes are recorded in the program's
README. The gate-level run (`GATES=yes make`) additionally needs the hardened
netlist and the sky130 PDK, which exist only in the Tiny Tapeout project
repository's own CI; it has not been run.

**Mitigated:** the BUILD runs `ingot4-tt-package check`, which needs no
external tool. It regenerates every file of `package/` in memory (the core from
`hnl-verilog`, the wrapper, the testbench, the program images and expected
states from the golden corpus) and fails on any missing, stray or differing
byte, so a change to the writer, the netlist, the corpus or the generators
cannot leave a stale package behind. It cannot re-run the simulator: a reviewer
who changes any of those inputs must rerun `make` in `package/test` where
Icarus is installed.
